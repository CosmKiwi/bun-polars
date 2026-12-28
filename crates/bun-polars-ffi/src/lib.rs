//! `bun:ffi` C-ABI entrypoints for `@cosmkiwi/bun-polars`.

#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub mod abi;
pub mod export;
pub mod polars_compat;
pub mod profile;
pub mod registry;
pub mod scalars;
pub mod spatial_bridge;
pub mod sql_policy;

use polars::prelude::{DataFrame, IntoLazy};
use serde::Deserialize;

use crate::polars_compat::{CsvOpts, ReadParquetOpts, WriteParquetOpts};
use crate::registry::HandleEntry;

// ---------------------------------------------------------------------------
// Healthcheck, Error Channel & Memory Management
// ---------------------------------------------------------------------------

/// Writes the `bun-polars-ffi` crate version UTF-8 bytes to `(out_ptr, out_len)`.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_version(out_ptr: *mut *mut u8, out_len: *mut usize) -> i32 {
    abi::ffi_try(|| unsafe {
        let bytes = env!("CARGO_PKG_VERSION").as_bytes().to_vec();
        abi::write_owned_bytes(bytes, out_ptr, out_len)
    })
}

/// Writes the compiled `polars` crate version UTF-8 bytes to `(out_ptr, out_len)`.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_polars_version(out_ptr: *mut *mut u8, out_len: *mut usize) -> i32 {
    abi::ffi_try(|| unsafe {
        let bytes = polars_compat::polars_version().as_bytes().to_vec();
        abi::write_owned_bytes(bytes, out_ptr, out_len)
    })
}

/// Writes the last thread-local error message UTF-8 bytes to `(out_ptr, out_len)`.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_last_error(out_ptr: *mut *mut u8, out_len: *mut usize) -> i32 {
    let msg = abi::get_last_error();
    match unsafe { abi::write_owned_bytes(msg.into_bytes(), out_ptr, out_len) } {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

/// Frees a byte buffer previously returned by a `bun-polars-ffi` function.
///
/// # Safety
/// `ptr` and `len` must match an unfreed buffer returned by this library.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_free_bytes(ptr: *mut u8, len: usize) {
    unsafe { abi::free_owned_bytes(ptr, len) };
}

/// Disposes a generational handle. Safe to call multiple times (stale handles are ignored).
#[unsafe(no_mangle)]
pub extern "C" fn bp_dispose_handle(handle: u64) -> i32 {
    abi::ffi_try(|| {
        let _ = registry::remove(handle);
        Ok(())
    })
}

/// Returns the number of live handles currently stored in the registry.
#[unsafe(no_mangle)]
pub extern "C" fn bp_live_handle_count() -> u64 {
    registry::live_count() as u64
}

/// Verifies that Polars and `cosmkiwi-spatial-core` link and execute cleanly.
#[unsafe(no_mangle)]
pub extern "C" fn bp_smoke_test() -> i32 {
    abi::ffi_try(|| {
        let h = polars_compat::smoke_dataframe_height()?;
        if h != 0 {
            return Err(format!("expected empty DataFrame height 0, got {h}"));
        }
        if !cosmkiwi_spatial_core::is_parallel_enabled() {
            return Err(
                "expected cosmkiwi-spatial-core parallel feature to be enabled".to_string(),
            );
        }
        Ok(())
    })
}

// ---------------------------------------------------------------------------
// I/O & Construction
// ---------------------------------------------------------------------------

/// Lazily scans a Parquet file and returns a `LazyFrame` handle (`0` on error).
///
/// # Safety
/// `path_ptr` must be valid for `path_len` UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_scan_parquet(path_ptr: *const u8, path_len: usize) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let lf = polars_compat::scan_parquet(path)?;
        Ok(registry::insert(HandleEntry::LazyFrame(Box::new(lf))))
    })
}

/// Lazily scans an explicit list of Parquet files (JSON `string[]`) and returns a `LazyFrame`
/// handle (`0` on error).
///
/// # Safety
/// `paths_json_ptr` must be valid for `paths_json_len` UTF-8 bytes containing a JSON array of paths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_scan_parquet_files(
    paths_json_ptr: *const u8,
    paths_json_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let paths: Vec<String> = abi::read_optional_json(paths_json_ptr, paths_json_len)?;
        let lf = polars_compat::scan_parquet_files(&paths)?;
        Ok(registry::insert(HandleEntry::LazyFrame(Box::new(lf))))
    })
}

/// Eagerly reads a Parquet file and returns a `DataFrame` handle (`0` on error).
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_read_parquet(
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let opts: ReadParquetOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let df = polars_compat::read_parquet(path, &opts)?;
        Ok(registry::insert(HandleEntry::DataFrame(df)))
    })
}

/// Lazily scans a CSV file and returns a `LazyFrame` handle (`0` on error).
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_scan_csv(
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let opts: CsvOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let lf = polars_compat::scan_csv(path, &opts)?;
        Ok(registry::insert(HandleEntry::LazyFrame(Box::new(lf))))
    })
}

/// Eagerly reads a CSV file and returns a `DataFrame` handle (`0` on error).
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_read_csv(
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let opts: CsvOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let df = polars_compat::read_csv(path, &opts)?;
        Ok(registry::insert(HandleEntry::DataFrame(df)))
    })
}

/// Reads NDJSON bytes in memory and returns a `DataFrame` handle (`0` on error).
///
/// # Safety
/// `bytes_ptr` must be valid for `bytes_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_read_ndjson(bytes_ptr: *const u8, bytes_len: usize) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let bytes = abi::read_bytes(bytes_ptr, bytes_len)?;
        let df = polars_compat::read_ndjson(bytes)?;
        Ok(registry::insert(HandleEntry::DataFrame(df)))
    })
}

/// Reads Arrow IPC bytes in memory and returns a `DataFrame` handle (`0` on error).
///
/// # Safety
/// `bytes_ptr` must be valid for `bytes_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_read_ipc(bytes_ptr: *const u8, bytes_len: usize) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let bytes = abi::read_bytes(bytes_ptr, bytes_len)?;
        let df = polars_compat::read_ipc(bytes)?;
        Ok(registry::insert(HandleEntry::DataFrame(df)))
    })
}

/// Writes a `DataFrame` to an Arrow IPC byte buffer owned by the caller.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_write_ipc(
    df_handle: u64,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let mut df = registry::clone_df(df_handle)?;
        let bytes = polars_compat::write_ipc(&mut df)?;
        abi::write_owned_bytes(bytes, out_ptr, out_len)
    })
}

/// Writes a `DataFrame` to a Parquet file on disk.
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_write_parquet(
    df_handle: u64,
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let opts: WriteParquetOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let mut df = registry::clone_df(df_handle)?;
        polars_compat::write_parquet(&mut df, path, &opts)
    })
}

