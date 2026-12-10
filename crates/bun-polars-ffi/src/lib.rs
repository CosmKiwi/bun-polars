//! `bun:ffi` C-ABI entrypoints for `@cosmkiwi/bun-polars`.

pub mod abi;
pub mod polars_compat;
pub mod registry;

/// Writes the `bun-polars-ffi` crate version UTF-8 bytes to `(out_ptr, out_len)`.
/// Caller must free with `bp_free_bytes`.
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
/// Caller must free with `bp_free_bytes`.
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
/// Caller must free with `bp_free_bytes`.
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
        let handle = registry::insert(registry::HandleEntry::DataFrame(
            polars::prelude::DataFrame::empty(),
        ));
        assert!(registry::remove(handle));
        assert!(!registry::remove(handle));
    }
}
