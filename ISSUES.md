# Known Issues & Engineering Backlog

Verified bugs, performance/memory inefficiencies, and documentation/packaging alignment items tracked for `@cosmkiwi/bun-polars` and `@cosmkiwi/edge-spatial-wasm`.

---

## P0 — Correctness & Silent-Corruption Bugs

- [x] **1. `NetworkGraph` CSR (`.graph.bin`) silently reorders `edge_idx`**
  - **Location:** `crates/cosmkiwi-spatial-core/src/network.rs` (`to_csr_bytes`, `from_csr_bytes`)
  - **Resolution:** Added backward-compatible `CSR_FLAG_EDGE_IDS` (`1 << 1`) persisting original `orig_edge_idx` in `.graph.bin` and restoring `edges` in exact original row order on deserialization (verified by Rust + Bun regression tests).

- [x] **2. `NetworkGraph.fromWkb()` drops null/non-line rows and shifts `edge_idx`**
  - **Location:** `crates/cosmkiwi-spatial-core/src/network.rs` (`from_wkb_snapped`)
  - **Resolution:** Emits isolated disabled (`is_open: false`) placeholder edges for null/non-line geometries so `edges.len() == wkbs.len()` preserves 1:1 row alignment with source DataFrames and `accumulateFlow()` (verified by Rust + Bun regression tests).

- [x] **3. `connectedComponents()` counts closed edges in `from`'s component**
  - **Location:** `crates/cosmkiwi-spatial-core/src/network.rs` (`connected_components`)
  - **Resolution:** Excludes closed edges (`!e.is_open`) from open-component tallies and assigns them dedicated `component_size: 0, is_isolated: true` entries (verified by Rust + Bun regression tests).

- [x] **4. `shortestPath()` with parallel edges picks an arbitrary edge index**
  - **Location:** `crates/cosmkiwi-spatial-core/src/network.rs` (`shortest_path_with_costs`)
  - **Resolution:** Selects `.min_by(|a, b| a.weight().1.total_cmp(&b.weight().1))` across `g.edges_connecting(pair[0], pair[1])` (verified by Rust + Bun regression tests).

- [x] **5. `WriteParquetOptions.compressionLevel` is silently ignored**
  - **Location:** `crates/bun-polars-ffi/src/polars_compat.rs` (`parse_parquet_compression`)
  - **Resolution:** Wired `ZstdLevel::try_new` and `GzipLevel::try_new` from `polars::polars_utils::compression` with validation errors on out-of-range levels (verified by Rust + Bun regression tests).

- [x] **6. SQL `Float` bind parameters drop decimal point for whole numbers**
  - **Location:** `crates/bun-polars-ffi/src/sql_policy.rs` (`param_to_expr`)
  - **Resolution:** Formats whole-number `SqlParamValue::Float` literals with trailing `.0` (`2.0`, `-3.0`) so division stays floating-point (verified by Rust + Bun regression tests).

- [x] **7. `df.toColumnar()` throws on `Date` / `Datetime` / `List` / `Struct` columns**
  - **Location:** `crates/bun-polars-ffi/src/export.rs`, `packages/bun-polars/src/data-frame.ts` (`toColumnar`)
  - **Resolution:** Added native `DataType::Date` (`Int32Array`) and `DataType::Datetime` (`BigInt64Array`) extraction in `export_typed_array()` and case-insensitive dtype dispatch in `df.toColumnar()`, with an actionable error message for nested dtypes (verified by Bun regression test).

- [x] **8. `withUnixDate()` edge cases**
  - **Location:** `crates/bun-polars-ffi/src/scalars.rs`, `packages/bun-polars/src/data-frame.ts`, `types.ts`
  - **Resolution:** Switched to `unsigned_abs()` (safe on `i64::MIN`), added native Polars `DataType::Datetime` support across `ms`/`µs`/`ns`, and added optional `{ unit?: "auto" | "s" | "ms" }` for 1970–1973 ms timestamps (verified by Rust + Bun regression tests).

- [x] **9. Multi-output FFI partial-failure leak**
  - **Location:** `crates/bun-polars-ffi/src/lib.rs` (`bp_df_col_to_typed_array`, `bp_df_col_to_binary_buffers`, `bp_df_triangulate_polygons`)
  - **Resolution:** Validates all output pointers are non-null up front before allocating or writing any owned buffers.

---

## P1 — Performance & Memory Inefficiencies

- [ ] **10. Double-copy on every `toTypedArray()`, `toBinaryBuffers()`, and `triangulatePolygons()` call**
  - **Location:** `packages/bun-polars/src/ffi.ts` (`copyAndFreeBytes`), `column.ts` (`wrapTypedBytes`, `offsetsBuf`), `data-frame.ts` (`triangulatePolygons`)
  - **Impact:** `copyAndFreeBytes()` already allocates a fresh `Uint8Array` (`byteOffset === 0`, exact length). Calling `bytes.buffer.slice(...)` immediately afterward makes a second full JS copy and **doubles peak JS RAM** for every extracted numeric column / triangulation mesh.
  - **Fix:** Construct TypedArrays directly over `bytes.buffer` when `byteOffset === 0 && byteLength === bytes.buffer.byteLength` (and aligned).

