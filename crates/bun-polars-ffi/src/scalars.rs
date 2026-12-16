//! Native Rust scalar helpers executed directly over Arrow buffers.
//!
//! Covers operations where PostgreSQL-style SQL dialects are awkward or where
//! exact legacy bit/hash parity is required (`withHash64`, `withUnixDate`).

use polars::prelude::*;
use serde::Deserialize;

const FNV1A_64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_64_PRIME: u64 = 0x0000_0100_0000_01b3;

#[inline]
pub fn fnv1a_64_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(FNV1A_64_PRIME);
    }
    hash
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hash64Opts {
    pub sources: Vec<String>,
    pub target: String,
    #[serde(default)]
    pub separator: Option<String>,
    #[serde(default)]
    pub null_sentinel: Option<String>,
}

/// Computes an FNV-1a 64-bit hash across one or more source columns (cast to UTF-8
/// when needed) and appends/replaces `target` as a `UInt64` column.
pub fn with_hash64(df: &DataFrame, opts: &Hash64Opts) -> Result<DataFrame, String> {
    if opts.sources.is_empty() {
        return Err("withHash64 requires at least one source column".to_string());
    }

    let sep = opts.separator.as_deref().unwrap_or("").as_bytes();
    let null_bytes = opts.null_sentinel.as_deref().unwrap_or("").as_bytes();
    let height = df.height();

    // Cast each source column once to String so we read Arrow Utf8View buffers directly.
    let mut string_cols: Vec<Series> = Vec::with_capacity(opts.sources.len());
    for name in &opts.sources {
        let col = df.column(name).map_err(|e| e.to_string())?;
        let s = col
            .as_materialized_series()
            .cast(&DataType::String)
            .map_err(|e| format!("failed to cast column '{name}' to String: {e}"))?;
        string_cols.push(s.rechunk());
    }

    let chunked: Vec<&StringChunked> = string_cols
        .iter()
        .map(|s| s.str().map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;

    let mut out = Vec::with_capacity(height);
    for row in 0..height {
        let mut h = FNV1A_64_OFFSET_BASIS;
        for (idx, ca) in chunked.iter().enumerate() {
            if idx > 0 && !sep.is_empty() {
                h = fnv1a_64_update(h, sep);
            }
            match ca.get(row) {
                Some(val) => h = fnv1a_64_update(h, val.as_bytes()),
                None => h = fnv1a_64_update(h, null_bytes),
            }
        }
        out.push(h);
    }

    let mut result = df.clone();
    let hash_series = Series::new(opts.target.as_str().into(), out);
    result
        .with_column(hash_series.into())
        .map_err(|e| e.to_string())?;
    Ok(result)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnixDateOpts {
    pub source: String,
    pub target: String,
    /// `"yyyymmdd"` -> `year * 10000 + month * 100 + day`
    /// `"year_month"` -> `(year << 4) | month`
    pub format: String,
    /// Optional epoch unit override: `"auto"` (default), `"s"`, or `"ms"`.
    #[serde(default)]
    pub unit: Option<String>,
}

#[derive(Clone, Copy)]
enum DateOutputFormat {
    YyyyMmDd,
    YearMonth,
}

#[derive(Clone, Copy)]
enum EpochUnit {
    Auto,
    Seconds,
    Milliseconds,
}

/// Howard Hinnant's civil-from-days algorithm: converts days since 1970-01-01 to `(year, month, day)`.
#[inline]
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32)
}

#[inline]
fn encode_ymd(year: i32, month: u32, day: u32, fmt: DateOutputFormat) -> Option<u32> {
    if year < 0 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = year as u32;
    Some(match fmt {
        DateOutputFormat::YyyyMmDd => y * 10_000 + month * 100 + day,
        DateOutputFormat::YearMonth => (y << 4) | month,
    })
}

#[inline]
fn epoch_to_encoded(raw: i64, unit: EpochUnit, fmt: DateOutputFormat) -> Option<u32> {
    let secs = match unit {
        EpochUnit::Seconds => raw,
        EpochUnit::Milliseconds => raw.div_euclid(1000),
        EpochUnit::Auto => {
            // Auto-detect milliseconds vs seconds using unsigned_abs() (safe on i64::MIN).
            if raw.unsigned_abs() >= 100_000_000_000 {
                raw.div_euclid(1000)
            } else {
                raw
            }
        }
    };
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    encode_ymd(y, m, d, fmt)
}

