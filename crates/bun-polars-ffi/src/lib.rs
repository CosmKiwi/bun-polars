//! `bun:ffi` C-ABI entrypoints for `@cosmkiwi/bun-polars`.

pub mod abi;
pub mod export;
pub mod polars_compat;
pub mod registry;
pub mod scalars;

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
#[no_mangle]
pub unsafe extern "C" fn bp_version(out_ptr: *mut *mut u8, out_len: *mut usize) -> i32 {
    abi::ffi_try(|| {
        let bytes = env!("CARGO_PKG_VERSION").as_bytes().to_vec();
        abi::write_owned_bytes(bytes, out_ptr, out_len)
    })
}

/// Writes the compiled `polars` crate version UTF-8 bytes to `(out_ptr, out_len)`.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[no_mangle]
pub unsafe extern "C" fn bp_polars_version(out_ptr: *mut *mut u8, out_len: *mut usize) -> i32 {
    abi::ffi_try(|| {
        let bytes = polars_compat::polars_version().as_bytes().to_vec();
        abi::write_owned_bytes(bytes, out_ptr, out_len)
    })
}

/// Writes the last thread-local error message UTF-8 bytes to `(out_ptr, out_len)`.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[no_mangle]
pub unsafe extern "C" fn bp_last_error(out_ptr: *mut *mut u8, out_len: *mut usize) -> i32 {
    let msg = abi::get_last_error();
    match abi::write_owned_bytes(msg.into_bytes(), out_ptr, out_len) {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

/// Frees a byte buffer previously returned by a `bun-polars-ffi` function.
///
/// # Safety
/// `ptr` and `len` must match an unfreed buffer returned by this library.
#[no_mangle]
pub unsafe extern "C" fn bp_free_bytes(ptr: *mut u8, len: usize) {
    abi::free_owned_bytes(ptr, len);
}

/// Disposes a generational handle. Safe to call multiple times (stale handles are ignored).
#[no_mangle]
pub extern "C" fn bp_dispose_handle(handle: u64) -> i32 {
    abi::ffi_try(|| {
        let _ = registry::remove(handle);
        Ok(())
    })
}

/// Returns the number of live handles currently stored in the registry.
#[no_mangle]
pub extern "C" fn bp_live_handle_count() -> u64 {
    registry::live_count() as u64
}

/// Verifies that Polars and `cosmkiwi-spatial-core` link and execute cleanly.
#[no_mangle]
pub extern "C" fn bp_smoke_test() -> i32 {
    abi::ffi_try(|| {
        let h = polars_compat::smoke_dataframe_height()?;
        if h != 0 {
            return Err(format!("expected empty DataFrame height 0, got {h}"));
        }
        if !cosmkiwi_spatial_core::is_parallel_enabled() {
            return Err("expected cosmkiwi-spatial-core parallel feature to be enabled".to_string());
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
#[no_mangle]
pub unsafe extern "C" fn bp_scan_parquet(path_ptr: *const u8, path_len: usize) -> u64 {
    abi::ffi_try_handle(|| {
        let path = abi::read_str(path_ptr, path_len)?;
        let lf = polars_compat::scan_parquet(path)?;
        Ok(registry::insert(HandleEntry::LazyFrame(lf)))
    })
}

/// Eagerly reads a Parquet file and returns a `DataFrame` handle (`0` on error).
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[no_mangle]
pub unsafe extern "C" fn bp_read_parquet(
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| {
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
#[no_mangle]
pub unsafe extern "C" fn bp_scan_csv(
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| {
        let path = abi::read_str(path_ptr, path_len)?;
        let opts: CsvOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let lf = polars_compat::scan_csv(path, &opts)?;
        Ok(registry::insert(HandleEntry::LazyFrame(lf)))
    })
}

/// Eagerly reads a CSV file and returns a `DataFrame` handle (`0` on error).
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[no_mangle]
pub unsafe extern "C" fn bp_read_csv(
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| {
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
#[no_mangle]
pub unsafe extern "C" fn bp_read_ndjson(bytes_ptr: *const u8, bytes_len: usize) -> u64 {
    abi::ffi_try_handle(|| {
        let bytes = abi::read_bytes(bytes_ptr, bytes_len)?;
        let df = polars_compat::read_ndjson(bytes)?;
        Ok(registry::insert(HandleEntry::DataFrame(df)))
    })
}

/// Reads Arrow IPC bytes in memory and returns a `DataFrame` handle (`0` on error).
///
/// # Safety
/// `bytes_ptr` must be valid for `bytes_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn bp_read_ipc(bytes_ptr: *const u8, bytes_len: usize) -> u64 {
    abi::ffi_try_handle(|| {
        let bytes = abi::read_bytes(bytes_ptr, bytes_len)?;
        let df = polars_compat::read_ipc(bytes)?;
        Ok(registry::insert(HandleEntry::DataFrame(df)))
    })
}

/// Writes a `DataFrame` to an Arrow IPC byte buffer owned by the caller.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[no_mangle]
pub unsafe extern "C" fn bp_write_ipc(
    df_handle: u64,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| {
        let mut df = registry::clone_df(df_handle)?;
        let bytes = polars_compat::write_ipc(&mut df)?;
        abi::write_owned_bytes(bytes, out_ptr, out_len)
    })
}

/// Writes a `DataFrame` to a Parquet file on disk.
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[no_mangle]
pub unsafe extern "C" fn bp_write_parquet(
    df_handle: u64,
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> i32 {
    abi::ffi_try(|| {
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
#[no_mangle]
pub unsafe extern "C" fn bp_sink_parquet(
    lf_handle: u64,
    path_ptr: *const u8,
    path_len: usize,
    opts_ptr: *const u8,
    opts_len: usize,
) -> i32 {
    abi::ffi_try(|| {
        let path = abi::read_str(path_ptr, path_len)?;
        let opts: WriteParquetOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let lf = registry::clone_as_lazy(lf_handle)?;
        polars_compat::sink_parquet(lf, path, &opts)
    })
}

/// Creates an empty `DataFrame` handle for incremental columnar construction (`fromColumns`).
#[no_mangle]
pub extern "C" fn bp_df_empty() -> u64 {
    abi::ffi_try_handle(|| Ok(registry::insert(HandleEntry::DataFrame(DataFrame::empty()))))
}

/// Appends a numeric or boolean column to an existing `DataFrame` handle in-place.
///
/// # Safety
/// Input pointers must be valid for their respective byte lengths.
#[no_mangle]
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
    abi::ffi_try(|| {
        let name = abi::read_str(name_ptr, name_len)?;
        let raw = abi::read_bytes(data_ptr, data_byte_len)?;
        let validity = if validity_len > 0 {
            Some(abi::read_bytes(validity_ptr, validity_len)?)
        } else {
            None
        };
        let series = export::series_from_typed_bytes(name, dtype_tag, raw, elem_len, validity)?;
        registry::with_df_mut(df_handle, |df| {
            df.with_column(series.into()).map(|_| ()).map_err(|e| e.to_string())
        })
    })
}

/// Appends a `String` or `Binary` column from contiguous `u32` offsets + bytes + optional validity.
///
/// # Safety
/// Input pointers must be valid for their respective lengths.
#[no_mangle]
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
    abi::ffi_try(|| {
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
        registry::with_df_mut(df_handle, |df| {
            df.with_column(series.into()).map(|_| ()).map_err(|e| e.to_string())
        })
    })
}

// ---------------------------------------------------------------------------
// Execution, Concatenation, Metadata & Inspection
// ---------------------------------------------------------------------------

/// Materializes a `LazyFrame` into a `DataFrame` handle.
#[no_mangle]
pub extern "C" fn bp_lf_collect(lf_handle: u64, streaming: u8) -> u64 {
    abi::ffi_try_handle(|| {
        let lf = registry::clone_as_lazy(lf_handle)?;
        let df = polars_compat::collect_lazy(lf, streaming != 0)?;
        Ok(registry::insert(HandleEntry::DataFrame(df)))
    })
}

/// Converts a `DataFrame` handle into a `LazyFrame` handle without disposing the original.
#[no_mangle]
pub extern "C" fn bp_df_lazy(df_handle: u64) -> u64 {
    abi::ffi_try_handle(|| {
        let df = registry::clone_df(df_handle)?;
        Ok(registry::insert(HandleEntry::LazyFrame(df.lazy())))
    })
}

/// Concatenates an array of `DataFrame` handles (`how_tag`: `0` = vertical, `1` = diagonal).
///
/// # Safety
/// `handles_ptr` must be valid for `handles_len` `u64` elements.
#[no_mangle]
pub unsafe extern "C" fn bp_df_concat(
    handles_ptr: *const u64,
    handles_len: usize,
    how_tag: u8,
) -> u64 {
    abi::ffi_try_handle(|| {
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
#[no_mangle]
pub unsafe extern "C" fn bp_lf_concat(
    handles_ptr: *const u64,
    handles_len: usize,
    how_tag: u8,
) -> u64 {
    abi::ffi_try_handle(|| {
        if handles_len == 0 || handles_ptr.is_null() {
            return Err("concat requires at least one LazyFrame handle".to_string());
        }
        let handles = std::slice::from_raw_parts(handles_ptr, handles_len);
        let mut lfs = Vec::with_capacity(handles.len());
        for &h in handles {
            lfs.push(registry::clone_as_lazy(h)?);
        }
        let lf = polars_compat::concat_lazy(lfs, how_tag == 1)?;
        Ok(registry::insert(HandleEntry::LazyFrame(lf)))
    })
}

/// Writes the row count of a `DataFrame` to `out_height`.
///
/// # Safety
/// `out_height` must be a valid, non-null writable pointer.
#[no_mangle]
pub unsafe extern "C" fn bp_df_height(df_handle: u64, out_height: *mut u64) -> i32 {
    abi::ffi_try(|| {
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
#[no_mangle]
pub unsafe extern "C" fn bp_df_schema_json(
    df_handle: u64,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| {
        let fields = registry::with_df(df_handle, |df| Ok(polars_compat::schema_fields(df)))?;
        let json = serde_json::to_vec(&fields).map_err(|e| e.to_string())?;
        abi::write_owned_bytes(json, out_ptr, out_len)
    })
}

/// Slices a `DataFrame` and returns a new `DataFrame` handle.
#[no_mangle]
pub extern "C" fn bp_df_slice(df_handle: u64, offset: i64, len: u64) -> u64 {
    abi::ffi_try_handle(|| {
        let sliced = registry::with_df(df_handle, |df| Ok(df.slice(offset, len as usize)))?;
        Ok(registry::insert(HandleEntry::DataFrame(sliced)))
    })
}

/// Serializes a slice of rows to JSON for UI previews and test assertions.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null writable pointers.
#[no_mangle]
pub unsafe extern "C" fn bp_df_rows_json(
    df_handle: u64,
    offset: i64,
    len: u64,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    abi::ffi_try(|| {
        let json =
            registry::with_df(df_handle, |df| polars_compat::rows_to_json(df, offset, len as usize))?;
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
#[no_mangle]
pub unsafe extern "C" fn bp_sql_execute(
    self_handle: u64,
    query_ptr: *const u8,
    query_len: usize,
    tables_ptr: *const u8,
    tables_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| {
        let query = abi::read_str(query_ptr, query_len)?;
        let table_refs: Vec<NamedTableRef> = abi::read_optional_json(tables_ptr, tables_len)?;

        let self_lf = registry::clone_as_lazy(self_handle)?;
        let mut named = Vec::with_capacity(table_refs.len());
        for t in table_refs {
            let h: u64 = t
                .handle
                .parse()
                .map_err(|_| format!("invalid handle string '{}' for table '{}'", t.handle, t.name))?;
            named.push((t.name, registry::clone_as_lazy(h)?));
        }

        let result_lf = polars_compat::sql_execute(self_lf, named, query)?;
        Ok(registry::insert(HandleEntry::LazyFrame(result_lf)))
    })
}

// ---------------------------------------------------------------------------
// Native Scalar Helpers
// ---------------------------------------------------------------------------

/// Computes an FNV-1a 64-bit hash across one or more columns, returning a new `DataFrame` handle.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[no_mangle]
pub unsafe extern "C" fn bp_df_with_hash64(
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| {
        let opts: scalars::Hash64Opts = abi::read_json(opts_ptr, opts_len)?;
        let out_df = registry::with_df(df_handle, |df| scalars::with_hash64(df, &opts))?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

/// Converts an epoch/ISO/Date column into `YYYYMMDD` or `(year << 4) | month` `UInt32` values.
///
/// # Safety
/// `opts_ptr` must be valid for `opts_len` UTF-8 JSON bytes.
#[no_mangle]
pub unsafe extern "C" fn bp_df_with_unix_date(
    df_handle: u64,
    opts_ptr: *const u8,
    opts_len: usize,
) -> u64 {
    abi::ffi_try_handle(|| {
        let opts: scalars::UnixDateOpts = abi::read_json(opts_ptr, opts_len)?;
        let out_df = registry::with_df(df_handle, |df| scalars::with_unix_date(df, &opts))?;
        Ok(registry::insert(HandleEntry::DataFrame(out_df)))
    })
}

// ---------------------------------------------------------------------------
// Columnar Export (`toTypedArray`, `toBinaryBuffers`)
// ---------------------------------------------------------------------------

/// Exports a numeric or boolean column as contiguous raw bytes + optional dense validity mask.
///
/// # Safety
/// All input and output pointers must be valid.
#[no_mangle]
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
    abi::ffi_try(|| {
        let col_name = abi::read_str(name_ptr, name_len)?;
        let opts: export::ToTypedArrayOpts = abi::read_optional_json(opts_ptr, opts_len)?;
        let exported =
            registry::with_df(df_handle, |df| export::export_typed_array(df, col_name, &opts))?;

        let meta_json = serde_json::to_vec(&exported.meta).map_err(|e| e.to_string())?;
        abi::write_owned_bytes(meta_json, out_meta_ptr, out_meta_len)?;
        abi::write_owned_bytes(exported.data, out_data_ptr, out_data_len)?;
        abi::write_owned_bytes(exported.validity.unwrap_or_default(), out_val_ptr, out_val_len)?;
        Ok(())
    })
}

/// Exports a `String` or `Binary` column as contiguous `(offsets, data, validity?)` buffers.
///
/// # Safety
/// All input and output pointers must be valid.
#[no_mangle]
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
    abi::ffi_try(|| {
        let col_name = abi::read_str(name_ptr, name_len)?;
        let exported =
            registry::with_df(df_handle, |df| export::export_binary_buffers(df, col_name))?;

        let meta_json = serde_json::to_vec(&exported.meta).map_err(|e| e.to_string())?;
        abi::write_owned_bytes(meta_json, out_meta_ptr, out_meta_len)?;
        abi::write_owned_bytes(exported.offsets, out_offsets_ptr, out_offsets_len)?;
        abi::write_owned_bytes(exported.data, out_data_ptr, out_data_len)?;
        abi::write_owned_bytes(exported.validity.unwrap_or_default(), out_val_ptr, out_val_len)?;
        Ok(())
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
            assert_eq!(std::str::from_utf8(slice).unwrap(), env!("CARGO_PKG_VERSION"));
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
