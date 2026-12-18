//! Generational `Arc`-backed handle registry (`parking_lot::RwLock<SlotMap>`).
//!
//! # Concurrency & Lifecycle Contract
//!
//! 1. **Acquire:** Operations take the global `SlotMap` read lock only long enough to
//!    validate the generational `u64` key and clone the entry's `Arc<NativeResource>`,
//!    then **immediately release the global lock** before running any computation.
//! 2. **Execute:** Immutable resources (`LazyFrame`, `SpatialIndex`, `NetworkGraph`)
//!    execute directly through the cloned `Arc` with zero locking. `DataFrame` uses a
//!    per-resource `parking_lot::RwLock<DataFrame>` so concurrent reads proceed in
//!    parallel and mutations lock only that single `DataFrame`.
//! 3. **Dispose:** `remove(handle)` acquires the global `SlotMap` write lock briefly
//!    and removes the generational key immediately. Subsequent acquisitions through
//!    that handle fail with `invalid or disposed handle` (even if the slot index is
//!    later reused with a newer generation).
//! 4. **Complete:** Any in-flight operation that already cloned an `Arc` finishes
//!    safely; the underlying native resource is dropped automatically when the last
//!    `Arc` reference is released.
//!
//! Using `parking_lot::RwLock` ensures that a caught panic inside `catch_unwind`
//! never poisons either the global registry or any per-resource lock.

use std::sync::{Arc, OnceLock};

use cosmkiwi_spatial_core::line_index::LineIndex;
use cosmkiwi_spatial_core::network::NetworkGraph;
use cosmkiwi_spatial_core::point_index::PointIndex;
use cosmkiwi_spatial_core::spatial_index::SpatialIndex;
use parking_lot::{Mutex, RwLock};
use polars::prelude::{DataFrame, IntoLazy, LazyFrame};
use slotmap::{DefaultKey, Key, KeyData, SlotMap};

use crate::polars_compat::BatchStream;

/// Native objects accepted by [`insert`] when registering a new FFI handle.
pub enum HandleEntry {
    DataFrame(DataFrame),
    LazyFrame(Box<LazyFrame>),
    SpatialIndex(SpatialIndex),
    PointIndex(PointIndex),
    LineIndex(LineIndex),
    NetworkGraph(NetworkGraph),
    BatchStream(BatchStream),
}

/// Internal `Arc`-owned native resource stored in the global `SlotMap`.
enum NativeResource {
    DataFrame(RwLock<DataFrame>),
    LazyFrame(Box<LazyFrame>),
    SpatialIndex(SpatialIndex),
    PointIndex(PointIndex),
    LineIndex(LineIndex),
    NetworkGraph(NetworkGraph),
    BatchStream(Mutex<BatchStream>),
}

impl From<HandleEntry> for NativeResource {
    fn from(entry: HandleEntry) -> Self {
        match entry {
            HandleEntry::DataFrame(df) => Self::DataFrame(RwLock::new(df)),
            HandleEntry::LazyFrame(lf) => Self::LazyFrame(lf),
            HandleEntry::SpatialIndex(idx) => Self::SpatialIndex(idx),
            HandleEntry::PointIndex(idx) => Self::PointIndex(idx),
            HandleEntry::LineIndex(idx) => Self::LineIndex(idx),
            HandleEntry::NetworkGraph(net) => Self::NetworkGraph(net),
            HandleEntry::BatchStream(stream) => Self::BatchStream(Mutex::new(stream)),
        }
    }
}

static REGISTRY: OnceLock<RwLock<SlotMap<DefaultKey, Arc<NativeResource>>>> = OnceLock::new();

fn registry() -> &'static RwLock<SlotMap<DefaultKey, Arc<NativeResource>>> {
    REGISTRY.get_or_init(|| RwLock::new(SlotMap::new()))
}

fn to_key(handle: u64) -> DefaultKey {
    DefaultKey::from(KeyData::from_ffi(handle))
}

/// Acquires an `Arc<NativeResource>` and immediately drops the global `SlotMap` lock.
fn get_resource(handle: u64) -> Result<Arc<NativeResource>, String> {
    let guard = registry().read();
    guard
        .get(to_key(handle))
        .map(Arc::clone)
        .ok_or_else(|| format!("invalid or disposed handle: {handle}"))
}

/// Inserts a handle entry and returns its generational `u64` FFI key.
pub fn insert(entry: HandleEntry) -> u64 {
    let resource = Arc::new(NativeResource::from(entry));
    let key = registry().write().insert(resource);
    key.data().as_ffi()
}

