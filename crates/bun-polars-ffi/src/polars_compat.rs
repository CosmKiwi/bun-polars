//! Isolated Polars version adapter.
//!
//! All direct `polars` I/O, `SQLContext`, streaming engine, and Arrow buffer
//! interactions live in this module so upstream Polars breaking changes are
//! localized to a single file.

use std::fs::File;
use std::io::Cursor;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;

use cosmkiwi_spatial_core::geom_prep::wkb_column_geoparquet_summary;
use polars::io::parquet::write::KeyValueMetadata;
use polars::polars_utils::compression::{GzipLevel, ZstdLevel};
use polars::prelude::*;
use polars::sql::{QueryParams, SQLContext};
use serde::{Deserialize, Serialize};

/// Returns the resolved `polars` crate version captured at build time.
pub const fn polars_version() -> &'static str {
    env!("BP_POLARS_VERSION")
}

/// Minimal smoke check verifying that Polars links and constructs a DataFrame cleanly.
pub fn smoke_dataframe_height() -> Result<usize, String> {
    let df = DataFrame::empty();
    Ok(df.height())
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadParquetOpts {
    pub n_rows: Option<usize>,
    pub columns: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvOpts {
    pub separator: Option<String>,
    pub has_header: Option<bool>,
    pub infer_schema_length: Option<usize>,
    pub ignore_errors: Option<bool>,
    pub n_rows: Option<usize>,
}

fn deserialize_optional_nullable_json<'de, D>(
    deserializer: D,
) -> Result<Option<serde_json::Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(serde_json::Value::deserialize(deserializer)?))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoParquetWriteOpts {
    pub column: String,
    #[serde(default, deserialize_with = "deserialize_optional_nullable_json")]
    pub crs: Option<serde_json::Value>,
    pub geometry_types: Option<Vec<String>>,
    pub bbox: Option<[f64; 4]>,
    pub edges: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteParquetOpts {
    pub compression: Option<String>,
    pub compression_level: Option<i32>,
    pub row_group_size: Option<usize>,
    pub data_page_size: Option<usize>,
    pub geo: Option<GeoParquetWriteOpts>,
}

fn build_geoparquet_kv(
    geo: &GeoParquetWriteOpts,
    df_opt: Option<&DataFrame>,
) -> Result<KeyValueMetadata, String> {
    if geo.column.trim().is_empty() {
        return Err("geo.column must be a non-empty column name".to_string());
    }
    if let Some(b) = geo.bbox
        && (!b.iter().all(|v| v.is_finite()) || b[0] > b[2] || b[1] > b[3])
    {
        return Err(format!(
            "invalid geo.bbox {:?}: expected finite [minX, minY, maxX, maxY]",
            b
        ));
    }
    if let Some(edges) = &geo.edges
        && edges != "planar"
        && edges != "spherical"
    {
        return Err(format!(
            "invalid geo.edges '{edges}' (expected 'planar' or 'spherical')"
        ));
    }

    let (auto_bbox, auto_types) = if let Some(df) = df_opt {
        let col = df
            .column(&geo.column)
            .map_err(|e| format!("geo.column '{}' not found in DataFrame: {e}", geo.column))?;
        let series = col.as_materialized_series().rechunk();
        let ca = series
            .binary()
            .map_err(|e| format!("geo.column '{}' must be Binary WKB: {e}", geo.column))?;
        if geo.bbox.is_none() || geo.geometry_types.is_none() {
            let slices: Vec<Option<&[u8]>> = ca.iter().collect();
            wkb_column_geoparquet_summary(&slices)?
        } else {
            (None, Vec::new())
        }
    } else {
        (None, Vec::new())
    };

    let final_bbox = geo.bbox.or(auto_bbox);
    let final_types = geo.geometry_types.clone().unwrap_or(auto_types);

    let mut col_obj = serde_json::Map::new();
    col_obj.insert("encoding".to_string(), serde_json::json!("WKB"));
    col_obj.insert("geometry_types".to_string(), serde_json::json!(final_types));
    if let Some(b) = final_bbox {
        col_obj.insert("bbox".to_string(), serde_json::json!(b));
    }
    if let Some(crs) = &geo.crs {
        col_obj.insert("crs".to_string(), crs.clone());
    }
    if let Some(edges) = &geo.edges {
        col_obj.insert("edges".to_string(), serde_json::json!(edges));
    }

    let mut cols_map = serde_json::Map::new();
    cols_map.insert(geo.column.clone(), serde_json::Value::Object(col_obj));

    let geo_doc = serde_json::json!({
        "version": "1.1.0",
        "primary_column": geo.column,
        "columns": cols_map,
    });
    let geo_json = serde_json::to_string(&geo_doc).map_err(|e| e.to_string())?;
    Ok(KeyValueMetadata::from_static(vec![(
        "geo".to_string(),
        geo_json,
    )]))
}

/// Reads only the Parquet file footer and returns the raw GeoParquet `"geo"` JSON string
/// (or `None` if the file has no `"geo"` key-value metadata). Zero row-group reads.
pub fn read_geoparquet_meta(path: &str) -> Result<Option<String>, String> {
    let file = File::open(path).map_err(|e| format!("failed to open parquet '{path}': {e}"))?;
    let mut reader = ParquetReader::new(file);
    let meta = reader.get_metadata().map_err(|e| e.to_string())?;
    let Some(kv_list) = meta.key_value_metadata() else {
        return Ok(None);
    };
    for kv in kv_list {
        if kv.key == "geo" {
            return Ok(kv.value.clone());
        }
    }
    Ok(None)
}

#[derive(Debug, Serialize)]
pub struct SchemaField {
    pub name: String,
    pub dtype: String,
}

fn parse_parquet_compression(opts: &WriteParquetOpts) -> Result<ParquetCompression, String> {
    match opts
        .compression
        .as_deref()
        .unwrap_or("zstd")
        .to_ascii_lowercase()
        .as_str()
    {
        "uncompressed" | "none" => Ok(ParquetCompression::Uncompressed),
        "snappy" => Ok(ParquetCompression::Snappy),
        "lz4" | "lz4raw" => Ok(ParquetCompression::Lz4Raw),
        "gzip" => {
            let level = match opts.compression_level {
                Some(lvl) => {
                    let lvl_u8 = u8::try_from(lvl)
                        .map_err(|_| format!("invalid gzip compressionLevel: {lvl}"))?;
                    Some(
                        GzipLevel::try_new(lvl_u8)
                            .map_err(|e| format!("invalid gzip compressionLevel {lvl}: {e}"))?,
                    )
                }
                None => None,
            };
            Ok(ParquetCompression::Gzip(level))
        }
        "zstd" => {
            let level = match opts.compression_level {
                Some(lvl) => Some(
                    ZstdLevel::try_new(lvl)
                        .map_err(|e| format!("invalid zstd compressionLevel {lvl}: {e}"))?,
                ),
                None => None,
            };
            Ok(ParquetCompression::Zstd(level))
        }
        other => Err(format!("unsupported parquet compression: {other}")),
    }
}

pub fn scan_parquet(path: &str) -> Result<LazyFrame, String> {
    LazyFrame::scan_parquet(PlRefPath::new(path), ScanArgsParquet::default())
        .map_err(|e| e.to_string())
}

pub fn scan_parquet_files(paths: &[String]) -> Result<LazyFrame, String> {
    if paths.is_empty() {
        return Err("scanParquet requires at least one path".to_string());
    }
    let pl_paths = paths.iter().map(|p| PlRefPath::new(p.as_str())).collect();
    LazyFrame::scan_parquet_sources(ScanSources::Paths(pl_paths), ScanArgsParquet::default())
        .map_err(|e| e.to_string())
}

pub fn read_parquet(path: &str, opts: &ReadParquetOpts) -> Result<DataFrame, String> {
    let file = File::open(path).map_err(|e| format!("failed to open parquet '{path}': {e}"))?;
    let mut reader = ParquetReader::new(file);
    if let Some(n) = opts.n_rows {
        reader = reader.with_slice(Some((0, n)));
    }
    if let Some(cols) = &opts.columns {
        reader = reader.with_columns(Some(cols.clone()));
    }
    reader.finish().map_err(|e| e.to_string())
}

pub fn scan_csv(path: &str, opts: &CsvOpts) -> Result<LazyFrame, String> {
    let mut reader = LazyCsvReader::new(PlRefPath::new(path));
    if let Some(sep) = &opts.separator {
        let b = sep
            .as_bytes()
            .first()
            .copied()
            .ok_or_else(|| "CSV separator cannot be empty".to_string())?;
        reader = reader.with_separator(b);
    }
    if let Some(has_header) = opts.has_header {
        reader = reader.with_has_header(has_header);
    }
    if let Some(len) = opts.infer_schema_length {
        reader = reader.with_infer_schema_length(Some(len));
    }
    if let Some(ignore) = opts.ignore_errors {
        reader = reader.with_ignore_errors(ignore);
    }
    if let Some(n) = opts.n_rows {
        reader = reader.with_n_rows(Some(n));
    }
    reader.finish().map_err(|e| e.to_string())
}

pub fn read_csv(path: &str, opts: &CsvOpts) -> Result<DataFrame, String> {
    let mut parse_opts = CsvParseOptions::default();
    if let Some(sep) = &opts.separator {
        let b = sep
            .as_bytes()
            .first()
            .copied()
            .ok_or_else(|| "CSV separator cannot be empty".to_string())?;
        parse_opts = parse_opts.with_separator(b);
    }
    let mut read_opts = CsvReadOptions::default()
        .with_parse_options(parse_opts)
        .with_has_header(opts.has_header.unwrap_or(true))
        .with_ignore_errors(opts.ignore_errors.unwrap_or(false))
        .with_n_rows(opts.n_rows);
    if let Some(len) = opts.infer_schema_length {
        read_opts = read_opts.with_infer_schema_length(Some(len));
    }
    read_opts
        .try_into_reader_with_file_path(Some(PathBuf::from(path)))
        .map_err(|e| e.to_string())?
        .finish()
        .map_err(|e| e.to_string())
}

pub fn read_ndjson(bytes: &[u8]) -> Result<DataFrame, String> {
    JsonReader::new(Cursor::new(bytes))
        .with_json_format(JsonFormat::JsonLines)
        .finish()
        .map_err(|e| e.to_string())
}

pub fn read_ipc(bytes: &[u8]) -> Result<DataFrame, String> {
    IpcReader::new(Cursor::new(bytes))
        .finish()
        .map_err(|e| e.to_string())
}

pub fn write_ipc(df: &mut DataFrame) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    IpcWriter::new(&mut buf)
        .finish(df)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

pub fn write_parquet(
    df: &mut DataFrame,
    path: &str,
    opts: &WriteParquetOpts,
) -> Result<(), String> {
    let compression = parse_parquet_compression(opts)?;
    let kv_meta = match &opts.geo {
        Some(geo) => Some(build_geoparquet_kv(geo, Some(df))?),
        None => None,
    };
    let file = File::create(path).map_err(|e| format!("failed to create parquet '{path}': {e}"))?;
    let mut writer = ParquetWriter::new(file).with_compression(compression);
    if let Some(rgs) = opts.row_group_size {
        if rgs == 0 {
            return Err("rowGroupSize must be >= 1".to_string());
        }
        writer = writer.with_row_group_size(Some(rgs));
    }
    if let Some(dps) = opts.data_page_size {
        if dps == 0 {
            return Err("dataPageSize must be >= 1".to_string());
        }
        writer = writer.with_data_page_size(Some(dps));
    }
    if let Some(kv) = kv_meta {
        writer = writer.with_key_value_metadata(Some(kv));
    }
    writer.finish(df).map(|_| ()).map_err(|e| e.to_string())
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SinkCsvOpts {
    pub separator: Option<String>,
    pub include_header: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IterBatchesOpts {
    pub batch_size: Option<usize>,
    pub maintain_order: Option<bool>,
    pub engine: Option<String>,
}

/// Out-of-core streaming batch iterator backed by Polars `LazyFrame::sink_batches`
/// with a bounded `sync_channel(1)` for backpressure and immediate cancellation on drop.
pub struct BatchStream {
    recv: Option<Receiver<Result<DataFrame, String>>>,
    worker: Option<JoinHandle<()>>,
}

impl BatchStream {
    pub fn next_batch(&mut self) -> Result<Option<DataFrame>, String> {
        let Some(recv) = self.recv.as_ref() else {
            return Ok(None);
        };
        match recv.recv() {
            Ok(Ok(df)) => Ok(Some(df)),
            Ok(Err(err)) => {
                self.close();
                Err(err)
            }
            Err(_) => {
                self.close();
                Ok(None)
            }
        }
    }

    pub fn close(&mut self) {
        // Drop receiver first so any blocked `send()` in the producer wakes up immediately
        // and exits cleanly before joining the worker thread.
        self.recv.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for BatchStream {
    fn drop(&mut self) {
        self.close();
    }
}

pub fn scan_ndjson(path: &str) -> Result<LazyFrame, String> {
    LazyJsonLineReader::new(PlRefPath::new(path))
        .finish()
        .map_err(|e| e.to_string())
}

pub fn sink_csv(lf: LazyFrame, path: &str, opts: &SinkCsvOpts) -> Result<(), String> {
    let mut csv_opts = CsvWriterOptions::default();
    if let Some(sep) = &opts.separator {
        let bytes = sep.as_bytes();
        if bytes.len() != 1 {
            return Err(format!(
                "CSV separator must be a single ASCII byte, got '{sep}'"
            ));
        }
        Arc::make_mut(&mut csv_opts.serialize_options).separator = bytes[0];
    }
    if let Some(inc) = opts.include_header {
        csv_opts.include_header = inc;
    }
    let dest = SinkDestination::File {
        target: SinkTarget::Path(PlRefPath::new(path)),
    };
    let format = FileWriteFormat::Csv(csv_opts);
    lf.sink(dest, format, UnifiedSinkArgs::default())
        .map_err(|e| e.to_string())?
        .collect_with_engine(Engine::Streaming)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn sink_ndjson(lf: LazyFrame, path: &str) -> Result<(), String> {
    let dest = SinkDestination::File {
        target: SinkTarget::Path(PlRefPath::new(path)),
    };
    let format = FileWriteFormat::NDJson(NDJsonWriterOptions::default());
    lf.sink(dest, format, UnifiedSinkArgs::default())
        .map_err(|e| e.to_string())?
        .collect_with_engine(Engine::Streaming)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn open_batch_stream(lf: LazyFrame, opts: &IterBatchesOpts) -> Result<BatchStream, String> {
    let engine = match opts.engine.as_deref().unwrap_or("streaming") {
        "auto" => Engine::Auto,
        "streaming" => Engine::Streaming,
        "in-memory" => Engine::InMemory,
        other => {
            return Err(format!(
                "unsupported iterBatches engine '{other}' (expected 'auto', 'streaming', or 'in-memory')"
            ));
        }
    };
    let maintain_order = opts.maintain_order.unwrap_or(true);
    let chunk_size = match opts.batch_size {
        Some(0) => return Err("iterBatches batchSize must be >= 1".to_string()),
        Some(n) => NonZeroUsize::new(n),
        None => None,
    };

    let (send, recv) = mpsc::sync_channel::<Result<DataFrame, String>>(1);
    let err_send = send.clone();
    let ldf = lf
        .sink_batches(
            PlanCallback::new(move |df: DataFrame| {
                // Returning Ok(true) signals Polars to stop execution immediately when receiver closes.
                let closed = send.send(Ok(df)).is_err();
                Ok(closed)
            }),
            maintain_order,
            chunk_size,
        )
        .map_err(|e| e.to_string())?;

    let worker = std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ldf.collect_with_engine(engine)
        }));
        match outcome {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => {
                let _ = err_send.send(Err(e.to_string()));
            }
            Err(_) => {
                let _ = err_send.send(Err(
                    "Polars streaming worker panicked during iterBatches".to_string()
                ));
            }
        }
    });

    Ok(BatchStream {
        recv: Some(recv),
        worker: Some(worker),
    })
}

pub fn sink_parquet(lf: LazyFrame, path: &str, opts: &WriteParquetOpts) -> Result<(), String> {
    let compression = parse_parquet_compression(opts)?;
    if opts.row_group_size == Some(0) {
        return Err("rowGroupSize must be >= 1".to_string());
    }
    if opts.data_page_size == Some(0) {
        return Err("dataPageSize must be >= 1".to_string());
    }
    let key_value_metadata = match &opts.geo {
        Some(geo) => Some(build_geoparquet_kv(geo, None)?),
        None => None,
    };
    let write_opts = ParquetWriteOptions {
        compression,
        row_group_size: opts.row_group_size,
        data_page_size: opts.data_page_size,
        key_value_metadata,
        ..Default::default()
    };
    let dest = SinkDestination::File {
        target: SinkTarget::Path(PlRefPath::new(path)),
    };
    let format = FileWriteFormat::Parquet(Arc::new(write_opts));
    lf.sink(dest, format, UnifiedSinkArgs::default())
        .map_err(|e| e.to_string())?
        .collect_with_engine(Engine::Streaming)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Materializes a `LazyFrame` using the requested engine tag:
/// `0` = Auto (Polars 2.x default), `1` = Streaming, `2` = In-Memory.
pub fn collect_lazy(lf: LazyFrame, engine_tag: u8) -> Result<DataFrame, String> {
    let engine = match engine_tag {
        0 => Engine::Auto,
        1 => Engine::Streaming,
        2 => Engine::InMemory,
        other => {
            return Err(format!(
                "unsupported collect engine tag: {other} (expected 0=auto, 1=streaming, 2=in-memory)"
            ));
        }
    };
    lf.collect_with_engine(engine)
        .map(|res| res.unwrap_single())
        .map_err(|e| e.to_string())
}

pub fn concat_lazy(lfs: Vec<LazyFrame>, diagonal: bool) -> Result<LazyFrame, String> {
    if lfs.is_empty() {
        return Err("concat requires at least one frame".to_string());
    }
    let args = UnionArgs {
        diagonal,
        ..Default::default()
    };
    concat(lfs, args).map_err(|e| e.to_string())
}

pub fn concat_dfs(dfs: Vec<DataFrame>, diagonal: bool) -> Result<DataFrame, String> {
    if dfs.is_empty() {
        return Err("concat requires at least one DataFrame".to_string());
    }
    let lfs: Vec<LazyFrame> = dfs.into_iter().map(IntoLazy::lazy).collect();
    concat_lazy(lfs, diagonal)?
        .collect()
        .map_err(|e| e.to_string())
}

pub fn explain_lazy(lf: &LazyFrame, optimized: bool) -> Result<String, String> {
    lf.explain(optimized).map_err(|e| e.to_string())
}

pub fn sql_execute(
    self_lf: Option<LazyFrame>,
    named_tables: Vec<(String, LazyFrame)>,
    query: &str,
) -> Result<LazyFrame, String> {
    sql_execute_with_opts(
        self_lf,
        named_tables,
        query,
        &crate::sql_policy::SqlOptions::default(),
    )
}

fn param_value_to_scalar(val: &crate::sql_policy::SqlParamValue) -> Result<Scalar, String> {
    use crate::sql_policy::SqlParamValue;
    match val {
        SqlParamValue::Null => Ok(Scalar::null(DataType::Null)),
        SqlParamValue::Bool(b) => Ok(Scalar::from(*b)),
        SqlParamValue::Int(n) => Ok(Scalar::from(*n)),
        SqlParamValue::Float(f) => {
            if !f.is_finite() {
                return Err(format!("SQL bind parameter float must be finite, got {f}"));
            }
            Ok(Scalar::from(*f))
        }
        SqlParamValue::String(s) => Ok(Scalar::from(PlSmallStr::from_str(s))),
    }
}

fn to_polars_query_params(params: &crate::sql_policy::SqlParams) -> Result<QueryParams, String> {
    use crate::sql_policy::SqlParams;
    match params {
        SqlParams::Positional(values) => {
            let mut scalars = Vec::with_capacity(values.len());
            for v in values {
                scalars.push(param_value_to_scalar(v)?);
            }
            Ok(QueryParams::Positional(scalars))
        }
        SqlParams::Named(map) => {
            let mut out = PlHashMap::with_capacity(map.len());
            for (k, v) in map {
                out.insert(PlSmallStr::from_str(k), param_value_to_scalar(v)?);
            }
            Ok(QueryParams::Named(out))
        }
    }
}

pub fn sql_execute_with_opts(
    self_lf: Option<LazyFrame>,
    named_tables: Vec<(String, LazyFrame)>,
    query: &str,
    opts: &crate::sql_policy::SqlOptions,
) -> Result<LazyFrame, String> {
    let mut allowed_tables = std::collections::HashSet::with_capacity(named_tables.len() + 1);
    if self_lf.is_some() {
        allowed_tables.insert("self".to_string());
    }
    for (name, _) in &named_tables {
        allowed_tables.insert(name.to_ascii_lowercase());
    }
    let prepared = crate::sql_policy::prepare_sql_for_execution(query, opts, &allowed_tables)?;
    let mut ctx = SQLContext::new();
    if opts.policy == crate::sql_policy::SqlPolicy::Restricted {
        ctx = ctx.with_file_reads(false).with_file_writes(false);
    }
    if let Some(lf) = self_lf {
        ctx.register("self", lf);
    }
    for (name, lf) in named_tables {
        ctx.register(&name, lf);
    }
    if let Some(params) = &opts.params {
        let qp = to_polars_query_params(params)?;
        ctx.execute_with_params(&prepared, &qp)
            .map_err(|e| e.to_string())
    } else {
        ctx.execute(&prepared).map_err(|e| e.to_string())
    }
}

pub fn schema_fields(df: &DataFrame) -> Vec<SchemaField> {
    df.columns()
        .iter()
        .map(|col| SchemaField {
            name: col.name().to_string(),
            dtype: format_dtype(col.dtype()),
        })
        .collect()
}

pub fn lazy_schema_fields(lf: &mut LazyFrame) -> Result<Vec<SchemaField>, String> {
    let schema = lf.collect_schema().map_err(|e| e.to_string())?;
    Ok(schema
        .iter()
        .map(|(name, dtype)| SchemaField {
            name: name.to_string(),
            dtype: format_dtype(dtype),
        })
        .collect())
}

pub fn format_dtype(dt: &DataType) -> String {
    match dt {
        DataType::Boolean => "Boolean".to_string(),
        DataType::UInt8 => "UInt8".to_string(),
        DataType::UInt16 => "UInt16".to_string(),
        DataType::UInt32 => "UInt32".to_string(),
        DataType::UInt64 => "UInt64".to_string(),
        DataType::Int8 => "Int8".to_string(),
        DataType::Int16 => "Int16".to_string(),
        DataType::Int32 => "Int32".to_string(),
        DataType::Int64 => "Int64".to_string(),
        DataType::Float32 => "Float32".to_string(),
        DataType::Float64 => "Float64".to_string(),
        DataType::String => "String".to_string(),
        DataType::Binary => "Binary".to_string(),
        DataType::Date => "Date".to_string(),
        DataType::Null => "Null".to_string(),
        DataType::List(inner) => format!("List({})", format_dtype(inner)),
        other => format!("{other}"),
    }
}

/// Appends a column to `df`, initializing height from the first column when `df` has no columns yet.
pub fn append_column(df: &mut DataFrame, series: Series) -> Result<(), String> {
    if df.width() == 0 {
        *df = DataFrame::new_infer_height(vec![series.into()]).map_err(|e| e.to_string())?;
        Ok(())
    } else {
        df.with_column(series.into())
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

pub fn slice_df(df: &DataFrame, offset: i64, len: usize) -> DataFrame {
    let slice = if offset >= 0 {
        Slice::Positive {
            offset: offset as usize,
            len,
        }
    } else {
        Slice::Negative {
            offset_from_end: offset.unsigned_abs() as usize,
            len,
        }
    };
    df.slice(slice)
}

/// Converts a slice of rows into a JSON array of objects, safely handling
/// `Binary`, `List`, `Null`, and 64-bit integers without throwing.
pub fn rows_to_json(df: &DataFrame, offset: i64, len: usize) -> Result<String, String> {
    let sliced = slice_df(df, offset, len);
    let height = sliced.height();
    let cols = sliced.columns();
    let mut rows = Vec::with_capacity(height);

    for r in 0..height {
        let mut obj = serde_json::Map::with_capacity(cols.len());
        for col in cols {
            let val = col.get(r).map_err(|e| e.to_string())?;
            obj.insert(col.name().to_string(), any_value_to_json(&val));
        }
        rows.push(serde_json::Value::Object(obj));
    }

    serde_json::to_string(&rows).map_err(|e| e.to_string())
}

fn any_value_to_json(val: &AnyValue<'_>) -> serde_json::Value {
    match val {
        AnyValue::Null => serde_json::Value::Null,
        AnyValue::Boolean(b) => serde_json::Value::Bool(*b),
        AnyValue::Int8(v) => serde_json::Value::from(*v),
        AnyValue::Int16(v) => serde_json::Value::from(*v),
        AnyValue::Int32(v) => serde_json::Value::from(*v),
        AnyValue::Int64(v) => serde_json::Value::from(*v),
        AnyValue::UInt8(v) => serde_json::Value::from(*v),
        AnyValue::UInt16(v) => serde_json::Value::from(*v),
        AnyValue::UInt32(v) => serde_json::Value::from(*v),
        AnyValue::UInt64(v) => serde_json::Value::from(*v),
        AnyValue::Float32(v) => serde_json::Number::from_f64(*v as f64)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        AnyValue::Float64(v) => serde_json::Number::from_f64(*v)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        AnyValue::String(s) => serde_json::Value::String((*s).to_string()),
        AnyValue::StringOwned(s) => serde_json::Value::String(s.to_string()),
        AnyValue::Binary(b) => serde_json::Value::Array(
            b.iter()
                .map(|byte| serde_json::Value::from(*byte))
                .collect(),
        ),
        AnyValue::BinaryOwned(b) => serde_json::Value::Array(
            b.iter()
                .map(|byte| serde_json::Value::from(*byte))
                .collect(),
        ),
        AnyValue::List(s) => {
            let mut items = Vec::with_capacity(s.len());
            for i in 0..s.len() {
                let item = s.get(i).unwrap_or(AnyValue::Null);
                items.push(any_value_to_json(&item));
            }
            serde_json::Value::Array(items)
        }
        other => serde_json::Value::String(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_parquet_compression_honors_compression_level() {
        let zstd = parse_parquet_compression(&WriteParquetOpts {
            compression: Some("zstd".to_string()),
            compression_level: Some(3),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            zstd,
            ParquetCompression::Zstd(Some(ZstdLevel::try_new(3).unwrap()))
        );

        let gzip = parse_parquet_compression(&WriteParquetOpts {
            compression: Some("gzip".to_string()),
            compression_level: Some(6),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            gzip,
            ParquetCompression::Gzip(Some(GzipLevel::try_new(6).unwrap()))
        );

        assert!(
            parse_parquet_compression(&WriteParquetOpts {
                compression: Some("gzip".to_string()),
                compression_level: Some(99),
                ..Default::default()
            })
            .is_err()
        );
    }
}