/// Streams a `LazyFrame` directly to a Parquet file on disk.
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_sink_parquet(
    lf_handle: u64,
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let opts: WriteParquetOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let lf = registry::clone_as_lazy(lf_handle)?;
        polars_compat::sink_parquet(lf, path, &opts)
    })
}

/// Lazily scans an NDJSON (newline-delimited JSON) file from disk, returning a `LazyFrame` handle.
///
/// # Safety
/// `path_ptr` must be valid for `path_len` UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_scan_ndjson(path_ptr: *const u8, path_len: usize) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let lf = polars_compat::scan_ndjson(path)?;
        Ok(registry::insert(HandleEntry::LazyFrame(Box::new(lf))))
    })
}

/// Streams a `LazyFrame` directly to a CSV file on disk.
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_sink_csv(
    lf_handle: u64,
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let opts: polars_compat::SinkCsvOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let lf = registry::clone_as_lazy(lf_handle)?;
        polars_compat::sink_csv(lf, path, &opts)
    })
}

/// Streams a `LazyFrame` directly to an NDJSON file on disk.
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_sink_ndjson(
    lf_handle: u64,
    path_ptr: *const u8,
    path_len: usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let lf = registry::clone_as_lazy(lf_handle)?;
        polars_compat::sink_ndjson(lf, path)
    })
}

/// Opens an out-of-core streaming `BatchStream` over a `LazyFrame`, returning its handle.
///
/// # Safety
/// `opts_ptr` (if non-null) must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_lf_iter_batches_open(
    lf_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let opts: polars_compat::IterBatchesOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let lf = registry::clone_as_lazy(lf_handle)?;
        let stream = polars_compat::open_batch_stream(lf, &opts)?;
        Ok(registry::insert(HandleEntry::BatchStream(stream)))
    })
}

/// Pulls the next `DataFrame` batch from a `BatchStream` handle.
/// Returns `1` when a batch handle is written to `*out_df_handle`, `0` on clean EOF, `-1` on error.
///
/// # Safety
/// `out_df_handle` must be a valid, non-null writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_batch_stream_next(stream_handle: u64, out_df_handle: *mut u64) -> i32 {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if out_df_handle.is_null() {
            return Err("out_df_handle pointer is null".to_string());
        }
        match registry::next_batch(stream_handle)? {
            Some(df) => {
                let h = registry::insert(HandleEntry::DataFrame(df));
                unsafe { *out_df_handle = h };
                Ok(1)
            }
            None => {
                unsafe { *out_df_handle = 0 };
                Ok(0)
            }
        }
    }));

    match result {
        Ok(Ok(code)) => code,
        Ok(Err(msg)) => {
            abi::set_last_error(msg);
            -1
        }
        Err(_) => {
            abi::set_last_error("Rust panic crossed FFI boundary in bp_batch_stream_next");
            -1
        }
    }
}

/// Creates an empty `DataFrame` handle for incremental columnar construction (`fromColumns`).
#[unsafe(no_mangle)]
pub extern "C" fn bp_df_empty() -> u64 {
    abi::ffi_try_handle(|| Ok(registry::insert(HandleEntry::DataFrame(DataFrame::empty()))))
}

/// Appends a numeric or boolean column to an existing `DataFrame` handle in-place.
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_append_typed_col(
    df_handle: u64,
    name_ptr: *const u8,
    name_len: usize,
    dtype_tag: u8,
    data_ptr: *const u8,
    data_byte_len: usize,
    elem_len: usize,
    validity_ptr: *const u8,
    validity_len: usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let name = abi::read_str(name_ptr, name_len)?;
        let raw = abi::read_bytes(data_ptr, data_byte_len)?;
        let validity = if validity_len > 0 {
            Some(abi::read_bytes(validity_ptr, validity_len)?)
        } else {
            None
        };
        let series = export::series_from_typed_bytes(name, dtype_tag, raw, elem_len, validity)?;
        registry::with_df_mut(df_handle, |df| polars_compat::append_column(df, series))
    })
}

/// Appends a `String` or `Binary` column from contiguous `u32` offsets + bytes + optional validity.
///
/// # Safety
/// Input pointers must be valid for their respective lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_append_binary_col(
    df_handle: u64,
    name_ptr: *const u8,
    name_len: usize,
    is_utf8: u8,
    offsets_ptr: *const u32,
    offsets_len: usize,
    data_ptr: *const u8,
    data_len: usize,
    validity_ptr: *const u8,
    validity_len: usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let name = abi::read_str(name_ptr, name_len)?;
        if offsets_len == 0 || offsets_ptr.is_null() {
            return Err("offsets buffer cannot be null or empty".to_string());
        }
        let offsets = std::slice::from_raw_parts(offsets_ptr, offsets_len);
        let data = abi::read_bytes(data_ptr, data_len)?;
        let validity = if validity_len > 0 {
            Some(abi::read_bytes(validity_ptr, validity_len)?)
        } else {
            None
        };
        let series =
            export::series_from_binary_buffers(name, is_utf8 != 0, offsets, data, validity)?;
        registry::with_df_mut(df_handle, |df| polars_compat::append_column(df, series))
    })
}

// ---------------------------------------------------------------------------
// Execution, Concatenation, Metadata & Inspection
// ---------------------------------------------------------------------------

/// Materializes a `LazyFrame` into a `DataFrame` handle (`engine_tag`: `0`=auto, `1`=streaming, `2`=in-memory).
#[unsafe(no_mangle)]
pub extern "C" fn bp_lf_collect(lf_handle: u64, engine_tag: u8) -> u64 {
    abi::ffi_try_handle(|| {
        let lf = registry::clone_as_lazy(lf_handle)?;
        let df = polars_compat::collect_lazy(lf, engine_tag)?;
        Ok(registry::insert(HandleEntry::DataFrame(df)))
    })
}

/// Writes the logical query plan (`explain`) of a `LazyFrame` to `(out_ptr, out_len)`.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_lf_explain(
    lf_handle: u64,
    optimized: u8,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let lf = registry::clone_as_lazy(lf_handle)?;
        let plan = polars_compat::explain_lazy(&lf, optimized != 0)?;
        abi::write_owned_bytes(plan.into_bytes(), out_ptr, out_len)
    })
}

/// Converts a `DataFrame` handle into a `LazyFrame` handle without disposing the original.
#[unsafe(no_mangle)]
pub extern "C" fn bp_df_lazy(df_handle: u64) -> u64 {
    abi::ffi_try_handle(|| {
        let df = registry::clone_df(df_handle)?;
        Ok(registry::insert(HandleEntry::LazyFrame(Box::new(
            df.lazy(),
        ))))
    })
}

