//! Parallel vs. sequential iterator abstraction gated by `#[cfg(feature = "parallel")]`.

/// Maps each element of `items` using `rayon` when the `parallel` feature is enabled,
/// or a standard sequential iterator otherwise (e.g., `wasm32-unknown-unknown`).
#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
pub fn map_slice<T, U, F>(items: &[T], f: F) -> Vec<U>
where
    T: Sync,
    U: Send,
    F: Fn(&T) -> U + Sync + Send,
{
    use rayon::prelude::*;
    items.par_iter().map(f).collect()
}

/// Sequential fallback used when the `parallel` feature is disabled.
#[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
pub fn map_slice<T, U, F>(items: &[T], f: F) -> Vec<U>
where
    F: Fn(&T) -> U,
{
    items.iter().map(f).collect()
}

/// Maps indices `0..len` in parallel without allocating a `Vec<usize>`.
#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
pub fn map_indices<U, F>(len: usize, f: F) -> Vec<U>
where
    U: Send,
    F: Fn(usize) -> U + Sync + Send,
{
    use rayon::prelude::*;
    (0..len).into_par_iter().map(f).collect()
}

/// Sequential fallback for `map_indices` when `parallel` is disabled.
#[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
pub fn map_indices<U, F>(len: usize, f: F) -> Vec<U>
where
    F: Fn(usize) -> U,
{
    (0..len).map(f).collect()
}