fn parse_iso_prefix(s: &str, unit: EpochUnit, fmt: DateOutputFormat) -> Option<u32> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Check for numeric string epoch first
    if let Ok(num) = trimmed.parse::<i64>() {
        return epoch_to_encoded(num, unit, fmt);
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 10 && bytes[4] == b'-' && bytes[7] == b'-' {
        let y: i32 = trimmed[0..4].parse().ok()?;
        let m: u32 = trimmed[5..7].parse().ok()?;
        let d: u32 = trimmed[8..10].parse().ok()?;
        return encode_ymd(y, m, d, fmt);
    }
    None
}

/// Converts an epoch timestamp (Int/UInt/Float seconds or ms), Polars `Date`/`Datetime`, or ISO-8601
/// string column into a `UInt32` `YYYYMMDD` or `(year << 4) | month` bit-packed column.
pub fn with_unix_date(df: &DataFrame, opts: &UnixDateOpts) -> Result<DataFrame, String> {
    let fmt = match opts.format.to_ascii_lowercase().as_str() {
        "yyyymmdd" | "date" => DateOutputFormat::YyyyMmDd,
        "year_month" | "ym" | "yearmonth" => DateOutputFormat::YearMonth,
        other => {
            return Err(format!(
                "unsupported withUnixDate format '{other}' (expected 'yyyymmdd' or 'year_month')"
            ));
        }
    };
    let unit = match opts
        .unit
        .as_deref()
        .unwrap_or("auto")
        .to_ascii_lowercase()
        .as_str()
    {
        "auto" => EpochUnit::Auto,
        "s" | "sec" | "seconds" => EpochUnit::Seconds,
        "ms" | "millis" | "milliseconds" => EpochUnit::Milliseconds,
        other => {
            return Err(format!(
                "unsupported withUnixDate unit '{other}' (expected 'auto', 's', or 'ms')"
            ));
        }
    };

    let col = df.column(&opts.source).map_err(|e| e.to_string())?;
    let series = col.as_materialized_series().rechunk();
    let height = series.len();
    let mut out: Vec<Option<u32>> = Vec::with_capacity(height);

    match series.dtype() {
        DataType::Int64 => {
            let ca = series.i64().map_err(|e| e.to_string())?;
            for opt in ca.iter() {
                out.push(opt.and_then(|v| epoch_to_encoded(v, unit, fmt)));
            }
        }
        DataType::Int32 => {
            let ca = series.i32().map_err(|e| e.to_string())?;
            for opt in ca.iter() {
                out.push(opt.and_then(|v| epoch_to_encoded(v as i64, unit, fmt)));
            }
        }
        DataType::UInt64 => {
            let ca = series.u64().map_err(|e| e.to_string())?;
            for opt in ca.iter() {
                out.push(
                    opt.and_then(|v| i64::try_from(v).ok())
                        .and_then(|v| epoch_to_encoded(v, unit, fmt)),
                );
            }
        }
        DataType::UInt32 => {
            let ca = series.u32().map_err(|e| e.to_string())?;
            for opt in ca.iter() {
                out.push(opt.and_then(|v| epoch_to_encoded(v as i64, unit, fmt)));
            }
        }
        DataType::Float64 => {
            let ca = series.f64().map_err(|e| e.to_string())?;
            for opt in ca.iter() {
                out.push(opt.and_then(|v| {
                    if v.is_finite() {
                        epoch_to_encoded(v.trunc() as i64, unit, fmt)
                    } else {
                        None
                    }
                }));
            }
        }
        DataType::Date => {
            let ca = series.date().map_err(|e| e.to_string())?;
            for opt in ca.physical().iter() {
                out.push(opt.and_then(|days| {
                    let (y, m, d) = civil_from_days(days as i64);
                    encode_ymd(y, m, d, fmt)
                }));
            }
        }
        DataType::Datetime(time_unit, _) => {
            let divisor: i64 = match time_unit {
                TimeUnit::Milliseconds => 1_000,
                TimeUnit::Microseconds => 1_000_000,
                TimeUnit::Nanoseconds => 1_000_000_000,
            };
            let ca = series.datetime().map_err(|e| e.to_string())?;
            for opt in ca.physical().iter() {
                out.push(opt.and_then(|ticks| {
                    let secs = ticks.div_euclid(divisor);
                    let days = secs.div_euclid(86_400);
                    let (y, m, d) = civil_from_days(days);
                    encode_ymd(y, m, d, fmt)
                }));
            }
        }
        DataType::String => {
            let ca = series.str().map_err(|e| e.to_string())?;
            for opt in ca.iter() {
                out.push(opt.and_then(|s| parse_iso_prefix(s, unit, fmt)));
            }
        }
        other => {
            return Err(format!(
                "withUnixDate does not support column '{}' of dtype {other}",
                opts.source
            ));
        }
    }

    let mut result = df.clone();
    let date_series = Series::new(opts.target.as_str().into(), out);
    result
        .with_column(date_series.into())
        .map_err(|e| e.to_string())?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_golden_vector() {
        // Standard FNV-1a 64-bit test vector: "" -> 0xcbf29ce484222325, "foobar" -> 0x85944171f73967e8
        assert_eq!(
            fnv1a_64_update(FNV1A_64_OFFSET_BASIS, b""),
            0xcbf2_9ce4_8422_2325
        );
        assert_eq!(
            fnv1a_64_update(FNV1A_64_OFFSET_BASIS, b"foobar"),
            0x8594_4171_f739_67e8
        );
    }

    #[test]
    fn civil_date_and_bitpack_golden_vectors() {
        // 1970-01-01 = epoch 0
        assert_eq!(
            epoch_to_encoded(0, EpochUnit::Auto, DateOutputFormat::YyyyMmDd),
            Some(19_700_101)
        );
        assert_eq!(
            epoch_to_encoded(0, EpochUnit::Auto, DateOutputFormat::YearMonth),
            Some((1970u32 << 4) | 1)
        );
        // 2024-02-29T12:00:00Z = 1709208000 (leap day)
        assert_eq!(
            epoch_to_encoded(1_709_208_000, EpochUnit::Auto, DateOutputFormat::YyyyMmDd),
            Some(20_240_229)
        );
        // Milliseconds auto-detection
        assert_eq!(
            epoch_to_encoded(
                1_709_208_000_000,
                EpochUnit::Auto,
                DateOutputFormat::YearMonth
            ),
            Some((2024u32 << 4) | 2)
        );
        // Explicit ms unit for timestamps between 1970 and 1973 (< 100_000_000_000 ms)
        // 1971-06-15T00:00:00Z = 45_792_000_000 ms
        assert_eq!(
            epoch_to_encoded(
                45_792_000_000,
                EpochUnit::Milliseconds,
                DateOutputFormat::YyyyMmDd
            ),
            Some(19_710_615)
        );
        // i64::MIN must not panic (returns None since year < 0)
        assert_eq!(
            epoch_to_encoded(i64::MIN, EpochUnit::Auto, DateOutputFormat::YyyyMmDd),
            None
        );
        // ISO string
        assert_eq!(
            parse_iso_prefix(
                "2026-12-10T18:10:55Z",
                EpochUnit::Auto,
                DateOutputFormat::YyyyMmDd
            ),
            Some(20_261_210)
        );
    }

    #[test]
    fn with_unix_date_supports_polars_datetime() {
        // 2024-02-29T12:00:00Z in milliseconds = 1_709_208_000_000
        let ms = Series::new("ts".into(), &[Some(1_709_208_000_000i64), None])
            .cast(&DataType::Datetime(TimeUnit::Milliseconds, None))
            .unwrap();
        let df = DataFrame::new_infer_height(vec![ms.into()]).unwrap();
        let opts = UnixDateOpts {
            source: "ts".to_string(),
            target: "ymd".to_string(),
            format: "yyyymmdd".to_string(),
            unit: None,
        };
        let out = with_unix_date(&df, &opts).unwrap();
        let ymd = out.column("ymd").unwrap().u32().unwrap();
        assert_eq!(ymd.get(0), Some(20_240_229));
        assert_eq!(ymd.get(1), None);
    }
}