/// Concatenates an array of `DataFrame` handles (`how_tag`: `0` = vertical, `1` = diagonal).
///
/// # Safety
/// `handles_ptr` must be valid for `handles_len` `u64` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_concat(
    handles_ptr: *const u64,
    handles_len: usize,
    how_tag: u8,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        if handles_len == 0 || handles_ptr.is_null() {
            return Err("concat requires at least one DataFrame handle".to_string());
        }
        let handles = std::slice::from_raw_parts(handles_ptr, handles_len);
        let mut dfs = Vec::with_capacity(handles.len());
        for &h in handles {
            dfs.push(registry::clone_df(h)?);
        }
        let df = polars_compat::concat_dfs(dfs, how_tag == 1)?;
        Ok(registry::insert(HandleEntry::DataFrame(df)))
    })
}

/// Concatenates an array of `LazyFrame` (or `DataFrame`) handles (`how_tag`: `0` = vertical, `1` = diagonal).
///
/// # Safety
/// `handles_ptr` must be valid for `handles_len` `u64` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_lf_concat(
    handles_ptr: *const u64,
    handles_len: usize,
    how_tag: u8,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        if handles_len == 0 || handles_ptr.is_null() {
            return Err("concat requires at least one LazyFrame handle".to_string());
        }
        let handles = std::slice::from_raw_parts(handles_ptr, handles_len);
        let mut lfs = Vec::with_capacity(handles.len());
        for &h in handles {
            lfs.push(registry::clone_as_lazy(h)?);
        }
        let lf = polars_compat::concat_lazy(lfs, how_tag == 1)?;
        Ok(registry::insert(HandleEntry::LazyFrame(Box::new(lf))))
    })
}

/// Writes the row count of a `DataFrame` to `out_height`.
///
/// # Safety
/// `out_height` must be a valid, non-null writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_height(df_handle: u64, out_height: *mut u64) -> i32 {
    abi::ffi_try(|| unsafe {
        if out_height.is_null() {
            return Err("null out_height pointer".to_string());
        }
        let h = registry::with_df(df_handle, |df| Ok(df.height() as u64))?;
        *out_height = h;
        Ok(())
    })
}

/// Writes the schema JSON (`[{ name, dtype }, ...]`) of a `DataFrame` to `(out_ptr, out_len)`.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_schema_json(
    df_handle: u64,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let fields = registry::with_df(df_handle, |df| Ok(polars_compat::schema_fields(df)))?;
        let json = serde_json::to_vec(&fields).map_err(|e| e.to_string())?;
        abi::write_owned_bytes(json, out_ptr, out_len)
    })
}

/// Writes the schema JSON (`[{ name, dtype }, ...]`) of a `LazyFrame` without materializing rows.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_lf_schema_json(
    lf_handle: u64,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let mut lf = registry::clone_as_lazy(lf_handle)?;
        let fields = polars_compat::lazy_schema_fields(&mut lf)?;
        let json = serde_json::to_vec(&fields).map_err(|e| e.to_string())?;
        abi::write_owned_bytes(json, out_ptr, out_len)
    })
}

/// Slices a `DataFrame` and returns a new `DataFrame` handle.
#[unsafe(no_mangle)]
pub extern "C" fn bp_df_slice(df_handle: u64, offset: i64, len: u64) -> u64 {
    abi::ffi_try_handle(|| {
        let sliced = registry::with_df(df_handle, |df| {
            Ok(polars_compat::slice_df(df, offset, len as usize))
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(sliced)))
    })
}

/// Serializes a slice of rows to JSON for UI previews and test assertions.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_rows_json(
    df_handle: u64,
    offset: i64,
    len: u64,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let json = registry::with_df(df_handle, |df| {
            polars_compat::rows_to_json(df, offset, len as usize)
        })?;
        abi::write_owned_bytes(json.into_bytes(), out_ptr, out_len)
    })
}

// ---------------------------------------------------------------------------
// SQL Execution
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct NamedTableRef {
    name: String,
    /// Decimal-stringified `u64` handle to preserve full 64-bit generational precision across JSON.
    handle: String,
}

/// Executes a Polars SQL query against `self_handle` (registered as `self`) plus optional
/// named tables, returning a `LazyFrame` handle (`0` on error).
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_sql_execute(
    self_handle: u64,
    query_ptr: *const u8,
    query_len: usize,
    tables_ptr: *const u8,
    tables_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let query = abi::read_str(query_ptr, query_len)?;
        let table_refs: Vec<NamedTableRef> = abi::read_optional_json(tables_ptr, tables_len)?;

        let self_lf = if self_handle != 0 {
            Some(registry::clone_as_lazy(self_handle)?)
        } else {
            None
        };
        let mut named = Vec::with_capacity(table_refs.len());
        for t in table_refs {
            let h: u64 = t.handle.parse().map_err(|_| {
                format!(
                    "invalid handle string '{}' for table '{}'",
                    t.handle, t.name
                )
            })?;
            named.push((t.name, registry::clone_as_lazy(h)?));
        }

        let result_lf = polars_compat::sql_execute(self_lf, named, query)?;
        Ok(registry::insert(HandleEntry::LazyFrame(Box::new(
            result_lf,
        ))))
    })
}

/// Executes a Polars SQL query with explicit `SqlOptions` (`policy: "trusted" | "restricted"`,
/// positional or named `params`), returning a `LazyFrame` handle (`0` on error).
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_sql_execute_with_opts(
    self_handle: u64,
    query_ptr: *const u8,
    query_len: usize,
    tables_ptr: *const u8,
    tables_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let query = abi::read_str(query_ptr, query_len)?;
        let table_refs: Vec<NamedTableRef> = abi::read_optional_json(tables_ptr, tables_len)?;
        let opts: sql_policy::SqlOptions = abi::read_optional_json(opts_ptr, opts_len)?;

        let self_lf = if self_handle != 0 {
            Some(registry::clone_as_lazy(self_handle)?)
        } else {
            None
        };
        let mut named = Vec::with_capacity(table_refs.len());
        for t in table_refs {
            let h: u64 = t.handle.parse().map_err(|_| {
                format!(
                    "invalid handle string '{}' for table '{}'",
                    t.handle, t.name
                )
            })?;
            named.push((t.name, registry::clone_as_lazy(h)?));
        }

        let result_lf = polars_compat::sql_execute_with_opts(self_lf, named, query, &opts)?;
        Ok(registry::insert(HandleEntry::LazyFrame(Box::new(
            result_lf,
        ))))
    })
}

// ---------------------------------------------------------------------------
// Native Scalar Helpers
// ---------------------------------------------------------------------------

