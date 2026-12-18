//! Deterministic native `DataFrame` profiling (`df.profile()`).
//!
//! Explicitly separates measured statistics (`stats`) from heuristic
//! recommendations (`advisory`) so downstream consumers and AI agents never
//! confuse inferred roles with authoritative metadata.

use polars::prelude::{
    AnyValue, DataFrame, DataType, IdxCa, IdxSize, NamedFrom, PlSmallStr, Series, SeriesMethods,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileOpts {
    pub columns: Option<Vec<String>>,
    pub top_k: Option<usize>,
    pub sample_rows: Option<usize>,
    pub include_binary: Option<bool>,
    /// Optional subset of columns for which to compute cardinality/entropy/topK.
    /// When `Some([])`, skips all `value_counts()` / `n_unique()` hash tables.
    pub cardinality_columns: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataFrameProfile {
    pub schema_version: &'static str,
    pub metadata: ProfileMetadata,
    pub columns: Vec<ColumnProfile>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMetadata {
    pub total_rows: usize,
    pub profiled_rows: usize,
    pub column_count: usize,
    pub sampled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rows: Option<usize>,
    pub method: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopKEntry {
    pub value: JsonValue,
    pub count: u64,
    pub pct: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnStats {
    pub null_count: u64,
    pub null_pct: f64,
    pub non_null_count: u64,
    pub skipped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unique_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uniqueness_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<JsonValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<JsonValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mean: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub std: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nan_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inf_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty_string_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entropy_bits: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entropy_norm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_k: Option<Vec<TopKEntry>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnAdvisory {
    pub suggested_role: &'static str,
    pub reasons: Vec<String>,
    pub edge_hints: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnProfile {
    pub name: String,
    pub dtype: String,
    pub stats: ColumnStats,
    pub advisory: ColumnAdvisory,
}

fn anyvalue_to_json(val: &AnyValue<'_>) -> JsonValue {
    match val {
        AnyValue::Null => JsonValue::Null,
        AnyValue::Boolean(b) => JsonValue::Bool(*b),
        AnyValue::Int8(v) => json!(*v),
        AnyValue::Int16(v) => json!(*v),
        AnyValue::Int32(v) => json!(*v),
        AnyValue::Int64(v) => JsonValue::String(v.to_string()),
        AnyValue::UInt8(v) => json!(*v),
        AnyValue::UInt16(v) => json!(*v),
        AnyValue::UInt32(v) => json!(*v),
        AnyValue::UInt64(v) => JsonValue::String(v.to_string()),
        AnyValue::Float32(v) => {
            if v.is_finite() {
                json!(*v as f64)
            } else {
                JsonValue::Null
            }
        }
        AnyValue::Float64(v) => {
            if v.is_finite() {
                json!(*v)
            } else {
                JsonValue::Null
            }
        }
        AnyValue::String(s) => JsonValue::String((*s).to_string()),
        AnyValue::StringOwned(s) => JsonValue::String(s.to_string()),
        AnyValue::Binary(b) => JsonValue::String(format!("<Binary {} bytes>", b.len())),
        AnyValue::BinaryOwned(b) => JsonValue::String(format!("<Binary {} bytes>", b.len())),
        other => JsonValue::String(other.to_string()),
    }
}

fn is_nested_dtype(dt: &DataType) -> bool {
    matches!(
        dt,
        DataType::List(_) | DataType::Array(_, _) | DataType::Struct(_) | DataType::Null
    )
}

fn is_integer_dtype(dt: &DataType) -> bool {
    matches!(
        dt,
        DataType::Int8
            | DataType::Int16
            | DataType::Int32
            | DataType::Int64
            | DataType::UInt8
            | DataType::UInt16
            | DataType::UInt32
            | DataType::UInt64
    )
}

fn is_float_dtype(dt: &DataType) -> bool {
    matches!(dt, DataType::Float32 | DataType::Float64)
}

fn is_temporal_dtype(dt: &DataType) -> bool {
    matches!(
        dt,
        DataType::Date | DataType::Datetime(_, _) | DataType::Time | DataType::Duration(_)
    )
}

fn compute_float_pass<I: Iterator<Item = f64>>(
    iter: I,
) -> (u64, u64, Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
    let mut nan_count = 0u64;
    let mut inf_count = 0u64;
    let mut finite_count = 0u64;
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    // Welford online mean + M2 for numerically stable variance in one pass
    let mut mean = 0.0f64;
    let mut m2 = 0.0f64;

    for v in iter {
        if v.is_nan() {
            nan_count += 1;
        } else if v.is_infinite() {
            inf_count += 1;
        } else {
            finite_count += 1;
            if v < min_v {
                min_v = v;
            }
            if v > max_v {
                max_v = v;
            }
            let delta = v - mean;
            mean += delta / (finite_count as f64);
            let delta2 = v - mean;
            m2 += delta * delta2;
        }
    }

    if finite_count == 0 {
        (nan_count, inf_count, None, None, None, None)
    } else {
        let std = if finite_count > 1 {
            Some((m2 / ((finite_count - 1) as f64)).sqrt())
        } else {
            Some(0.0)
        };
        (
            nan_count,
            inf_count,
            Some(min_v),
            Some(max_v),
            Some(mean),
            std,
        )
    }
}

fn compute_vc_entropy_and_top_k(
    non_null: &Series,
    non_null_count: u64,
    top_k_limit: usize,
) -> Result<(u64, f64, f64, Vec<TopKEntry>), String> {
    let vc = non_null
        .value_counts(true, true, PlSmallStr::from_static("count"), false)
        .map_err(|e| format!("value_counts failed for '{}': {e}", non_null.name()))?;

    let unique_count = vc.height() as u64;
    let val_col = &vc.columns()[0];
    let cnt_col = &vc.columns()[1];
    let cnt_u64 = cnt_col
        .cast(&DataType::UInt64)
        .map_err(|e| format!("failed to cast value_counts count to UInt64: {e}"))?;
    let cnt_ca = cnt_u64
        .u64()
        .map_err(|e| format!("failed to access UInt64 value_counts: {e}"))?;

    let n_f = non_null_count as f64;
    let mut entropy_bits = 0.0f64;
    for count in cnt_ca.into_no_null_iter() {
        if count > 0 {
            let p = (count as f64) / n_f;
            entropy_bits -= p * p.log2();
        }
    }
    if entropy_bits < 0.0 {
        entropy_bits = 0.0;
    }
    let entropy_norm = if unique_count <= 1 {
        0.0
    } else {
        (entropy_bits / (unique_count as f64).log2()).clamp(0.0, 1.0)
    };

    // Deterministic tie-breaking: collect enough candidates around the top-K boundary
    // (including any ties at the K-th count) and sort by (count DESC, stringified value ASC).
    let mut top_k = Vec::new();
    if top_k_limit > 0 && vc.height() > 0 {
        let mut take = top_k_limit.min(vc.height());
        let kth_count = cnt_ca.get(take - 1).unwrap_or(0);
        // Extend to include tied counts (capped to avoid pathological all-unique scan)
        let tie_cap = (top_k_limit + 64).min(vc.height());
        while take < tie_cap && cnt_ca.get(take) == Some(kth_count) {
            take += 1;
        }

        let mut candidates: Vec<(u64, String, JsonValue)> = Vec::with_capacity(take);
        for i in 0..take {
            let c = cnt_ca.get(i).unwrap_or(0);
            let av = val_col
                .get(i)
                .map_err(|e| format!("failed to read topK value at {i}: {e}"))?;
            let jv = anyvalue_to_json(&av);
            let tie_key = match &jv {
                JsonValue::String(s) => s.clone(),
                other => other.to_string(),
            };
            candidates.push((c, tie_key, jv));
        }

        candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        candidates.truncate(top_k_limit);

        top_k = candidates
            .into_iter()
            .map(|(count, _, value)| TopKEntry {
                value,
                count,
                pct: if non_null_count > 0 {
                    (count as f64) / n_f
                } else {
                    0.0
                },
            })
            .collect();
    }

    Ok((unique_count, entropy_bits, entropy_norm, top_k))
}

fn infer_advisory(
    name: &str,
    dt: &DataType,
    stats: &ColumnStats,
    numeric_bounds: Option<(f64, f64)>,
) -> ColumnAdvisory {
    let lower_name = name.to_lowercase();
    let mut reasons = Vec::new();
    let mut edge_hints = Vec::new();

    if stats.non_null_count == 0 {
        reasons.push("Column has zero non-null values".to_string());
        return ColumnAdvisory {
            suggested_role: "empty",
            reasons,
            edge_hints,
        };
    }

    if stats.null_pct >= 0.5 {
        edge_hints.push(format!(
            "high_null_rate ({:.1}% null)",
            stats.null_pct * 100.0
        ));
    }
    if stats.nan_count.unwrap_or(0) > 0 {
        edge_hints.push(format!(
            "contains_nan_values ({})",
            stats.nan_count.unwrap_or(0)
        ));
    }
    if stats.inf_count.unwrap_or(0) > 0 {
        edge_hints.push(format!(
            "contains_infinite_values ({})",
            stats.inf_count.unwrap_or(0)
        ));
    }
    if stats.empty_string_count.unwrap_or(0) > 0 {
        edge_hints.push(format!(
            "contains_empty_strings ({})",
            stats.empty_string_count.unwrap_or(0)
        ));
    }
    if stats.unique_count == Some(1) && stats.non_null_count > 1 {
        edge_hints.push("constant_column (single unique value)".to_string());
    }

    if matches!(dt, DataType::Binary) {
        reasons.push("Binary dtype (commonly WKB geometry or opaque payload)".to_string());
        edge_hints.push(
            "Skip binary/WKB in tabular summaries; use SpatialIndex or geometryBounds()"
                .to_string(),
        );
        return ColumnAdvisory {
            suggested_role: "geometry",
            reasons,
            edge_hints,
        };
    }

    if is_nested_dtype(dt) {
        reasons.push(format!("Nested dtype ({dt})"));
        return ColumnAdvisory {
            suggested_role: "nested",
            reasons,
            edge_hints,
        };
    }

    if matches!(dt, DataType::Boolean) {
        reasons.push("Boolean dtype".to_string());
        return ColumnAdvisory {
            suggested_role: "boolean",
            reasons,
            edge_hints,
        };
    }

    if is_temporal_dtype(dt) {
        reasons.push(format!("Temporal dtype ({dt})"));
        return ColumnAdvisory {
            suggested_role: "date",
            reasons,
            edge_hints,
        };
    }

    let unique_count = stats.unique_count.unwrap_or(0);
    let uniqueness_ratio = stats.uniqueness_ratio.unwrap_or(0.0);

    // Geographic coordinate candidate check (strictly advisory with explicit min/max/dtype evidence)
    if let Some((min_v, max_v)) = numeric_bounds {
        let is_lat_name = lower_name == "lat"
            || lower_name == "latitude"
            || lower_name.ends_with("_lat")
            || lower_name.ends_with("_latitude");
        let is_lon_name = lower_name == "lon"
            || lower_name == "lng"
            || lower_name == "longitude"
            || lower_name.ends_with("_lon")
            || lower_name.ends_with("_lng")
            || lower_name.ends_with("_longitude");

        if is_lat_name && (-90.0..=90.0).contains(&min_v) && (-90.0..=90.0).contains(&max_v) {
            reasons.push(format!(
                "Numeric dtype ({dt}) with finite range [{min_v}, {max_v}] within [-90, 90] and latitude column name"
            ));
            edge_hints.push("geographic_coordinate_candidate:latitude".to_string());
        } else if is_lon_name
            && (-180.0..=180.0).contains(&min_v)
            && (-180.0..=180.0).contains(&max_v)
        {
            reasons.push(format!(
                "Numeric dtype ({dt}) with finite range [{min_v}, {max_v}] within [-180, 180] and longitude column name"
            ));
            edge_hints.push("geographic_coordinate_candidate:longitude".to_string());
        }
    }

    let is_str_or_int = matches!(dt, DataType::String) || is_integer_dtype(dt);
    if is_str_or_int && stats.non_null_count >= 2 && uniqueness_ratio >= 0.99 {
        reasons.push(format!(
            "High uniquenessRatio ({uniqueness_ratio:.4}) on {dt} column ({unique_count}/{} non-null)",
            stats.non_null_count
        ));
        return ColumnAdvisory {
            suggested_role: "identifier",
            reasons,
            edge_hints,
        };
    }

    if (matches!(dt, DataType::String) || is_integer_dtype(dt))
        && stats.non_null_count >= 2
        && unique_count <= 50
        && uniqueness_ratio <= 0.25
    {
        reasons.push(format!(
            "Low cardinality ({unique_count} unique values, uniquenessRatio={uniqueness_ratio:.4})"
        ));
        return ColumnAdvisory {
            suggested_role: "category",
            reasons,
            edge_hints,
        };
    }

    if is_integer_dtype(dt) || is_float_dtype(dt) {
        if reasons.is_empty() {
            reasons.push(format!("Numeric dtype ({dt})"));
        }
        return ColumnAdvisory {
            suggested_role: "measure",
            reasons,
            edge_hints,
        };
    }

    if matches!(dt, DataType::String) {
        reasons.push("String dtype with moderate/high cardinality".to_string());
        return ColumnAdvisory {
            suggested_role: "text",
            reasons,
            edge_hints,
        };
    }

    reasons.push(format!("Unhandled dtype ({dt})"));
    ColumnAdvisory {
        suggested_role: "unknown",
        reasons,
        edge_hints,
    }
}

fn profile_series(
    s: &Series,
    profiled_rows: usize,
    top_k_limit: usize,
    include_binary: bool,
    compute_cardinality: bool,
) -> Result<ColumnProfile, String> {
    let name = s.name().to_string();
    let dt = s.dtype();
    let dtype_str = crate::polars_compat::format_dtype(dt);
    let null_count = s.null_count() as u64;
    let non_null_count = (profiled_rows as u64).saturating_sub(null_count);
    let null_pct = if profiled_rows > 0 {
        (null_count as f64) / (profiled_rows as f64)
    } else {
        0.0
    };

    let skip_values = (matches!(dt, DataType::Binary) && !include_binary) || is_nested_dtype(dt);
    if skip_values || non_null_count == 0 {
        let stats = ColumnStats {
            null_count,
            null_pct,
            non_null_count,
            skipped: skip_values,
            unique_count: if non_null_count == 0 { Some(0) } else { None },
            uniqueness_ratio: if non_null_count == 0 { Some(0.0) } else { None },
            min: None,
            max: None,
            mean: None,
            std: None,
            nan_count: None,
            inf_count: None,
            empty_string_count: None,
            entropy_bits: None,
            entropy_norm: None,
            top_k: None,
        };
        let advisory = infer_advisory(&name, dt, &stats, None);
        return Ok(ColumnProfile {
            name,
            dtype: dtype_str,
            stats,
            advisory,
        });
    }

    let owned_non_null;
    let non_null: &Series = if null_count == 0 {
        s
    } else {
        owned_non_null = s.drop_nulls();
        &owned_non_null
    };

    let (unique_count, uniqueness_ratio, entropy_bits, entropy_norm, top_k) =
        if !compute_cardinality {
            (None, None, None, None, None)
        } else if top_k_limit == 0 {
            let u = non_null
                .n_unique()
                .map_err(|e| format!("n_unique failed for '{}': {e}", name))?
                as u64;
            (
                Some(u),
                Some((u as f64) / (non_null_count as f64)),
                None,
                None,
                None,
            )
        } else {
            let (u, eb, en, tk) =
                compute_vc_entropy_and_top_k(non_null, non_null_count, top_k_limit)?;
            (
                Some(u),
                Some((u as f64) / (non_null_count as f64)),
                Some(eb),
                Some(en),
                Some(tk),
            )
        };

    let mut min_val: Option<JsonValue> = None;
    let mut max_val: Option<JsonValue> = None;
    let mut mean_val: Option<f64> = None;
    let mut std_val: Option<f64> = None;
    let mut nan_count: Option<u64> = None;
    let mut inf_count: Option<u64> = None;
    let mut empty_string_count: Option<u64> = None;
    let mut numeric_bounds: Option<(f64, f64)> = None;

    match dt {
        DataType::Float32 => {
            let ca = non_null
                .f32()
                .map_err(|e| format!("failed to read Float32 '{}': {e}", name))?;
            let (nans, infs, fmin, fmax, fmean, fstd) =
                compute_float_pass(ca.into_no_null_iter().map(|v| v as f64));
            nan_count = Some(nans);
            inf_count = Some(infs);
            min_val = fmin.map(|v| json!(v));
            max_val = fmax.map(|v| json!(v));
            mean_val = fmean;
            std_val = fstd;
            if let (Some(lo), Some(hi)) = (fmin, fmax) {
                numeric_bounds = Some((lo, hi));
            }
        }
        DataType::Float64 => {
            let ca = non_null
                .f64()
                .map_err(|e| format!("failed to read Float64 '{}': {e}", name))?;
            let (nans, infs, fmin, fmax, fmean, fstd) = compute_float_pass(ca.into_no_null_iter());
            nan_count = Some(nans);
            inf_count = Some(infs);
            min_val = fmin.map(|v| json!(v));
            max_val = fmax.map(|v| json!(v));
            mean_val = fmean;
            std_val = fstd;
            if let (Some(lo), Some(hi)) = (fmin, fmax) {
                numeric_bounds = Some((lo, hi));
            }
        }
        dt if is_integer_dtype(dt) => {
            let min_sc = non_null.min_reduce().ok();
            let max_sc = non_null.max_reduce().ok();
            if let Some(sc) = &min_sc {
                min_val = Some(anyvalue_to_json(sc.value()));
            }
            if let Some(sc) = &max_sc {
                max_val = Some(anyvalue_to_json(sc.value()));
            }
            if let (Some(lo_sc), Some(hi_sc)) = (&min_sc, &max_sc)
                && let (Some(lo), Some(hi)) = (
                    lo_sc.value().extract::<f64>(),
                    hi_sc.value().extract::<f64>(),
                )
            {
                numeric_bounds = Some((lo, hi));
            }
            mean_val = non_null.mean().filter(|v| v.is_finite());
            std_val = non_null.std(1).filter(|v| v.is_finite());
        }
        DataType::String => {
            let ca = non_null
                .str()
                .map_err(|e| format!("failed to read String '{}': {e}", name))?;
            let empty_cnt = ca.iter().flatten().filter(|v| v.is_empty()).count() as u64;
            empty_string_count = Some(empty_cnt);
            if let Ok(sc) = non_null.min_reduce() {
                min_val = Some(anyvalue_to_json(sc.value()));
            }
            if let Ok(sc) = non_null.max_reduce() {
                max_val = Some(anyvalue_to_json(sc.value()));
            }
        }
        dt if is_temporal_dtype(dt) || matches!(dt, DataType::Boolean) => {
            if let Ok(sc) = non_null.min_reduce() {
                min_val = Some(anyvalue_to_json(sc.value()));
            }
            if let Ok(sc) = non_null.max_reduce() {
                max_val = Some(anyvalue_to_json(sc.value()));
            }
        }
        _ => {}
    }

    let stats = ColumnStats {
        null_count,
        null_pct,
        non_null_count,
        skipped: false,
        unique_count,
        uniqueness_ratio,
        min: min_val,
        max: max_val,
        mean: mean_val,
        std: std_val,
        nan_count,
        inf_count,
        empty_string_count,
        entropy_bits,
        entropy_norm,
        top_k,
    };
    let advisory = infer_advisory(&name, dt, &stats, numeric_bounds);

    Ok(ColumnProfile {
        name,
        dtype: dtype_str,
        stats,
        advisory,
    })
}

/// Profiles a `DataFrame`, returning a JSON-serializable `DataFrameProfile`.
pub fn profile_df(df: &DataFrame, opts: &ProfileOpts) -> Result<String, String> {
    let total_rows = df.height();
    let top_k_limit = opts.top_k.unwrap_or(5).min(50);
    let include_binary = opts.include_binary.unwrap_or(false);

    if opts.sample_rows == Some(0) {
        return Err("ProfileOpts.sampleRows must be >= 1".to_string());
    }

    let (sampled, sample_rows, working_df): (bool, Option<usize>, Option<DataFrame>) =
        if let Some(n) = opts.sample_rows {
            if n < total_rows {
                let step = (total_rows / n).max(1);
                let indices: Vec<IdxSize> = (0..n)
                    .map(|i| (i * step).min(total_rows - 1) as IdxSize)
                    .collect();
                let idx_ca = IdxCa::new(PlSmallStr::from_static("idx"), indices);
                let sampled_df = df
                    .take(&idx_ca)
                    .map_err(|e| format!("profile sampling failed: {e}"))?;
                (true, Some(sampled_df.height()), Some(sampled_df))
            } else {
                (false, None, None)
            }
        } else {
            (false, None, None)
        };

    let target = working_df.as_ref().unwrap_or(df);
    let profiled_rows = target.height();

    let selected_names: Vec<String> = match &opts.columns {
        Some(cols) => {
            for c in cols {
                if target.column(c).is_err() {
                    return Err(format!("Column '{c}' not found in DataFrame"));
                }
            }
            cols.clone()
        }
        None => target
            .get_column_names()
            .into_iter()
            .map(|n| n.to_string())
            .collect(),
    };

    let mut columns = Vec::with_capacity(selected_names.len());
    for col_name in &selected_names {
        let col = target
            .column(col_name)
            .map_err(|e| format!("Column '{col_name}' not found: {e}"))?;
        let s = col.as_materialized_series();
        let compute_card = match &opts.cardinality_columns {
            Some(list) => list.iter().any(|c| c == col_name),
            None => true,
        };
        columns.push(profile_series(
            s,
            profiled_rows,
            top_k_limit,
            include_binary,
            compute_card,
        )?);
    }

    let profile = DataFrameProfile {
        schema_version: "1.0",
        metadata: ProfileMetadata {
            total_rows,
            profiled_rows,
            column_count: columns.len(),
            sampled,
            sample_rows,
            method: if sampled { "sampled" } else { "exact" },
        },
        columns,
    };

    serde_json::to_string(&profile).map_err(|e| format!("failed to serialize profile JSON: {e}"))
}
