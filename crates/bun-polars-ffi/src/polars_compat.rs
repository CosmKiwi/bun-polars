//! Isolated Polars version adapter.
//!
//! All direct `polars` I/O, `SQLContext`, streaming engine, and Arrow buffer
//! interactions live in this module so upstream Polars breaking changes are
//! localized to a single file.

use polars::prelude::*;

/// Returns the resolved `polars` crate version captured at build time.
pub const fn polars_version() -> &'static str {
    env!("BP_POLARS_VERSION")
}

/// Minimal smoke check verifying that Polars links and constructs a DataFrame cleanly.
pub fn smoke_dataframe_height() -> Result<usize, String> {
    let df = DataFrame::empty();
    Ok(df.height())
}