/// Removes a handle entry by its FFI key. Returns `true` if a live entry was removed.
///
/// Any in-flight operation holding a cloned `Arc` completes safely; subsequent
/// acquisitions via `handle` fail immediately.
pub fn remove(handle: u64) -> bool {
    registry().write().remove(to_key(handle)).is_some()
}

/// Returns the number of currently registered live handles (useful for leak detection tests).
pub fn live_count() -> usize {
    registry().read().len()
}

/// Borrows a `DataFrame` by handle under its per-resource shared read lock.
/// The global registry lock is released before `f` runs.
pub fn with_df<R>(
    handle: u64,
    f: impl FnOnce(&DataFrame) -> Result<R, String>,
) -> Result<R, String> {
    let resource = get_resource(handle)?;
    match resource.as_ref() {
        NativeResource::DataFrame(lock) => {
            let guard = lock.read();
            f(&guard)
        }
        _ => Err(format!("handle {handle} is not a DataFrame")),
    }
}

/// Mutably borrows a `DataFrame` by handle under its per-resource exclusive write lock.
/// The global registry lock is released before `f` runs.
pub fn with_df_mut<R>(
    handle: u64,
    f: impl FnOnce(&mut DataFrame) -> Result<R, String>,
) -> Result<R, String> {
    let resource = get_resource(handle)?;
    match resource.as_ref() {
        NativeResource::DataFrame(lock) => {
            let mut guard = lock.write();
            f(&mut guard)
        }
        _ => Err(format!("handle {handle} is not a DataFrame")),
    }
}

/// Borrows a `SpatialIndex` by handle outside the global registry lock.
pub fn with_spatial_index<R>(
    handle: u64,
    f: impl FnOnce(&SpatialIndex) -> Result<R, String>,
) -> Result<R, String> {
    let resource = get_resource(handle)?;
    match resource.as_ref() {
        NativeResource::SpatialIndex(idx) => f(idx),
        _ => Err(format!("handle {handle} is not a SpatialIndex")),
    }
}

/// Borrows a `PointIndex` by handle outside the global registry lock.
pub fn with_point_index<R>(
    handle: u64,
    f: impl FnOnce(&PointIndex) -> Result<R, String>,
) -> Result<R, String> {
    let resource = get_resource(handle)?;
    match resource.as_ref() {
        NativeResource::PointIndex(idx) => f(idx),
        _ => Err(format!("handle {handle} is not a PointIndex")),
    }
}

/// Borrows a `LineIndex` by handle outside the global registry lock.
pub fn with_line_index<R>(
    handle: u64,
    f: impl FnOnce(&LineIndex) -> Result<R, String>,
) -> Result<R, String> {
    let resource = get_resource(handle)?;
    match resource.as_ref() {
        NativeResource::LineIndex(idx) => f(idx),
        _ => Err(format!("handle {handle} is not a LineIndex")),
    }
}

/// Borrows a `NetworkGraph` by handle outside the global registry lock.
pub fn with_network<R>(
    handle: u64,
    f: impl FnOnce(&NetworkGraph) -> Result<R, String>,
) -> Result<R, String> {
    let resource = get_resource(handle)?;
    match resource.as_ref() {
        NativeResource::NetworkGraph(net) => f(net),
        _ => Err(format!("handle {handle} is not a NetworkGraph")),
    }
}

/// Clones a `DataFrame` handle (cheap `Arc`-backed column clone) outside the global lock.
pub fn clone_df(handle: u64) -> Result<DataFrame, String> {
    with_df(handle, |df| Ok(df.clone()))
}

/// Pulls the next `DataFrame` batch from a `BatchStream` handle without holding the global registry lock.
pub fn next_batch(handle: u64) -> Result<Option<DataFrame>, String> {
    let resource = get_resource(handle)?;
    match resource.as_ref() {
        NativeResource::BatchStream(stream_lock) => stream_lock.lock().next_batch(),
        _ => Err(format!("handle {handle} is not a BatchStream")),
    }
}

