//! Panic-safe FFI boundary, thread-local error channel, and owned byte buffer helpers.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};

use serde::de::DeserializeOwned;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records an error message in the thread-local error slot.
pub fn set_last_error(msg: impl Into<String>) {
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = msg.into();
    });
}

/// Clears the thread-local error slot.
pub fn clear_last_error() {
    LAST_ERROR.with(|slot| {
        slot.borrow_mut().clear();
    });
}

/// Returns a copy of the current thread-local error message.
pub fn get_last_error() -> String {
    LAST_ERROR.with(|slot| slot.borrow().clone())
}

fn format_panic(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        format!("Rust panic: {s}")
    } else if let Some(s) = payload.downcast_ref::<String>() {
        format!("Rust panic: {s}")
    } else {
        "Rust panic: unknown payload".to_string()
    }
}

/// Executes a fallible FFI closure inside `catch_unwind`, recording any `Err` or panic
/// in `LAST_ERROR` and returning `0` on success or `-1` on failure.
pub fn ffi_try<F>(f: F) -> i32
where
    F: FnOnce() -> Result<(), String>,
{
    clear_last_error();
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => 0,
        Ok(Err(err)) => {
            set_last_error(err);
            -1
        }
        Err(payload) => {
            set_last_error(format_panic(payload));
            -1
        }
    }
}

/// Executes a handle-returning FFI closure inside `catch_unwind`, returning `0` on failure.
pub fn ffi_try_handle<F>(f: F) -> u64
where
    F: FnOnce() -> Result<u64, String>,
{
    clear_last_error();
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(handle)) => handle,
        Ok(Err(err)) => {
            set_last_error(err);
            0
        }
        Err(payload) => {
            set_last_error(format_panic(payload));
            0
        }
    }
}

/// Reads an input byte slice passed from JS. Returns an empty slice when `len == 0`.
///
/// # Safety
/// If `len > 0`, `ptr` must be non-null and valid for `len` bytes.
pub unsafe fn read_bytes<'a>(ptr: *const u8, len: usize) -> Result<&'a [u8], String> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err("null input buffer pointer with non-zero length".to_string());
    }
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// Reads a UTF-8 string slice passed from JS.
///
/// # Safety
/// If `len > 0`, `ptr` must be non-null and valid for `len` bytes.
pub unsafe fn read_str<'a>(ptr: *const u8, len: usize) -> Result<&'a str, String> {
    let bytes = unsafe { read_bytes(ptr, len)? };
    std::str::from_utf8(bytes).map_err(|e| format!("invalid UTF-8 input across FFI: {e}"))
}

/// Deserializes an optional JSON options payload, falling back to `T::default()` when empty.
///
/// # Safety
/// If `len > 0`, `ptr` must be non-null and valid for `len` bytes.
pub unsafe fn read_optional_json<T: DeserializeOwned + Default>(
    ptr: *const u8,
    len: usize,
) -> Result<T, String> {
    let s = unsafe { read_str(ptr, len)? };
    if s.trim().is_empty() {
        return Ok(T::default());
    }
    serde_json::from_str(s).map_err(|e| format!("invalid JSON options: {e}"))
}

/// Deserializes a required JSON payload.
///
/// # Safety
/// If `len > 0`, `ptr` must be non-null and valid for `len` bytes.
pub unsafe fn read_json<T: DeserializeOwned>(ptr: *const u8, len: usize) -> Result<T, String> {
    let s = unsafe { read_str(ptr, len)? };
    serde_json::from_str(s).map_err(|e| format!("invalid JSON payload: {e}"))
}

/// Transfers ownership of a `Vec<u8>` to the FFI caller by converting it to a
/// `Box<[u8]>` (ensuring `capacity == len`).
///
/// The caller MUST release the buffer with `bp_free_bytes(ptr, len)`.
///
/// # Safety
/// `out_ptr` and `out_len` must be valid, non-null, aligned writable pointers.
pub unsafe fn write_owned_bytes(
    bytes: Vec<u8>,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> Result<(), String> {
    if out_ptr.is_null() || out_len.is_null() {
        return Err("null output pointer passed across FFI".to_string());
    }
    if bytes.is_empty() {
        unsafe {
            *out_ptr = std::ptr::null_mut();
            *out_len = 0;
        }
        return Ok(());
    }
    let boxed = bytes.into_boxed_slice();
    let len = boxed.len();
    let raw = Box::into_raw(boxed) as *mut u8;
    unsafe {
        *out_ptr = raw;
        *out_len = len;
    }
    Ok(())
}

/// Reclaims a byte buffer previously allocated by [`write_owned_bytes`].
///
/// # Safety
/// `ptr` and `len` must exactly match a pair produced by [`write_owned_bytes`]
/// and must not have been freed previously.
pub unsafe fn free_owned_bytes(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let slice_ptr = std::ptr::slice_from_raw_parts_mut(ptr, len);
    let _ = unsafe { Box::from_raw(slice_ptr) };
}
