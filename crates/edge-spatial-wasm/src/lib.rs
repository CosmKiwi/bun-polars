//! `wasm-bindgen` entrypoints for Cloudflare Edge Workers and browser runtimes.

use wasm_bindgen::prelude::*;

/// Returns the `cosmkiwi-spatial-core` version compiled into this WASM module.
#[wasm_bindgen]
pub fn spatial_core_version() -> String {
    cosmkiwi_spatial_core::core_version().to_string()
}

/// Confirms single-threaded WASM compilation (`parallel` feature disabled).
#[wasm_bindgen]
pub fn is_parallel_enabled() -> bool {
    cosmkiwi_spatial_core::is_parallel_enabled()
}