/// Computes an FNV-1a 64-bit hash across one or more columns, returning a new `DataFrame` handle.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_with_hash64(
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let opts: scalars::Hash64Opts = abi::read_json(opts_ptr, opts_len)?;
        let out_df = registry::with_df(df_handle, |df| scalars::with_hash64(df, &opts))?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Converts an epoch/ISO/Date column into `YYYYMMDD` or `(year << 4) | month` `UInt32` values.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_with_unix_date(
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let opts: scalars::UnixDateOpts = abi::read_json(opts_ptr, opts_len)?;
        let out_df = registry::with_df(df_handle, |df| scalars::with_unix_date(df, &opts))?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Profiles a `DataFrame`, writing a JSON `DataFrameProfile` to `(out_ptr, out_len)`.
///
/// # Safety
/// `opts_ptr` (if non-null) must be valid for `opts_len` bytes; `out_ptr` and `out_len` must be non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_profile_json(
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let opts: profile::ProfileOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let json = registry::with_df(df_handle, |df| profile::profile_df(df, &opts))?;
        abi::write_owned_bytes(json.into_bytes(), out_ptr, out_len)
    })
}

// ---------------------------------------------------------------------------
// Columnar Export (`toTypedArray`, `toBinaryBuffers`)
// ---------------------------------------------------------------------------

/// Exports a numeric or boolean column as contiguous raw bytes + optional dense validity mask.
///
/// # Safety
/// All input and output pointers must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_col_to_typed_array(
    df_handle: u64,
    name_ptr: *const u8,
    name_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
    out_meta_ptr: *mut *mut u8,
    out_meta_len: *mut usize,
    out_data_ptr: *mut *mut u8,
    out_data_len: *mut usize,
    out_val_ptr: *mut *mut u8,
    out_val_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        if out_meta_ptr.is_null()
            || out_meta_len.is_null()
            || out_data_ptr.is_null()
            || out_data_len.is_null()
            || out_val_ptr.is_null()
            || out_val_len.is_null()
        {
            return Err("null output pointer passed to bp_df_col_to_typed_array".to_string());
        }
        let col_name = abi::read_str(name_ptr, name_len)?;
        let opts: export::ToTypedArrayOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let exported = registry::with_df(df_handle, |df| {
            export::export_typed_array(df, col_name, &opts)
        })?;

        let meta_json = serde_json::to_vec(&exported.meta).map_err(|e| e.to_string())?;
        abi::write_owned_bytes(meta_json, out_meta_ptr, out_meta_len)?;
        abi::write_owned_bytes(exported.data, out_data_ptr, out_data_len)?;
        abi::write_owned_bytes(
            exported.validity.unwrap_or_default(),
            out_val_ptr,
            out_val_len,
        )?;
        Ok(())
    })
}

/// Exports a `String` or `Binary` column as contiguous `(offsets, data, validity?)` buffers.
///
/// # Safety
/// All input and output pointers must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_col_to_binary_buffers(
    df_handle: u64,
    name_ptr: *const u8,
    name_len: usize,
    out_meta_ptr: *mut *mut u8,
    out_meta_len: *mut usize,
    out_offsets_ptr: *mut *mut u8,
    out_offsets_len: *mut usize,
    out_data_ptr: *mut *mut u8,
    out_data_len: *mut usize,
    out_val_ptr: *mut *mut u8,
    out_val_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        if out_meta_ptr.is_null()
            || out_meta_len.is_null()
            || out_offsets_ptr.is_null()
            || out_offsets_len.is_null()
            || out_data_ptr.is_null()
            || out_data_len.is_null()
            || out_val_ptr.is_null()
            || out_val_len.is_null()
        {
            return Err("null output pointer passed to bp_df_col_to_binary_buffers".to_string());
        }
        let col_name = abi::read_str(name_ptr, name_len)?;
        let exported =
            registry::with_df(df_handle, |df| export::export_binary_buffers(df, col_name))?;

        let meta_json = serde_json::to_vec(&exported.meta).map_err(|e| e.to_string())?;
        abi::write_owned_bytes(meta_json, out_meta_ptr, out_meta_len)?;
        abi::write_owned_bytes(exported.offsets, out_offsets_ptr, out_offsets_len)?;
        abi::write_owned_bytes(exported.data, out_data_ptr, out_data_len)?;
        abi::write_owned_bytes(
            exported.validity.unwrap_or_default(),
            out_val_ptr,
            out_val_len,
        )?;
        Ok(())
    })
}

// ---------------------------------------------------------------------------
// Spatial & Network Entrypoints (Phase 2)
// ---------------------------------------------------------------------------

/// Builds a `SpatialIndex` handle from a `DataFrame` with polygon ID and WKB geometry columns.
///
/// # Safety
/// Input pointers must be valid for their respective UTF-8 byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_spatial_index_from_df(
    df_handle: u64,
    id_col_ptr: *const u8,
    id_col_len: usize,
    geom_col_ptr: *const u8,
    geom_col_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let id_col = abi::read_str(id_col_ptr, id_col_len)?;
        let geom_col = abi::read_str(geom_col_ptr, geom_col_len)?;
        let idx = registry::with_df(df_handle, |df| {
            spatial_bridge::spatial_index_from_df(df, id_col, geom_col)
        })?;
        Ok(registry::insert(HandleEntry::SpatialIndex(idx)))
    })
}

