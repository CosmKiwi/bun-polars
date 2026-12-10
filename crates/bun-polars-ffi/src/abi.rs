//! Panic-safe FFI boundary, thread-local error channel, and owned byte buffer helpers.

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};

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
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                format!("Rust panic: {s}")
            } else if let Some(s) = payload.downcast_ref::<String>() {
                format!("Rust panic: {s}")
            } else {
                "Rust panic: unknown payload".to_string()
            };
            set_last_error(msg);
            -1
        }
    }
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
    let boxed = bytes.into_boxed_slice();
    let len = boxed.len();
    let raw = Box::into_raw(boxed) as *mut u8;
    *out_ptr = raw;
    *out_len = len;
    Ok(())
}

/// Reclaims a byte buffer previously allocated by [`write_owned_bytes`].
///
/// # Safety
/// `ptr` and `len` must exactly match a pair produced by [`write_owned_bytes`]
/// and must not have been freed previously.
pub unsafe fn free_owned_bytes(ptr: *mut u8, len: usize) {
    if ptr.is_null() {
        return;
    }
    let slice_ptr = std::ptr::slice_from_raw_parts_mut(ptr, len);
    let _ = Box::from_raw(slice_ptr);
}
