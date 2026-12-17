//! High-throughput columnar extraction (`toTypedArray`, `toBinaryBuffers`) and
//! columnar DataFrame construction (`fromColumns`) without per-row JS object materialization.

use polars::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypedArrayMeta {
    pub dtype: &'static str,
    pub len: usize,
    pub has_validity: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToTypedArrayOpts {
    pub fill_null: Option<f64>,
}

pub struct TypedArrayExport {
    pub meta: TypedArrayMeta,
    pub data: Vec<u8>,
    pub validity: Option<Vec<u8>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryBuffersMeta {
    pub len: usize,
    pub offset_width: u8,
    pub has_validity: bool,
    pub is_utf8: bool,
}

pub struct BinaryBuffersExport {
    pub meta: BinaryBuffersMeta,
    pub offsets: Vec<u8>,
    pub data: Vec<u8>,
    pub validity: Option<Vec<u8>>,
}

macro_rules! export_numeric_ca {
    ($ca:expr, $dtype_str:expr, $ty:ty, $fill_null:expr) => {{
        let len = $ca.len();
        let has_nulls = $ca.null_count() > 0;
        let elem_size = std::mem::size_of::<$ty>();
        let mut data = Vec::<u8>::with_capacity(len * elem_size);

        let validity = if !has_nulls {
            for arr in $ca.downcast_iter() {
                let slice: &[$ty] = arr.values().as_slice();
                let byte_slice = unsafe {
                    std::slice::from_raw_parts(slice.as_ptr() as *const u8, slice.len() * elem_size)
                };
                data.extend_from_slice(byte_slice);
            }
            None
        } else if let Some(fill) = $fill_null {
            let fill_val = fill as $ty;
            for opt in $ca.iter() {
                let v = opt.unwrap_or(fill_val);
                data.extend_from_slice(&v.to_ne_bytes());
            }
            None
        } else {
            let mut val_mask = Vec::<u8>::with_capacity(len);
            for arr in $ca.downcast_iter() {
                let slice: &[$ty] = arr.values().as_slice();
                let byte_slice = unsafe {
                    std::slice::from_raw_parts(slice.as_ptr() as *const u8, slice.len() * elem_size)
                };
                data.extend_from_slice(byte_slice);
                if let Some(bm) = arr.validity() {
                    val_mask.extend(bm.iter().map(u8::from));
                } else {
                    val_mask.resize(val_mask.len() + slice.len(), 1);
                }
            }
            Some(val_mask)
        };

        Ok(TypedArrayExport {
            meta: TypedArrayMeta {
                dtype: $dtype_str,
                len,
                has_validity: validity.is_some(),
            },
            data,
            validity,
        })
    }};
}

/// Exports a numeric or boolean column as contiguous raw bytes + optional
/// dense validity mask (`1` = valid, `0` = null) without unnecessary rechunking.
pub fn export_typed_array(
    df: &DataFrame,
    col_name: &str,
    opts: &ToTypedArrayOpts,
) -> Result<TypedArrayExport, String> {
    let col = df.column(col_name).map_err(|e| e.to_string())?;
    let series = col.as_materialized_series();

    match series.dtype() {
        DataType::UInt8 => export_numeric_ca!(
            series.u8().map_err(|e| e.to_string())?,
            "u8",
            u8,
            opts.fill_null
        ),
        DataType::UInt16 => export_numeric_ca!(
            series.u16().map_err(|e| e.to_string())?,
            "u16",
            u16,
            opts.fill_null
        ),
        DataType::UInt32 => export_numeric_ca!(
            series.u32().map_err(|e| e.to_string())?,
            "u32",
            u32,
            opts.fill_null
        ),
        DataType::UInt64 => export_numeric_ca!(
            series.u64().map_err(|e| e.to_string())?,
            "u64",
            u64,
            opts.fill_null
        ),
        DataType::Int8 => export_numeric_ca!(
            series.i8().map_err(|e| e.to_string())?,
            "i8",
            i8,
            opts.fill_null
        ),
        DataType::Int16 => export_numeric_ca!(
            series.i16().map_err(|e| e.to_string())?,
            "i16",
            i16,
            opts.fill_null
        ),
        DataType::Int32 => export_numeric_ca!(
            series.i32().map_err(|e| e.to_string())?,
            "i32",
            i32,
            opts.fill_null
        ),
        DataType::Int64 => export_numeric_ca!(
            series.i64().map_err(|e| e.to_string())?,
            "i64",
            i64,
            opts.fill_null
        ),
        DataType::Float32 => export_numeric_ca!(
            series.f32().map_err(|e| e.to_string())?,
            "f32",
            f32,
            opts.fill_null
        ),
        DataType::Float64 => export_numeric_ca!(
            series.f64().map_err(|e| e.to_string())?,
            "f64",
            f64,
            opts.fill_null
        ),
        DataType::Date => export_numeric_ca!(
            series.date().map_err(|e| e.to_string())?.physical(),
            "i32",
            i32,
            opts.fill_null
        ),
        DataType::Datetime(_, _) => export_numeric_ca!(
            series.datetime().map_err(|e| e.to_string())?.physical(),
            "i64",
            i64,
            opts.fill_null
        ),
        DataType::Boolean => {
            let ca = series.bool().map_err(|e| e.to_string())?;
            let len = ca.len();
            let has_nulls = ca.null_count() > 0;
            let mut data = Vec::<u8>::with_capacity(len);
            let validity = if !has_nulls {
                for opt in ca.iter() {
                    data.push(u8::from(opt.unwrap_or(false)));
                }
                None
            } else if let Some(fill) = opts.fill_null {
                let fill_b = u8::from(fill != 0.0);
                for opt in ca.iter() {
                    data.push(opt.map(u8::from).unwrap_or(fill_b));
                }
                None
            } else {
                let mut mask = Vec::<u8>::with_capacity(len);
                for opt in ca.iter() {
                    match opt {
                        Some(b) => {
                            data.push(u8::from(b));
                            mask.push(1);
                        }
                        None => {
                            data.push(0);
                            mask.push(0);
                        }
                    }
                }
                Some(mask)
            };
            Ok(TypedArrayExport {
                meta: TypedArrayMeta {
                    dtype: "bool",
                    len,
                    has_validity: validity.is_some(),
                },
                data,
                validity,
            })
        }
        other => Err(format!(
            "toTypedArray does not support column '{col_name}' of dtype {other}"
        )),
    }
}

/// Exports a `String` (`Utf8View`) or `Binary` (`BinaryView`) column directly into
/// contiguous `(offsets, data, validity?)` buffers in a single pass without rechunking.
/// Uses `u32` offsets by default and upgrades to `u64` offsets if total payload exceeds `u32::MAX`.
pub fn export_binary_buffers(
    df: &DataFrame,
    col_name: &str,
) -> Result<BinaryBuffersExport, String> {
    let col = df.column(col_name).map_err(|e| e.to_string())?;
    let series = col.as_materialized_series();

    let (is_utf8, len, has_nulls) = match series.dtype() {
        DataType::String => (true, series.len(), series.null_count() > 0),
        DataType::Binary => (false, series.len(), series.null_count() > 0),
        other => {
            return Err(format!(
                "toBinaryBuffers expects String or Binary column, got '{col_name}' of dtype {other}"
            ));
        }
    };

    let mut offsets_u64 = Vec::<u64>::with_capacity(len + 1);
    offsets_u64.push(0);
    let mut data = Vec::<u8>::with_capacity(len.saturating_mul(16));
    let mut validity = if has_nulls {
        Some(Vec::<u8>::with_capacity(len))
    } else {
        None
    };

    if is_utf8 {
        let ca = series.str().map_err(|e| e.to_string())?;
        for opt in ca.iter() {
            match opt {
                Some(s) => {
                    data.extend_from_slice(s.as_bytes());
                    if let Some(v) = &mut validity {
                        v.push(1);
                    }
                }
                None => {
                    if let Some(v) = &mut validity {
                        v.push(0);
                    }
                }
            }
            offsets_u64.push(data.len() as u64);
        }
    } else {
        let ca = series.binary().map_err(|e| e.to_string())?;
        for opt in ca.iter() {
            match opt {
                Some(b) => {
                    data.extend_from_slice(b);
                    if let Some(v) = &mut validity {
                        v.push(1);
                    }
                }
                None => {
                    if let Some(v) = &mut validity {
                        v.push(0);
                    }
                }
            }
            offsets_u64.push(data.len() as u64);
        }
    }

    let use_u64 = data.len() > u32::MAX as usize;
    let offset_width: u8 = if use_u64 { 8 } else { 4 };
    let offsets = if use_u64 {
        let byte_slice = unsafe {
            std::slice::from_raw_parts(
                offsets_u64.as_ptr() as *const u8,
                offsets_u64.len() * std::mem::size_of::<u64>(),
            )
        };
        byte_slice.to_vec()
    } else {
        let offsets_u32: Vec<u32> = offsets_u64.into_iter().map(|v| v as u32).collect();
        let byte_slice = unsafe {
            std::slice::from_raw_parts(
                offsets_u32.as_ptr() as *const u8,
                offsets_u32.len() * std::mem::size_of::<u32>(),
            )
        };
        byte_slice.to_vec()
    };

    Ok(BinaryBuffersExport {
        meta: BinaryBuffersMeta {
            len,
            offset_width,
            has_validity: validity.is_some(),
            is_utf8,
        },
        offsets,
        data,
        validity,
    })
}

/// Numeric dtype tags shared between TypeScript `fromColumns` and Rust.
pub const DTYPE_U8: u8 = 1;
pub const DTYPE_U16: u8 = 2;
pub const DTYPE_U32: u8 = 3;
pub const DTYPE_U64: u8 = 4;
pub const DTYPE_I8: u8 = 5;
pub const DTYPE_I16: u8 = 6;
pub const DTYPE_I32: u8 = 7;
pub const DTYPE_I64: u8 = 8;
pub const DTYPE_F32: u8 = 9;
pub const DTYPE_F64: u8 = 10;
pub const DTYPE_BOOL: u8 = 11;

macro_rules! build_numeric_series {
    ($name:expr, $raw:expr, $len:expr, $validity:expr, $ty:ty) => {{
        let elem_size = std::mem::size_of::<$ty>();
        if $raw.len() != $len * elem_size {
            return Err(format!(
                "numeric buffer length mismatch for '{}': expected {} bytes, got {}",
                $name,
                $len * elem_size,
                $raw.len()
            ));
        }
        let values: Vec<$ty> = $raw
            .chunks_exact(elem_size)
            .map(|c| <$ty>::from_ne_bytes(c.try_into().unwrap()))
            .collect();
        match $validity {
            Some(mask) => {
                if mask.len() != $len {
                    return Err(format!("validity mask length mismatch for '{}'", $name));
                }
                let opts: Vec<Option<$ty>> = values
                    .into_iter()
                    .zip(mask.iter())
                    .map(|(v, &m)| if m != 0 { Some(v) } else { None })
                    .collect();
                Ok(Series::new($name.into(), opts))
            }
            None => Ok(Series::new($name.into(), values)),
        }
    }};
}

/// Builds a numeric or boolean Polars `Series` from contiguous raw bytes + optional dense validity mask.
pub fn series_from_typed_bytes(
    name: &str,
    dtype_tag: u8,
    raw: &[u8],
    len: usize,
    validity: Option<&[u8]>,
) -> Result<Series, String> {
    match dtype_tag {
        DTYPE_U8 => build_numeric_series!(name, raw, len, validity, u8),
        DTYPE_U16 => build_numeric_series!(name, raw, len, validity, u16),
        DTYPE_U32 => build_numeric_series!(name, raw, len, validity, u32),
        DTYPE_U64 => build_numeric_series!(name, raw, len, validity, u64),
        DTYPE_I8 => build_numeric_series!(name, raw, len, validity, i8),
        DTYPE_I16 => build_numeric_series!(name, raw, len, validity, i16),
        DTYPE_I32 => build_numeric_series!(name, raw, len, validity, i32),
        DTYPE_I64 => build_numeric_series!(name, raw, len, validity, i64),
        DTYPE_F32 => build_numeric_series!(name, raw, len, validity, f32),
        DTYPE_F64 => build_numeric_series!(name, raw, len, validity, f64),
        DTYPE_BOOL => {
            if raw.len() != len {
                return Err(format!("bool buffer length mismatch for '{name}'"));
            }
            match validity {
                Some(mask) => {
                    if mask.len() != len {
                        return Err(format!("validity mask length mismatch for '{name}'"));
                    }
                    let opts: Vec<Option<bool>> = raw
                        .iter()
                        .zip(mask.iter())
                        .map(|(&b, &m)| if m != 0 { Some(b != 0) } else { None })
                        .collect();
                    Ok(Series::new(name.into(), opts))
                }
                None => {
                    let vals: Vec<bool> = raw.iter().map(|&b| b != 0).collect();
                    Ok(Series::new(name.into(), vals))
                }
            }
        }
        other => Err(format!("unknown numeric dtype tag: {other}")),
    }
}

/// Builds a `String` or `Binary` Polars `Series` from contiguous `u32` offsets + data + optional validity mask.
pub fn series_from_binary_buffers(
    name: &str,
    is_utf8: bool,
    offsets: &[u32],
    data: &[u8],
    validity: Option<&[u8]>,
) -> Result<Series, String> {
    if offsets.is_empty() {
        return Err(format!("offsets buffer cannot be empty for '{name}'"));
    }
    if offsets[0] != 0 {
        return Err(format!(
            "offsets[0] must be 0 for '{name}', got {}",
            offsets[0]
        ));
    }
    let len = offsets.len() - 1;
    if let Some(mask) = validity
        && mask.len() != len
    {
        return Err(format!("validity mask length mismatch for '{name}'"));
    }

    // Validate monotonic offsets and bounds across all rows (including null rows).
    for i in 0..len {
        let start = offsets[i] as usize;
        let end = offsets[i + 1] as usize;
        if end < start || end > data.len() {
            return Err(format!(
                "invalid slice offsets [{start}..{end}] at row {i} for '{name}' (data len={})",
                data.len()
            ));
        }
    }

    if is_utf8 {
        let mut out: Vec<Option<&str>> = Vec::with_capacity(len);
        for i in 0..len {
            if validity.is_some_and(|m| m[i] == 0) {
                out.push(None);
                continue;
            }
            let start = offsets[i] as usize;
            let end = offsets[i + 1] as usize;
            let s = std::str::from_utf8(&data[start..end])
                .map_err(|e| format!("invalid UTF-8 in column '{name}' at row {i}: {e}"))?;
            out.push(Some(s));
        }
        Ok(Series::new(name.into(), out))
    } else {
        let mut out: Vec<Option<&[u8]>> = Vec::with_capacity(len);
        for i in 0..len {
            if validity.is_some_and(|m| m[i] == 0) {
                out.push(None);
                continue;
            }
            let start = offsets[i] as usize;
            let end = offsets[i + 1] as usize;
            out.push(Some(&data[start..end]));
        }
        Ok(Series::new(name.into(), out))
    }
}