/// Runs parallel point-in-polygon matching over `(x_col, y_col)` on `df_handle`.
///
/// # Safety
/// Input pointers must be valid for their respective UTF-8 byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_spatial_index_query_points(
    idx_handle: u64,
    df_handle: u64,
    x_col_ptr: *const u8,
    x_col_len: usize,
    y_col_ptr: *const u8,
    y_col_len: usize,
    target_col_ptr: *const u8,
    target_col_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let x_col = abi::read_str(x_col_ptr, x_col_len)?;
        let y_col = abi::read_str(y_col_ptr, y_col_len)?;
        let target_col = abi::read_str(target_col_ptr, target_col_len)?;
        let df = registry::clone_df(df_handle)?;
        let out_df = registry::with_spatial_index(idx_handle, |idx| {
            spatial_bridge::query_points_on_df(idx, &df, x_col, y_col, target_col)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Runs parallel polygon matching over a WKB geometry column using `point | centroid | midpoint`.
///
/// # Safety
/// Input pointers must be valid for their respective UTF-8 byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_spatial_index_query_wkb(
    idx_handle: u64,
    df_handle: u64,
    geom_col_ptr: *const u8,
    geom_col_len: usize,
    target_col_ptr: *const u8,
    target_col_len: usize,
    strategy_ptr: *const u8,
    strategy_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let geom_col = abi::read_str(geom_col_ptr, geom_col_len)?;
        let target_col = abi::read_str(target_col_ptr, target_col_len)?;
        let strategy = abi::read_str(strategy_ptr, strategy_len)?;
        let df = registry::clone_df(df_handle)?;
        let out_df = registry::with_spatial_index(idx_handle, |idx| {
            spatial_bridge::query_wkb_on_df(idx, &df, geom_col, target_col, strategy)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Batch nearest-polygon lookup over flat `f64` coordinate slices, returning a `DataFrame`
/// with `target_id` (Utf8, nullable) and `distance_m` (Float64, `NaN` on no-match).
///
/// # Safety
/// `xs_ptr` and `ys_ptr` must be valid for `count` `f64` elements (when `count > 0`);
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_spatial_index_nearest_coords(
    idx_handle: u64,
    xs_ptr: *const f64,
    ys_ptr: *const f64,
    count: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointNearestRequest = abi::read_json(opts_ptr, opts_len)?;
        let xs = if count == 0 {
            &[]
        } else {
            if xs_ptr.is_null() {
                return Err("null xs pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(xs_ptr, count)
        };
        let ys = if count == 0 {
            &[]
        } else {
            if ys_ptr.is_null() {
                return Err("null ys pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(ys_ptr, count)
        };
        let out_df = registry::with_spatial_index(idx_handle, |idx| {
            spatial_bridge::spatial_index_nearest_coords_df(idx, xs, ys, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Appends nearest-polygon ID and distance columns onto a `DataFrame`.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_spatial_index_match_nearest_df(
    idx_handle: u64,
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointNearestRequest = abi::read_json(opts_ptr, opts_len)?;
        let df = registry::clone_df(df_handle)?;
        let out_df = registry::with_spatial_index(idx_handle, |idx| {
            spatial_bridge::spatial_index_match_nearest_df(idx, &df, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Builds a `PointIndex` from `(idCol, xCol, yCol)` columns of a `DataFrame`.
///
/// # Safety
/// Input pointers must be valid for their respective UTF-8 byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_point_index_from_coords_df(
    df_handle: u64,
    id_col_ptr: *const u8,
    id_col_len: usize,
    x_col_ptr: *const u8,
    x_col_len: usize,
    y_col_ptr: *const u8,
    y_col_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let id_col = abi::read_str(id_col_ptr, id_col_len)?;
        let x_col = abi::read_str(x_col_ptr, x_col_len)?;
        let y_col = abi::read_str(y_col_ptr, y_col_len)?;
        let idx = registry::with_df(df_handle, |df| {
            spatial_bridge::point_index_from_coords_df(df, id_col, x_col, y_col)
        })?;
        Ok(registry::insert(HandleEntry::PointIndex(idx)))
    })
}

/// Builds a `PointIndex` from `(idCol, geomCol)` WKB columns of a `DataFrame`.
///
/// # Safety
/// Input pointers must be valid for their respective UTF-8 byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_point_index_from_wkb_df(
    df_handle: u64,
    id_col_ptr: *const u8,
    id_col_len: usize,
    geom_col_ptr: *const u8,
    geom_col_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let id_col = abi::read_str(id_col_ptr, id_col_len)?;
        let geom_col = abi::read_str(geom_col_ptr, geom_col_len)?;
        let idx = registry::with_df(df_handle, |df| {
            spatial_bridge::point_index_from_wkb_df(df, id_col, geom_col)
        })?;
        Ok(registry::insert(HandleEntry::PointIndex(idx)))
    })
}

/// Returns the number of indexed points in a `PointIndex`.
///
/// # Safety
/// `out_len` must be a valid writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_point_index_len(idx_handle: u64, out_len: *mut u64) -> i32 {
    abi::ffi_try(|| unsafe {
        if out_len.is_null() {
            return Err("null out_len pointer".to_string());
        }
        let n = registry::with_point_index(idx_handle, |idx| Ok(idx.len()))?;
        *out_len = n as u64;
        Ok(())
    })
}

/// Batch `nearest` lookup over flat `f64` coordinate slices, returning a `DataFrame` with
/// `target_id` (Utf8, nullable) and `distance_m` (Float64, `NaN` on no-match).
///
/// # Safety
/// `xs_ptr` and `ys_ptr` must be valid for `count` `f64` elements (when `count > 0`);
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_point_index_nearest_coords(
    idx_handle: u64,
    xs_ptr: *const f64,
    ys_ptr: *const f64,
    count: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointNearestRequest = abi::read_json(opts_ptr, opts_len)?;
        let xs = if count == 0 {
            &[]
        } else {
            if xs_ptr.is_null() {
                return Err("null xs pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(xs_ptr, count)
        };
        let ys = if count == 0 {
            &[]
        } else {
            if ys_ptr.is_null() {
                return Err("null ys pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(ys_ptr, count)
        };
        let out_df = registry::with_point_index(idx_handle, |idx| {
            spatial_bridge::point_index_nearest_coords_df(idx, xs, ys, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Batch `withinTolerance` lookup over flat `f64` coordinate slices, returning a `DataFrame`
/// with `query_idx` (UInt32), `target_id` (Utf8), and `distance_m` (Float64).
///
/// # Safety
/// `xs_ptr` and `ys_ptr` must be valid for `count` `f64` elements (when `count > 0`);
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_point_index_within_tolerance_coords(
    idx_handle: u64,
    xs_ptr: *const f64,
    ys_ptr: *const f64,
    count: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointWithinToleranceRequest = abi::read_json(opts_ptr, opts_len)?;
        let xs = if count == 0 {
            &[]
        } else {
            if xs_ptr.is_null() {
                return Err("null xs pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(xs_ptr, count)
        };
        let ys = if count == 0 {
            &[]
        } else {
            if ys_ptr.is_null() {
                return Err("null ys pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(ys_ptr, count)
        };
        let out_df = registry::with_point_index(idx_handle, |idx| {
            spatial_bridge::point_index_within_tolerance_coords_df(idx, xs, ys, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Appends nearest-point ID and distance columns onto a `DataFrame`.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_point_index_match_nearest_df(
    idx_handle: u64,
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointNearestRequest = abi::read_json(opts_ptr, opts_len)?;
        let df = registry::clone_df(df_handle)?;
        let out_df = registry::with_point_index(idx_handle, |idx| {
            spatial_bridge::point_index_match_nearest_df(idx, &df, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Evaluates `withinTolerance` over `(xCol, yCol)` columns of a `DataFrame`, returning
/// a pair table `DataFrame` (`query_idx`, `target_id`, `distance_m`).
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_point_index_within_tolerance_df(
    idx_handle: u64,
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointWithinToleranceRequest = abi::read_json(opts_ptr, opts_len)?;
        let df = registry::clone_df(df_handle)?;
        let out_df = registry::with_point_index(idx_handle, |idx| {
            spatial_bridge::point_index_within_tolerance_df(idx, &df, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Builds a `LineIndex` from `(idCol, geomCol)` WKB `LineString`/`MultiLineString` columns.
///
/// # Safety
/// Input pointers must be valid for their respective UTF-8 byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_line_index_from_wkb_df(
    df_handle: u64,
    id_col_ptr: *const u8,
    id_col_len: usize,
    geom_col_ptr: *const u8,
    geom_col_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let id_col = abi::read_str(id_col_ptr, id_col_len)?;
        let geom_col = abi::read_str(geom_col_ptr, geom_col_len)?;
        let idx = registry::with_df(df_handle, |df| {
            spatial_bridge::line_index_from_wkb_df(df, id_col, geom_col)
        })?;
        Ok(registry::insert(HandleEntry::LineIndex(idx)))
    })
}

/// Returns the number of indexed line features in a `LineIndex`.
///
/// # Safety
/// `out_len` must be a valid writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_line_index_len(idx_handle: u64, out_len: *mut u64) -> i32 {
    abi::ffi_try(|| unsafe {
        if out_len.is_null() {
            return Err("null out_len pointer".to_string());
        }
        let n = registry::with_line_index(idx_handle, |idx| Ok(idx.len()))?;
        *out_len = n as u64;
        Ok(())
    })
}

/// Batch nearest-line snapping over flat `f64` coordinate slices.
///
/// # Safety
/// `xs_ptr` and `ys_ptr` must be valid for `count` `f64` elements (when `count > 0`);
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_line_index_nearest_coords(
    idx_handle: u64,
    xs_ptr: *const f64,
    ys_ptr: *const f64,
    count: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointNearestRequest = abi::read_json(opts_ptr, opts_len)?;
        let xs = if count == 0 {
            &[]
        } else {
            if xs_ptr.is_null() {
                return Err("null xs pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(xs_ptr, count)
        };
        let ys = if count == 0 {
            &[]
        } else {
            if ys_ptr.is_null() {
                return Err("null ys pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(ys_ptr, count)
        };
        let out_df = registry::with_line_index(idx_handle, |idx| {
            spatial_bridge::line_index_nearest_coords_df(idx, xs, ys, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Batch radius line snapping over flat `f64` coordinate slices.
///
/// # Safety
/// `xs_ptr` and `ys_ptr` must be valid for `count` `f64` elements (when `count > 0`);
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_line_index_within_tolerance_coords(
    idx_handle: u64,
    xs_ptr: *const f64,
    ys_ptr: *const f64,
    count: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointWithinToleranceRequest = abi::read_json(opts_ptr, opts_len)?;
        let xs = if count == 0 {
            &[]
        } else {
            if xs_ptr.is_null() {
                return Err("null xs pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(xs_ptr, count)
        };
        let ys = if count == 0 {
            &[]
        } else {
            if ys_ptr.is_null() {
                return Err("null ys pointer with non-zero count".to_string());
            }
            std::slice::from_raw_parts(ys_ptr, count)
        };
        let out_df = registry::with_line_index(idx_handle, |idx| {
            spatial_bridge::line_index_within_tolerance_coords_df(idx, xs, ys, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Appends nearest-line snapping columns (`line_id`, `edge_idx`, `distance_m`, `snap_x`, `snap_y`, `fraction`) onto a `DataFrame`.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_line_index_match_nearest_df(
    idx_handle: u64,
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointNearestRequest = abi::read_json(opts_ptr, opts_len)?;
        let df = registry::clone_df(df_handle)?;
        let out_df = registry::with_line_index(idx_handle, |idx| {
            spatial_bridge::line_index_match_nearest_df(idx, &df, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Evaluates `withinTolerance` over `(xCol, yCol)` columns of a `DataFrame`, returning a pair table
/// `DataFrame` (`query_idx`, `line_id`, `edge_idx`, `distance_m`, `snap_x`, `snap_y`, `fraction`).
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_line_index_within_tolerance_df(
    idx_handle: u64,
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::PointWithinToleranceRequest = abi::read_json(opts_ptr, opts_len)?;
        let df = registry::clone_df(df_handle)?;
        let out_df = registry::with_line_index(idx_handle, |idx| {
            spatial_bridge::line_index_within_tolerance_df(idx, &df, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Batch bilinear sampling of a flat row-major `f32` grid over `(xs, ys)`.
///
/// # Safety
/// Pointers must be valid for their respective element counts and byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_grid_sample_bilinear(
    grid_ptr: *const f32,
    grid_len: usize,
    spec_ptr: *const u8,
    spec_len: usize,
    xs_ptr: *const f64,
    ys_ptr: *const f64,
    count: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let spec_req: spatial_bridge::GridSpecRequest = abi::read_json(spec_ptr, spec_len)?;
        let spec = cosmkiwi_spatial_core::grid::GridSpec::from(&spec_req);
        let grid = if grid_len == 0 {
            &[]
        } else {
            if grid_ptr.is_null() {
                return Err("null grid pointer".to_string());
            }
            std::slice::from_raw_parts(grid_ptr, grid_len)
        };
        let xs = if count == 0 {
            &[]
        } else {
            if xs_ptr.is_null() {
                return Err("null xs pointer".to_string());
            }
            std::slice::from_raw_parts(xs_ptr, count)
        };
        let ys = if count == 0 {
            &[]
        } else {
            if ys_ptr.is_null() {
                return Err("null ys pointer".to_string());
            }
            std::slice::from_raw_parts(ys_ptr, count)
        };
        let out_df = spatial_bridge::grid_sample_bilinear_df(grid, &spec, xs, ys)?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Linearly interpolates two equal-length `f32` grids (`a + (b - a) * t`).
///
/// # Safety
/// `a_ptr` and `b_ptr` must be valid for `len` `f32` elements (when `len > 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_grid_lerp_frames(
    a_ptr: *const f32,
    b_ptr: *const f32,
    len: usize,
    t: f32,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let a = if len == 0 {
            &[]
        } else {
            if a_ptr.is_null() {
                return Err("null frame_a pointer".to_string());
            }
            std::slice::from_raw_parts(a_ptr, len)
        };
        let b = if len == 0 {
            &[]
        } else {
            if b_ptr.is_null() {
                return Err("null frame_b pointer".to_string());
            }
            std::slice::from_raw_parts(b_ptr, len)
        };
        let out_df = spatial_bridge::grid_lerp_frames_df(a, b, t)?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Extracts stitched marching-squares isolines as a `DataFrame` (`level`, `geom_wkb`).
///
/// # Safety
/// Pointers must be valid for their respective element counts and byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_grid_isolines(
    grid_ptr: *const f32,
    grid_len: usize,
    spec_ptr: *const u8,
    spec_len: usize,
    levels_ptr: *const f32,
    levels_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let spec_req: spatial_bridge::GridSpecRequest = abi::read_json(spec_ptr, spec_len)?;
        let spec = cosmkiwi_spatial_core::grid::GridSpec::from(&spec_req);
        let grid = if grid_len == 0 {
            &[]
        } else {
            if grid_ptr.is_null() {
                return Err("null grid pointer".to_string());
            }
            std::slice::from_raw_parts(grid_ptr, grid_len)
        };
        let levels = if levels_len == 0 {
            &[]
        } else {
            if levels_ptr.is_null() {
                return Err("null levels pointer".to_string());
            }
            std::slice::from_raw_parts(levels_ptr, levels_len)
        };
        let out_df = spatial_bridge::grid_isolines_df(grid, &spec, levels)?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Extracts watertight filled contour-band polygons as a `DataFrame`
/// (`band_idx`, `min_value`, `max_value`, `geom_wkb`).
///
/// # Safety
/// Pointers must be valid for their respective element counts and byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_grid_contours(
    grid_ptr: *const f32,
    grid_len: usize,
    spec_ptr: *const u8,
    spec_len: usize,
    thresholds_ptr: *const f32,
    thresholds_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let spec_req: spatial_bridge::GridSpecRequest = abi::read_json(spec_ptr, spec_len)?;
        let spec = cosmkiwi_spatial_core::grid::GridSpec::from(&spec_req);
        let grid = if grid_len == 0 {
            &[]
        } else {
            if grid_ptr.is_null() {
                return Err("null grid pointer".to_string());
            }
            std::slice::from_raw_parts(grid_ptr, grid_len)
        };
        let thresholds = if thresholds_len == 0 {
            &[]
        } else {
            if thresholds_ptr.is_null() {
                return Err("null thresholds pointer".to_string());
            }
            std::slice::from_raw_parts(thresholds_ptr, thresholds_len)
        };
        let out_df = spatial_bridge::grid_contours_df(grid, &spec, thresholds)?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Computes parallel Haversine or Euclidean lengths over a WKB geometry column.
///
/// # Safety
/// Input pointers must be valid for their respective UTF-8 byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_geometry_length(
    df_handle: u64,
    geom_col_ptr: *const u8,
    geom_col_len: usize,
    target_col_ptr: *const u8,
    target_col_len: usize,
    crs_ptr: *const u8,
    crs_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let geom_col = abi::read_str(geom_col_ptr, geom_col_len)?;
        let target_col = abi::read_str(target_col_ptr, target_col_len)?;
        let crs = abi::read_str(crs_ptr, crs_len)?;
        let out_df = registry::with_df(df_handle, |df| {
            spatial_bridge::df_geometry_length(df, geom_col, target_col, crs)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Non-destructive line-to-polygon allocation & clipping (`weights` or `clipped` mode).
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_allocate_lines(
    df_handle: u64,
    idx_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::AllocateLinesRequest = abi::read_json(opts_ptr, opts_len)?;
        let df = registry::clone_df(df_handle)?;
        let out_df = registry::with_spatial_index(idx_handle, |idx| {
            spatial_bridge::df_allocate_lines(&df, idx, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Clips WKB geometries against `[min_x, min_y, max_x, max_y]`.
///
/// # Safety
/// Input pointers must be valid for their respective UTF-8 byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_clip_to_bounds(
    df_handle: u64,
    geom_col_ptr: *const u8,
    geom_col_len: usize,
    target_col_ptr: *const u8,
    target_col_len: usize,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let geom_col = abi::read_str(geom_col_ptr, geom_col_len)?;
        let target_col = abi::read_str(target_col_ptr, target_col_len)?;
        let out_df = registry::with_df(df_handle, |df| {
            spatial_bridge::df_clip_to_bounds(
                df,
                geom_col,
                target_col,
                [min_x, min_y, max_x, max_y],
            )
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Computes parallel WKB bounding boxes (`min_x`, `min_y`, `max_x`, `max_y`), returning a `DataFrame` handle.
///
/// # Safety
/// `geom_ptr` must be valid for `geom_len` UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_geometry_bounds(
    df_handle: u64,
    geom_ptr: *const u8,
    geom_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let geom_col = abi::read_str(geom_ptr, geom_len)?;
        let out_df = registry::with_df(df_handle, |df| {
            spatial_bridge::df_geometry_bounds(df, geom_col)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Simplifies WKB geometries in parallel (`rdp` or `vw`), returning a new `DataFrame` handle.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_simplify(
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::SimplifyRequest = abi::read_json(opts_ptr, opts_len)?;
        let out_df = registry::with_df(df_handle, |df| spatial_bridge::df_simplify(df, &req))?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Computes parallel WKB centroids or interior points (`x`, `y`), returning a `DataFrame` handle.
///
/// # Safety
/// Input pointers must be valid for their respective UTF-8 byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_polygon_centroids(
    df_handle: u64,
    geom_ptr: *const u8,
    geom_len: usize,
    mode_ptr: *const u8,
    mode_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let geom_col = abi::read_str(geom_ptr, geom_len)?;
        let mode = abi::read_str(mode_ptr, mode_len)?;
        let out_df = registry::with_df(df_handle, |df| {
            spatial_bridge::df_polygon_centroids(df, geom_col, mode)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Triangulates WKB polygons in parallel using `geo` (`earcut`), returning raw byte buffers for
/// `vertices (f64)`, `indices (u32)`, and `feature_offsets (u32)`.
///
/// # Safety
/// All input and output pointers must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_df_triangulate_polygons(
    df_handle: u64,
    geom_col_ptr: *const u8,
    geom_col_len: usize,
    out_verts_ptr: *mut *mut u8,
    out_verts_len: *mut usize,
    out_indices_ptr: *mut *mut u8,
    out_indices_len: *mut usize,
    out_offsets_ptr: *mut *mut u8,
    out_offsets_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        if out_verts_ptr.is_null()
            || out_verts_len.is_null()
            || out_indices_ptr.is_null()
            || out_indices_len.is_null()
            || out_offsets_ptr.is_null()
            || out_offsets_len.is_null()
        {
            return Err("null output pointer passed to bp_df_triangulate_polygons".to_string());
        }
        let geom_col = abi::read_str(geom_col_ptr, geom_col_len)?;
        let res = registry::with_df(df_handle, |df| {
            spatial_bridge::df_triangulate_polygons(df, geom_col)
        })?;

        let verts_bytes = std::slice::from_raw_parts(
            res.vertices.as_ptr() as *const u8,
            res.vertices.len() * std::mem::size_of::<f64>(),
        )
        .to_vec();
        let idx_bytes = std::slice::from_raw_parts(
            res.indices.as_ptr() as *const u8,
            res.indices.len() * std::mem::size_of::<u32>(),
        )
        .to_vec();
        let off_bytes = std::slice::from_raw_parts(
            res.feature_offsets.as_ptr() as *const u8,
            res.feature_offsets.len() * std::mem::size_of::<u32>(),
        )
        .to_vec();

        abi::write_owned_bytes(verts_bytes, out_verts_ptr, out_verts_len)?;
        abi::write_owned_bytes(idx_bytes, out_indices_ptr, out_indices_len)?;
        abi::write_owned_bytes(off_bytes, out_offsets_ptr, out_offsets_len)?;
        Ok(())
    })
}

/// Builds a `NetworkGraph` handle from explicit edge columns (`fromCol`, `toCol`, `lengthCol`, `openCol?`).
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_network_from_edges(
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::NetworkFromEdgesRequest = abi::read_json(opts_ptr, opts_len)?;
        let net = registry::with_df(df_handle, |df| {
            spatial_bridge::network_from_edges_df(df, &req)
        })?;
        Ok(registry::insert(HandleEntry::NetworkGraph(net)))
    })
}

/// Builds a `NetworkGraph` handle by spatially snapping WKB `LineString` endpoints.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_network_from_wkb(
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::NetworkFromWkbRequest = abi::read_json(opts_ptr, opts_len)?;
        let net = registry::with_df(df_handle, |df| {
            spatial_bridge::network_from_wkb_df(df, &req)
        })?;
        Ok(registry::insert(HandleEntry::NetworkGraph(net)))
    })
}

/// Computes connected components on a `NetworkGraph`, returning a `DataFrame` handle.
#[unsafe(no_mangle)]
pub extern "C" fn bp_network_connected_components(net_handle: u64) -> u64 {
    abi::ffi_try_handle(|| {
        let out_df = registry::with_network(net_handle, spatial_bridge::network_components_df)?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Runs upstream/downstream/both network tracing, returning a `DataFrame` handle.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_network_trace(
    net_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::NetworkTraceRequest = abi::read_json(opts_ptr, opts_len)?;
        let out_df = registry::with_network(net_handle, |net| {
            spatial_bridge::network_trace_df(net, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Runs reverse topological flow accumulation over a `NetworkGraph`, returning a `DataFrame` handle.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_network_accumulate_flow(
    net_handle: u64,
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::AccumulateFlowRequest = abi::read_json(opts_ptr, opts_len)?;
        let df = registry::clone_df(df_handle)?;
        let out_df = registry::with_network(net_handle, |net| {
            spatial_bridge::network_accumulate_flow_df(net, &df, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Computes least-cost shortest path via Dijkstra (with optional custom `cost_col` on `df_handle`)
/// and writes JSON result to `(out_ptr, out_len)`.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_network_shortest_path(
    net_handle: u64,
    from_node: u32,
    to_node: u32,
    df_handle: u64,
    cost_col_ptr: *const u8,
    cost_col_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let cost_df = if df_handle != 0 && cost_col_len > 0 {
            let col = abi::read_str(cost_col_ptr, cost_col_len)?;
            Some((registry::clone_df(df_handle)?, col.to_string()))
        } else {
            None
        };
        let res = registry::with_network(net_handle, |net| {
            let src = cost_df.as_ref().map(|(df, col)| (df, col.as_str()));
            spatial_bridge::network_shortest_path(net, from_node, to_node, src)
        })?;
        let json = serde_json::to_vec(&res).map_err(|e| e.to_string())?;
        abi::write_owned_bytes(json, out_ptr, out_len)
    })
}

/// Serializes a `NetworkGraph` to a compact CSR `.graph.bin` byte buffer.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_network_to_csr(
    net_handle: u64,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let bytes = registry::with_network(net_handle, |net| Ok(net.to_csr_bytes()))?;
        abi::write_owned_bytes(bytes, out_ptr, out_len)
    })
}

/// Deserializes a `.graph.bin` CSR byte buffer into a `NetworkGraph` handle.
///
/// # Safety
/// `bytes_ptr` must be valid for `bytes_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_network_from_csr(bytes_ptr: *const u8, bytes_len: usize) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let bytes = abi::read_bytes(bytes_ptr, bytes_len)?;
        let net = cosmkiwi_spatial_core::network::NetworkGraph::from_csr_bytes(bytes)?;
        Ok(registry::insert(HandleEntry::NetworkGraph(net)))
    })
}

/// Reads only the Parquet file footer and returns the GeoParquet `"geo"` JSON string
/// (or empty bytes if the file has no `"geo"` metadata). Zero row-group reads.
///
/// # Safety
/// `path_ptr` must be valid for `path_len` UTF-8 bytes; `out_ptr` and `out_len` must be valid writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_read_geoparquet_meta(
    path_ptr: *const u8,
    path_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| unsafe {
        let path = abi::read_str(path_ptr, path_len)?;
        let bytes = match polars_compat::read_geoparquet_meta(path)? {
            Some(json) => json.into_bytes(),
            None => Vec::new(),
        };
        abi::write_owned_bytes(bytes, out_ptr, out_len)
    })
}

/// Computes exact normalized cell-to-polygon area weights (`polygon_idx`, `cell_idx`, `area_weight`)
/// for a WKB polygon column against a regular `GridSpec`.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bp_grid_polygon_weights(
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| unsafe {
        let req: spatial_bridge::GridPolygonWeightsRequest = abi::read_json(opts_ptr, opts_len)?;
        let out_df = registry::with_df(df_handle, |df| {
            spatial_bridge::grid_polygon_weights_df(df, &req)
        })?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_test_succeeds() {
        assert_eq!(bp_smoke_test(), 0);
    }

    #[test]
    fn ffi_version_roundtrip() {
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut len: usize = 0;
        unsafe {
            assert_eq!(bp_version(&mut ptr, &mut len), 0);
            assert!(!ptr.is_null());
            let slice = std::slice::from_raw_parts(ptr, len);
            assert_eq!(
                std::str::from_utf8(slice).unwrap(),
                env!("CARGO_PKG_VERSION")
            );
            bp_free_bytes(ptr, len);
        }
    }

    #[test]
    fn panic_is_caught_and_recorded() {
        let status = abi::ffi_try(|| -> Result<(), String> {
            panic!("synthetic ffi panic");
        });
        assert_eq!(status, -1);
        assert!(abi::get_last_error().contains("synthetic ffi panic"));
    }

    #[test]
    fn double_dispose_is_safe() {
        let handle = registry::insert(HandleEntry::DataFrame(DataFrame::empty()));
        assert!(registry::remove(handle));
        assert!(!registry::remove(handle));
    }
}
