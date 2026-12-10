//! Generational handle registry backed by `parking_lot::RwLock<SlotMap>`.
//!
//! Using `parking_lot::RwLock` ensures that a caught panic inside `catch_unwind`
//! never poisons the global handle table.

use std::sync::OnceLock;

use cosmkiwi_spatial_core::network::NetworkGraph;
use cosmkiwi_spatial_core::spatial_index::SpatialIndex;
use parking_lot::RwLock;
use polars::prelude::{DataFrame, IntoLazy, LazyFrame};
use slotmap::{DefaultKey, Key, KeyData, SlotMap};

/// Native objects managed across the `bun:ffi` boundary.
pub enum HandleEntry {
    DataFrame(DataFrame),
    LazyFrame(Box<LazyFrame>),
    SpatialIndex(SpatialIndex),
    NetworkGraph(NetworkGraph),
}

static REGISTRY: OnceLock<RwLock<SlotMap<DefaultKey, HandleEntry>>> = OnceLock::new();

fn registry() -> &'static RwLock<SlotMap<DefaultKey, HandleEntry>> {
    REGISTRY.get_or_init(|| RwLock::new(SlotMap::new()))
}

fn to_key(handle: u64) -> DefaultKey {
    DefaultKey::from(KeyData::from_ffi(handle))
}

/// Inserts a handle entry and returns its generational `u64` FFI key.
pub fn insert(entry: HandleEntry) -> u64 {
    let key = registry().write().insert(entry);
    key.data().as_ffi()
}

/// Removes a handle entry by its FFI key. Returns `true` if a live entry was freed.
pub fn remove(handle: u64) -> bool {
    registry().write().remove(to_key(handle)).is_some()
}

/// Returns the number of currently live handles (useful for leak detection tests).
pub fn live_count() -> usize {
    registry().read().len()
}

/// Borrows a `DataFrame` by handle under a shared read lock.
pub fn with_df<R>(
    handle: u64,
    f: impl FnOnce(&DataFrame) -> Result<R, String>,
) -> Result<R, String> {
    let guard = registry().read();
    match guard.get(to_key(handle)) {
        Some(HandleEntry::DataFrame(df)) => f(df),
        Some(_) => Err(format!("handle {handle} is not a DataFrame")),
        None => Err(format!("invalid or disposed handle: {handle}")),
    }
}

/// Mutably borrows a `DataFrame` by handle under an exclusive write lock.
pub fn with_df_mut<R>(
    handle: u64,
    f: impl FnOnce(&mut DataFrame) -> Result<R, String>,
) -> Result<R, String> {
    let mut guard = registry().write();
    match guard.get_mut(to_key(handle)) {
        Some(HandleEntry::DataFrame(df)) => f(df),
        Some(_) => Err(format!("handle {handle} is not a DataFrame")),
        None => Err(format!("invalid or disposed handle: {handle}")),
    }
}

/// Borrows a `SpatialIndex` by handle under a shared read lock.
pub fn with_spatial_index<R>(
    handle: u64,
    f: impl FnOnce(&SpatialIndex) -> Result<R, String>,
) -> Result<R, String> {
    let guard = registry().read();
    match guard.get(to_key(handle)) {
        Some(HandleEntry::SpatialIndex(idx)) => f(idx),
        Some(_) => Err(format!("handle {handle} is not a SpatialIndex")),
        None => Err(format!("invalid or disposed handle: {handle}")),
    }
}

/// Borrows a `NetworkGraph` by handle under a shared read lock.
pub fn with_network<R>(
    handle: u64,
    f: impl FnOnce(&NetworkGraph) -> Result<R, String>,
) -> Result<R, String> {
    let guard = registry().read();
    match guard.get(to_key(handle)) {
        Some(HandleEntry::NetworkGraph(net)) => f(net),
        Some(_) => Err(format!("handle {handle} is not a NetworkGraph")),
        None => Err(format!("invalid or disposed handle: {handle}")),
    }
}

/// Clones a `DataFrame` handle (cheap Arc-backed column clone) outside the lock.
pub fn clone_df(handle: u64) -> Result<DataFrame, String> {
    with_df(handle, |df| Ok(df.clone()))
}

/// Clones either a `LazyFrame` or a `DataFrame` (converted via `.lazy()`) outside the lock.
pub fn clone_as_lazy(handle: u64) -> Result<LazyFrame, String> {
    let guard = registry().read();
    match guard.get(to_key(handle)) {
        Some(HandleEntry::LazyFrame(lf)) => Ok((**lf).clone()),
        Some(HandleEntry::DataFrame(df)) => Ok(df.clone().lazy()),
        Some(_) => Err(format!("handle {handle} is not a DataFrame or LazyFrame")),
        None => Err(format!("invalid or disposed handle: {handle}")),
    }
}
