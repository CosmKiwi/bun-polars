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

- [x] **10. Double-copy on every `toTypedArray()`, `toBinaryBuffers()`, and `triangulatePolygons()` call**
  - **Location:** `packages/bun-polars/src/ffi.ts` (`toOwnedArrayBuffer`), `column.ts`, `data-frame.ts`
  - **Resolution:** Added zero-copy `toOwnedArrayBuffer()` returning `bytes.buffer` directly when `byteOffset === 0 && byteLength === bytes.buffer.byteLength`, removing the extra `bytes.buffer.slice()` copy across `wrapTypedBytes()`, `toBinaryBuffers()`, and `triangulatePolygons()`.

- [x] **11. Extra copies & allocations on the Rust/TS FFI boundary**
  - **Location:** `crates/bun-polars-ffi/src/export.rs`, `crates/bun-polars-ffi/src/lib.rs`, `packages/bun-polars/src/data-frame.ts`
  - **Resolution:**
    - `export_typed_array()` / `export_numeric_ca!` now bulk-copies Arrow chunk value buffers directly (including nullable columns via Arrow validity bitmap unpacking) without rechunking.
    - `export_binary_buffers()` runs in a single pass without `.rechunk()` and bulk-copies packed offsets.
    - `bp_df_triangulate_polygons` bulk-copies `vertices`, `indices`, and `feature_offsets` slices instead of `.flat_map(to_ne_bytes)`.
    - `DataFrame.fromColumns()` for `string[]` uses `TextEncoder.encodeInto()` into a single growing buffer with zero per-row `Uint8Array` allocations.

- [x] **12. `NetworkGraph` per-query adjacency rebuild + WASM dense JSON serialization**
  - **Location:** `crates/cosmkiwi-spatial-core/src/network.rs`, `crates/edge-spatial-wasm/src/lib.rs`
  - **Resolution:** Added lazy `OnceLock<CachedCsrAdjacency>` (forward + reverse CSR) on `NetworkGraph`, removed unused `best_hops` in `trace()`, added `trace_reachable_edge_ids()`, and exposed zero-JSON `traceReachableEdgeIds()` + `connectedComponentIds()` (`Uint32Array`) on `@cosmkiwi/edge-spatial-wasm`.

- [x] **13. `SpatialIndex` does not actually use `geo::PreparedGeometry` (or per-polygon leaves)**
  - **Location:** `crates/cosmkiwi-spatial-core/src/spatial_index.rs`
  - **Resolution:** Indexed individual component polygons of `MultiPolygon`s as per-part R-Tree leaves (`IndexLeaf { idx, part_idx, envelope }`), testing `entry.poly.0[leaf.part_idx].contains(&point)` directly and deduplicating `candidates_in_envelope()`; updated doc comments accurately.

- [x] **14. Uncached immutable `DataFrame` metadata**
  - **Location:** `packages/bun-polars/src/data-frame.ts` (`.height`, `.schemaFields`, `.columns`, `.schema`, `.getColumn`)
  - **Resolution:** Lazily caches `#cachedHeight` and `#cachedSchemaFields` on `DataFrame` (while still checking `this.handle` so disposed handles throw immediately).

- [x] **15. Minor: `Vec<usize>` index allocation for `par::map_slice`**
  - **Location:** `crates/cosmkiwi-spatial-core/src/par.rs`, `spatial_index.rs`, `clipping.rs`
  - **Resolution:** Added `par::map_indices(len, f)` (`(0..len).into_par_iter()` / `(0..len)`) and replaced temporary `Vec<usize>` allocations in `spatial_index.rs` and `clipping.rs`.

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
