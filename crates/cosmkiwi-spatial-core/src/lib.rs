//! Pure-Rust geospatial and network connectivity primitives.
//!
//! This crate has zero dependencies on Polars, Bun FFI, or `wasm-bindgen`,
//! allowing it to compile cleanly to both native targets (with `parallel`
//! enabled) and `wasm32-unknown-unknown` (single-threaded).

pub mod clipping;
pub mod geom_prep;
pub mod grid;
pub mod length;
pub mod line_index;
pub mod network;
pub mod par;
pub mod point_index;
pub mod proximity;
pub mod spatial_index;
pub mod triangulate;
pub mod wkb_io;

/// Returns the crate version string.
pub const fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Returns `true` when compiled with the `parallel` (`rayon`) feature enabled on non-WASM targets.
pub const fn is_parallel_enabled() -> bool {
    cfg!(all(feature = "parallel", not(target_arch = "wasm32")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn par_map_matches_sequential_order() {
        let input: Vec<u32> = (0..100).collect();
        let output = par::map_slice(&input, |&x| x * 2 + 1);
        let expected: Vec<u32> = input.iter().map(|&x| x * 2 + 1).collect();
        assert_eq!(output, expected);
    }

    #[test]
    fn core_version_is_non_empty() {
        assert!(!core_version().is_empty());
    }
}
