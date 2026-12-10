//! Generational handle registry backed by `parking_lot::RwLock<SlotMap>`.
//!
//! Using `parking_lot::RwLock` ensures that a caught panic inside `catch_unwind`
//! never poisons the global handle table.

use std::sync::OnceLock;

use parking_lot::RwLock;
use polars::prelude::{DataFrame, LazyFrame};
use slotmap::{DefaultKey, Key, KeyData, SlotMap};

/// Native objects managed across the `bun:ffi` boundary.
pub enum HandleEntry {
    DataFrame(DataFrame),
    LazyFrame(LazyFrame),
}

static REGISTRY: OnceLock<RwLock<SlotMap<DefaultKey, HandleEntry>>> = OnceLock::new();

fn registry() -> &'static RwLock<SlotMap<DefaultKey, HandleEntry>> {
    REGISTRY.get_or_init(|| RwLock::new(SlotMap::new()))
}

/// Inserts a handle entry and returns its generational `u64` FFI key.
pub fn insert(entry: HandleEntry) -> u64 {
    let key = registry().write().insert(entry);
    key.data().as_ffi()
}

/// Removes a handle entry by its FFI key. Returns `true` if a live entry was freed.
pub fn remove(handle: u64) -> bool {
    let key = DefaultKey::from(KeyData::from_ffi(handle));
    registry().write().remove(key).is_some()
}

/// Returns the number of currently live handles (useful for leak detection tests).
pub fn live_count() -> usize {
    registry().read().len()
}