/// Clones either a `LazyFrame` or a `DataFrame` (converted via `.lazy()`) outside the global lock.
pub fn clone_as_lazy(handle: u64) -> Result<LazyFrame, String> {
    let resource = get_resource(handle)?;
    match resource.as_ref() {
        NativeResource::LazyFrame(lf) => Ok((**lf).clone()),
        NativeResource::DataFrame(lock) => Ok(lock.read().clone().lazy()),
        _ => Err(format!("handle {handle} is not a DataFrame or LazyFrame")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::thread;

    use polars::prelude::{Column, NamedFrom, Series};

    fn sample_df(values: &[i32]) -> DataFrame {
        let col = Column::from(Series::new("v".into(), values));
        DataFrame::new_infer_height(vec![col]).expect("sample df")
    }

    #[test]
    fn active_read_does_not_block_global_registry_insert_or_remove() {
        let h1 = insert(HandleEntry::DataFrame(sample_df(&[1, 2, 3])));
        let entered_read = Arc::new(Barrier::new(2));
        let allow_exit = Arc::new(Barrier::new(2));

        let b1 = Arc::clone(&entered_read);
        let b2 = Arc::clone(&allow_exit);

        thread::scope(|s| {
            let reader = s.spawn(move || {
                with_df(h1, |df| {
                    b1.wait();
                    b2.wait();
                    Ok(df.height())
                })
            });

            // Wait until Thread 1 is actively inside with_df(h1).
            entered_read.wait();

            // If with_df still held the global SlotMap read lock, insert/remove would deadlock here.
            let h2 = insert(HandleEntry::DataFrame(sample_df(&[4, 5])));
            assert!(remove(h2));
            assert!(!remove(h2));

            allow_exit.wait();
            assert_eq!(reader.join().unwrap().unwrap(), 3);
        });

        assert!(remove(h1));
    }

    #[test]
    fn dispose_during_active_read_allows_inflight_to_finish_and_blocks_new_acquisitions() {
        let h = insert(HandleEntry::DataFrame(sample_df(&[10, 20, 30, 40])));
        let entered = Arc::new(Barrier::new(2));
        let disposed = Arc::new(Barrier::new(2));

        let b1 = Arc::clone(&entered);
        let b2 = Arc::clone(&disposed);

        thread::scope(|s| {
            let reader = s.spawn(move || {
                with_df(h, |df| {
                    b1.wait();
                    b2.wait();
                    Ok(df.height())
                })
            });

            entered.wait();

            // Dispose immediately while reader is in-flight.
            assert!(remove(h));
            // Subsequent acquisition via the disposed handle must fail immediately.
            let err = with_df(h, |df| Ok(df.height())).unwrap_err();
            assert!(err.contains("invalid or disposed handle"));

            disposed.wait();
            // In-flight reader finishes cleanly on its Arc clone.
            assert_eq!(reader.join().unwrap().unwrap(), 4);
        });
    }

    #[test]
    fn dispose_during_active_mutation_allows_inflight_to_finish_safely() {
        let h = insert(HandleEntry::DataFrame(DataFrame::empty()));
        let entered = Arc::new(Barrier::new(2));
        let disposed = Arc::new(Barrier::new(2));

        let b1 = Arc::clone(&entered);
        let b2 = Arc::clone(&disposed);

        thread::scope(|s| {
            let writer = s.spawn(move || {
                with_df_mut(h, |df| {
                    b1.wait();
                    b2.wait();
                    let s = Series::new("x".into(), &[1i32, 2, 3]);
                    crate::polars_compat::append_column(df, s)?;
                    Ok(df.height())
                })
            });

            entered.wait();
            assert!(remove(h));
            assert!(with_df(h, |df| Ok(df.height())).is_err());
            disposed.wait();

            assert_eq!(writer.join().unwrap().unwrap(), 3);
        });
    }

    #[test]
    fn stale_generational_handle_is_rejected_even_after_slot_reuse() {
        let h_old = insert(HandleEntry::DataFrame(sample_df(&[1])));
        assert!(remove(h_old));

        // Allocate fresh entries that reuse the freed SlotMap slot with a new generation.
        let h_new = insert(HandleEntry::DataFrame(sample_df(&[9, 9])));
        assert_ne!(h_old, h_new);

        assert!(with_df(h_old, |df| Ok(df.height())).is_err());
        assert!(!remove(h_old));
        assert_eq!(with_df(h_new, |df| Ok(df.height())).unwrap(), 2);

        assert!(remove(h_new));
    }

    #[test]
    fn concurrent_reads_on_same_handle_and_independent_mutations_succeed() {
        let shared = insert(HandleEntry::DataFrame(sample_df(&[1, 2, 3, 4, 5])));

        thread::scope(|s| {
            let mut handles = Vec::new();
            for t in 0..8 {
                handles.push(s.spawn(move || {
                    for _ in 0..50 {
                        let h = with_df(shared, |df| Ok(df.height())).unwrap();
                        assert_eq!(h, 5);

                        let local = insert(HandleEntry::DataFrame(sample_df(&[t])));
                        let lh = with_df(local, |df| Ok(df.height())).unwrap();
                        assert_eq!(lh, 1);
                        assert!(remove(local));
                    }
                }));
            }
            for jh in handles {
                jh.join().unwrap();
            }
        });

        assert!(remove(shared));
    }
}