- [ ] **11. Extra copies & allocations on the Rust/TS FFI boundary**
  - **Location:** `crates/bun-polars-ffi/src/export.rs`, `crates/bun-polars-ffi/src/lib.rs`, `packages/bun-polars/src/data-frame.ts`
  - **Details:**
    - `export_binary_buffers()` calls `.rechunk()` even though it immediately copies into flat `offsets + data`, and iterates twice.
    - When nulls exist, `export_numeric_ca!` pushes bytes element-by-element instead of bulk-copying the Arrow values buffer + unpacking the validity bitmap.
    - `bp_df_triangulate_polygons` converts `Vec<f64>` / `Vec<u32>` via `.iter().flat_map(to_ne_bytes).collect()` instead of a bulk byte-slice copy.
    - `DataFrame.fromColumns()` on `string[]` allocates `N` separate `Uint8Array`s (including `new Uint8Array(0)` for nulls) before copying into `packed`.

- [ ] **12. `NetworkGraph` per-query adjacency rebuild + WASM dense JSON serialization**
  - **Location:** `crates/cosmkiwi-spatial-core/src/network.rs` (`trace`, `shortest_path_with_costs`), `crates/edge-spatial-wasm/src/lib.rs` (`traceJson`, `queryPointsJson`, `connectedComponentsJson`)
  - **Impact:** `trace()` allocates a fresh `Vec<Vec<...>>` adjacency list (and an unused `best_hops` vec) on every call; `shortest_path_with_costs()` rebuilds a `petgraph::DiGraph` on every call; WASM endpoints serialize dense 50k–100k element arrays to JSON and `JSON.parse()` them in JS (major driver of `W2: 21.8 ms`).
  - **Fix:** Cache CSR adjacency inside `NetworkGraph`, drop unused `best_hops`, and expose flat TypedArray / sparse reachable edge ID returns in `@cosmkiwi/edge-spatial-wasm`.

- [ ] **13. `SpatialIndex` does not actually use `geo::PreparedGeometry` (or per-polygon leaves)**
  - **Location:** `crates/cosmkiwi-spatial-core/src/spatial_index.rs`
  - **Impact:** Doc comments reference `geo::PreparedGeometry`, but `IndexedPolygon` stores raw `MultiPolygon<f64>` and calls `entry.poly.contains(&point)`. Complex coastal/administrative `MultiPolygon`s would benefit significantly from indexing individual component polygons or using prepared geometries / per-ring AABBs.

- [ ] **14. Uncached immutable `DataFrame` metadata**
  - **Location:** `packages/bun-polars/src/data-frame.ts` (`.height`, `.columns`, `.schema`, `.getColumn(name)`)
  - **Impact:** `DataFrame` is immutable from JS after construction, yet each access makes a fresh FFI + `JSON.parse` round-trip.
  - **Fix:** Cache `schemaFields` and `height` lazily on the `DataFrame` instance.

- [ ] **15. Minor: `Vec<usize>` index allocation for `par::map_slice`**
  - **Location:** `crates/cosmkiwi-spatial-core/src/spatial_index.rs`, `clipping.rs`
  - **Impact:** Allocates a `Vec<usize>` (`0..len`) solely to pass a slice to `par::map_slice`.

---

## P2 — Documentation & Packaging Alignment

- [ ] **16. `packages/bun-polars/package.json` points at `./src/index.ts` locally**
  - **Location:** `packages/bun-polars/package.json` vs `scripts/pack-platform-pkg.ts` (`sync-main`)
  - **Impact:** `main`, `types`, `exports`, and `files` point at `./src/index.ts` in Git and are only rewritten to `./dist/index.js` + `./dist/index.d.ts` during CI publish, which can trip up local `file:` / workspace `tsc` consumers.

- [ ] **17. `AGENTS.md` Polars isolation wording**
  - **Location:** `AGENTS.md` (Core Architectural Invariant #1)
  - **Impact:** States all direct `polars` imports belong strictly in `polars_compat.rs`, whereas `export.rs`, `scalars.rs`, `spatial_bridge.rs`, `registry.rs`, and `lib.rs` inside `bun-polars-ffi` import `polars::prelude::*` directly (matching the crate-level isolation boundary in `ARCHITECTURE.md`).

- [ ] **18. Stale JSDoc security notes**
  - **Location:** `packages/bun-polars/src/data-frame.ts`, `packages/bun-polars/src/lazy-frame.ts`
  - **Impact:** JSDoc comments on `sql()` still warn against untrusted SQL without mentioning `{ policy: "restricted", params }`.
