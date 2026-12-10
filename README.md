# `@cosmkiwi/bun-polars`

[![CI](https://github.com/CosmKiwi/bun-polars/actions/workflows/ci.yml/badge.svg)](https://github.com/CosmKiwi/bun-polars/actions/workflows/ci.yml)
[![Polars Update Tracker](https://github.com/CosmKiwi/bun-polars/actions/workflows/polars-update.yml/badge.svg)](https://github.com/CosmKiwi/bun-polars/actions/workflows/polars-update.yml)
[![Rust](https://img.shields.io/badge/Rust-stable%20%28edition%202021%29-orange?logo=rust)](./rust-toolchain.toml)
[![Rust Polars](https://img.shields.io/badge/Rust%20Polars-0.55-24292e?logo=polars)](https://crates.io/crates/polars)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)

Native Rust **Polars SQL / `LazyFrame`**, **geospatial (`cosmkiwi-spatial-core`)**, and **network connectivity** engine for Bun (`bun:ffi`) and Edge/Browser runtimes (`wasm32`).

See [architecture.md](./architecture.md) for the full design specification.

## Workspace Layout

- `crates/cosmkiwi-spatial-core`: Pure-Rust WKB/EWKB, `rstar` spatial indexing, non-destructive line-to-polygon allocation/clipping, `earcutr` triangulation, and `petgraph` / CSR network connectivity (`parallel` feature for `rayon`, compiles cleanly to `wasm32-unknown-unknown`).
- `crates/bun-polars-ffi`: Thin `cdylib` glue crate (sole `polars` dependency, isolated behind `src/polars_compat.rs`) with `parking_lot::RwLock<SlotMap>` generational handles and `catch_unwind` panic boundaries.
- `crates/edge-spatial-wasm`: Single-threaded `wasm-bindgen` bindings for Cloudflare Workers (R2 range reads) and browser runtimes (`@cosmkiwi/edge-spatial-wasm`).
- `packages/bun-polars`: TypeScript API (`@cosmkiwi/bun-polars`) with deterministic `[Symbol.dispose]()` (`using`) cleanup.

## Quickstart (Bun)

```ts
import { DataFrame, SpatialIndex, NetworkGraph } from "@cosmkiwi/bun-polars";

// Lazy Parquet scan -> Polars SQL -> streaming collect with deterministic disposal
{
  using raw = DataFrame.scanParquet("assets.parquet");
  using filtered = raw.sql(`SELECT id, length_m FROM self WHERE status = 'ACTIVE'`);
  using df = filtered.collect({ streaming: true });

  // Zero-copy typed array extraction
  const { data, validity } = df.getColumn("length_m").toTypedArray();
  console.log(df.height, data.length, validity?.length);
}
```

## Development & Verification

```bash
# Build native FFI library
cargo build -p bun-polars-ffi

# Run Rust tests (parallel + sequential + wasm32 check)
cargo test --workspace
cargo test -p cosmkiwi-spatial-core --no-default-features
cargo check -p edge-spatial-wasm --target wasm32-unknown-unknown

# Run Bun contract, memory-safety, and spatial tests
bun test packages/bun-polars/test
bun test scripts/
```

## Tracking Upstream Rust Polars Releases

All direct Polars calls are isolated in `crates/bun-polars-ffi/src/polars_compat.rs`.

- `.github/workflows/polars-update.yml` runs weekly (and on demand via `workflow_dispatch` with optional `polars_version` for crates.io or `polars_rev` for `pola-rs/polars` git tags such as `py-2.2.0`).
- When a new Polars release passes `cargo check`, `cargo clippy`, `cargo test`, and `bun test packages/bun-polars/test/contract`, CI opens a ready-to-merge PR.
- When upstream introduces breaking API changes, CI opens a **Draft PR** with `Cargo.toml` / `Cargo.lock` already bumped and the compiler/test diagnostics attached so `polars_compat.rs` can be patched directly on the branch.

## License

MIT
