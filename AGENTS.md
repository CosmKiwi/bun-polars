# AGENTS.md — `@cosmkiwi/bun-polars`

Guidance for AI coding agents and contributors working in this repository.

## Project Overview

`@cosmkiwi/bun-polars` is a native Rust columnar analytics (Polars 2.x SQL / `LazyFrame`), geospatial (`rstar`, `geo` / `earcut`), and network connectivity (native CSR + `.graph.bin`) engine for **Bun (`bun:ffi`)** and **Edge/Browser runtimes (`@cosmkiwi/edge-spatial-wasm`, `wasm32`)**.

### Repository Map

| Path | Responsibility |
| :--- | :--- |
| `crates/cosmkiwi-spatial-core/` | Pure-Rust WKB/EWKB, `rstar` R-Tree, line-to-polygon allocation/clipping, `geo` (`earcut`) triangulation, native CSR graph engine + `.graph.bin`. **Zero Polars, Bun, or JS dependencies** (`parallel` feature toggles `rayon`; must compile cleanly on `wasm32-unknown-unknown`). |
| `crates/bun-polars-ffi/` | Thin `cdylib` FFI bridge for Bun. **Sole `polars` dependency** in the workspace, isolated behind `src/polars_compat.rs`. Uses `Arc<NativeResource>` generational handles (`src/registry.rs`), `sqlparser` fail-closed AST policy (`src/sql_policy.rs`), and `catch_unwind` panic boundaries. |
| `crates/edge-spatial-wasm/` | Single-threaded `wasm-bindgen` wrapper around `cosmkiwi-spatial-core` (`@cosmkiwi/edge-spatial-wasm`, no `SharedArrayBuffer`). |
| `packages/bun-polars/` | TypeScript API (`@cosmkiwi/bun-polars`) implementing `Disposable` (`using`), `LazyFrame`, `DataFrame`, `Column`, `StringView`, `BinaryView`, `SpatialIndex`, and `NetworkGraph`. |
| `docs/` | Focused task-oriented Markdown guides: `tabular-and-sql.md`, `spatial.md`, `network-graphs.md`, `edge-wasm.md`. |
| `benchmarks/` | Reproducible timing & isolated peak RSS suites + `generate-report.ts` (generates `BENCHMARKS.md` and syncs the `README.md` table). |
| `ARCHITECTURE.md` | Full design spec, FFI copy-and-free contract, concurrency invariants, and SQL policy details. |
| `ROADMAP.md` | Planned milestones and scope boundaries. |

## Core Architectural Invariants (Do Not Break)

1. **Polars isolation:** Keep `polars` strictly confined to the `crates/bun-polars-ffi` crate (never add `polars` to `cosmkiwi-spatial-core` or `edge-spatial-wasm`), with Polars I/O, SQL, and streaming version adapters centralized in `crates/bun-polars-ffi/src/polars_compat.rs`.
2. **Spatial-core portability:** `cosmkiwi-spatial-core` must always pass both `cargo test -p cosmkiwi-spatial-core --no-default-features` and `cargo check -p edge-spatial-wasm --target wasm32-unknown-unknown`.
3. **FFI memory contract (Copy-and-Free):** Rust allocates owned buffers (`Vec::into_boxed_slice()`), Bun copies into JS-owned `TypedArray`s and immediately frees via `bp_free_bytes`. Never return borrowed Rust pointers into JS heap objects.
4. **Lock-free registry execution:** Acquire the global `SlotMap` lock in `registry.rs` only for `get` + `Arc::clone` and drop it before executing queries, spatial indexing, or graph traversal.
5. **Fail-closed SQL AST policy:** `policy: "restricted"` must always pass through `sqlparser::visitor::VisitorMut` in `sql_policy.rs` and fail closed on file-reading table functions, `COPY`, DDL/DML, stacked queries, and unrecognized constructs. Never bypass `sqlparser` in restricted mode.
6. **NodeNext ESM compatibility:** Keep `.js` extensions on all relative imports inside `packages/bun-polars/src/*.ts` so `bun run build:ts` emits clean `dist/*.js` + `dist/*.d.ts` for `moduleResolution: "NodeNext"` consumers.
7. **Linux `cdylib` portability:** Keep `mimalloc` `features = ["local_dynamic_tls"]` in `Cargo.toml` (prevents `dlopen` static TLS failures on `linux-arm64`).
8. **Benchmark report sync:** Never hand-edit `BENCHMARKS.md` or the `<!-- BENCHMARKS:START -->` block in `README.md`; regenerate with `bun run benchmarks:report` and verify with `bun run benchmarks:verify-report`.

## Build, Test & Verification Commands

```bash
# Rust formatting, lint, and tests (native + sequential + wasm32)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p cosmkiwi-spatial-core --no-default-features
cargo check -p edge-spatial-wasm --target wasm32-unknown-unknown

# Native FFI build + TypeScript build, typecheck, and Bun test suite
cargo build --release -p bun-polars-ffi
bun run build:ts
bun run typecheck
bun test packages/bun-polars/test

# Docs & benchmark report verification
bun run docs:ts
bun run docs:llms
bun run benchmarks:verify-report

# Post-release verification (defaults to `latest`, or pass `<version>`)
bun run verify:release <version>

# Stage published native + WASM artifacts into target/release & benchmarks/ before benchmarking
bun run verify:release <version> --stage-bench
bun run test:ts && bun run benchmarks && bun run benchmarks:verify-report
```

## Release Process

1. **Bump & sync on `dev`:** Run `bun run bump <X.Y.Z>` (updates `Cargo.toml` + `packages/bun-polars/package.json`), refresh `Cargo.lock` via `cargo check --workspace`, update `ROADMAP.md`, and run `RELEASE_VERSION=<X.Y.Z> bun run docs:llms`.
2. **Merge `dev` → `main`:** Open PR and wait for CI checks (`Linux Rust, WASM & Bun FFI` + `Bun FFI tests (windows-latest)`).
3. **Publish GitHub Release `v<X.Y.Z>`:** Targeting `main` triggers `.github/workflows/release.yml` (stamps `<X.Y.Z>`, builds all 5 native binaries + `wasm32`, and publishes all 7 packages to npm via Keyless OIDC) and `.github/workflows/docs.yml` (deploys TypeDoc, Rustdoc, `llms.txt`, and `llms-full.txt` to GitHub Pages).
4. **Post-release validation & benchmarks:**
   - Run `bun run verify:release <X.Y.Z>` to validate all 7 published npm packages and native/WASM smoke checks.
   - When Rust or performance changed, run `bun run verify:release <X.Y.Z> --stage-bench && bun run test:ts && bun run benchmarks && bun run benchmarks:verify-report`, then merge the updated `benchmarks/results/latest.json`, `BENCHMARKS.md`, and `README.md` into `main` (which re-runs `docs.yml` so fresh numbers flow into `llms-full.txt`).

## Documentation Entry Points

- **Usage guides:** `docs/tabular-and-sql.md`, `docs/spatial.md`, `docs/network-graphs.md`, `docs/edge-wasm.md`
- **Hosted docs & LLM index:** `https://cosmkiwi.github.io/bun-polars/` (`llms.txt` and `llms-full.txt` at site root)
- **Public TS declarations:** `packages/bun-polars/dist/*.d.ts` (generated via `bun run build:ts`)
