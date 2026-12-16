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

- [x] **16. `packages/bun-polars/package.json` points at `./src/index.ts` locally**
  - **Location:** `packages/bun-polars/package.json`
  - **Resolution:** Updated `main` / `types` / `files` to `./dist/index.js` + `./dist/index.d.ts` and added conditional `"exports": { ".": { "bun": "./src/index.ts", "types": "./dist/index.d.ts", "import": "./dist/index.js" } }` so local Bun dev resolves `./src/index.ts` directly while local `tsc` / `NodeNext` `file:` consumers resolve `./dist/`.

- [x] **17. `AGENTS.md` Polars isolation wording**
  - **Location:** `AGENTS.md` (Core Architectural Invariant #1)
  - **Resolution:** Updated wording to accurately reflect crate-level Polars isolation in `bun-polars-ffi` with version adapters centralized in `polars_compat.rs`.

- [x] **18. Stale JSDoc security notes**
  - **Location:** `packages/bun-polars/src/data-frame.ts`, `packages/bun-polars/src/lazy-frame.ts`
  - **Resolution:** Updated `sql()` JSDoc comments to document `{ policy: "restricted", params }` alongside OS/container isolation.

---

## P0 (New) — Upstream Polars `py-2.2.0` Audit Findings

- [x] **19. `collect({ engine: "in-memory" })` silently runs `Engine::Auto` (Streaming)**
  - **Location:** `crates/bun-polars-ffi/src/polars_compat.rs` (`collect_lazy`)
  - **Resolution:** Switched `collect_lazy` to call `lf.collect_with_engine(Engine::Auto | Engine::Streaming | Engine::InMemory)` + `.unwrap_single()`, verified by Bun regression test.

- [x] **20. Quoted file paths in `FROM` (`SELECT * FROM 'secret.parquet'`) bypass `policy: "restricted"`**
  - **Location:** `crates/bun-polars-ffi/src/sql_policy.rs`, `crates/bun-polars-ffi/src/polars_compat.rs`
  - **Resolution:** Chained Polars 2.2's native `ctx.with_file_reads(false).with_file_writes(false)` on `SQLContext` under `SqlPolicy::Restricted` **and** rejected single-quoted table path references in `sql_policy.rs`, verified by Rust + Bun security regression tests.

---

## P1 / P2 (New) — Polars `py-2.2.0` Feature & API Alignment

- [x] **21. Narrow `may_contain_portable_cast_alias()` to `UINT8` only**
  - **Location:** `crates/bun-polars-ffi/src/sql_policy.rs`
  - **Resolution:** Narrowed trusted-mode fast-path trigger to `UINT8` only (avoiding unnecessary reparses on queries containing `"STRING"` / `"TEXT"`).

- [x] **22. Enable missing Polars SQL Cargo features (`pivot`, `semi_anti_join`, `rank`) & clarify `cloud`/`http`**
  - **Location:** `Cargo.toml`
  - **Resolution:** Enabled `"pivot"`, `"semi_anti_join"`, `"asof_join"` (required by `polars-sql` for `try_get_supertype` when `semi_anti_join` is enabled), and `"rank"`, verified with a SQL `RANK() OVER (...)` + `EXISTS (...)` regression test.

- [ ] **23. Future `0.2.x` Polars 2.2 API wins (`collect_batches`, `execute_with_params`, `fmt`)**
  - **Details:** Expose true out-of-core `LazyFrame.iterBatches()` via `LazyFrame::collect_batches(...)`, evaluate `SQLContext::execute_with_params` (typed `QueryParams` + `?` placeholders), and consider Polars' native `"fmt"` feature for `df.show()`.

---

## P1 (New) — Upstream `geo` / `rstar` / `earcut` Audit Findings

- [x] **24. Disable `geo` default features & upgrade `geo` `0.29 → 0.34` + `rstar` `0.12 → 0.14` (drop `earcutr`)**
  - **Location:** `Cargo.toml`, `crates/cosmkiwi-spatial-core/Cargo.toml`, `length.rs`, `network.rs`, `spatial_index.rs`, `triangulate.rs`
  - **Resolution:** Upgraded to `geo = { version = "0.34", default-features = false, features = ["earcut"] }` (`0.34.0` / `i_overlay 9.3.0` / `earcut 0.4.12`) + `rstar = "0.14"` (`0.14.0`), wired `parallel = ["dep:rayon", "geo/multithreading"]`, dropped standalone `earcutr`, migrated `triangulate.rs` to `poly.earcut_triangulation()`, and verified across native, `--no-default-features`, `wasm32`, and Bun test suites.

- [ ] **25. Future `0.2.x` `geo 0.34` primitives (`IntervalTreeMultiPolygon`, `BallTree`, `distance_within`, `Buffer`, `MakeValid`, `Substring`)**
  - **Details:** Evaluate `IntervalTreeMultiPolygon` ($O(\log V)$ PiP for high-vertex coastal polygons), `BallTree` vs `rstar` for `PointIndex`, `Distance::distance_within` for `SpatialIndex.nearest`, and pure-Rust `Buffer` / `MakeValid` / `Substring` with zero GEOS/C++ deps.

---

## P1 (New) — Upstream `petgraph` Audit Findings

- [x] **26. Run `shortest_path_with_costs()` on `CachedCsrAdjacency` & drop `petgraph` (+ `indexmap` / `fixedbitset`)**
  - **Location:** `Cargo.toml`, `crates/cosmkiwi-spatial-core/Cargo.toml`, `crates/cosmkiwi-spatial-core/src/network.rs`
  - **Resolution:** Replaced per-call `petgraph::DiGraph` + `astar` with flat-array Dijkstra directly over `self.adjacency()` (`OnceLock<CachedCsrAdjacency>`), replaced `petgraph::unionfind::UnionFind` with a compact path-compressed `UnionFind`, removed `petgraph` from `Cargo.toml` / `Cargo.lock`, and added Tarjan's CSR `bridges()` / `articulationPoints()` to `ROADMAP.md` (`0.3.x`).

---

## P1 (New) — Upstream `rstar` `0.14.0` Audit Findings

- [x] **27. Zero-allocation R-Tree internal iteration (`locate_in_envelope_intersecting_int`) & redundant sort cleanup**
  - **Location:** `crates/cosmkiwi-spatial-core/src/spatial_index.rs`, `network.rs`, `clipping.rs`
  - **Resolution:** Switched `SpatialIndex::lookup_point`, `SpatialIndex::candidates_in_envelope`, and `NetworkGraph::from_wkb_snapped` to stack-based `locate_in_envelope_intersecting_int` with `ControlFlow::Break` early exit (eliminating per-point `Vec` heap allocations), and removed the redundant `candidates.sort_unstable()` in `clipping.rs`. *(Note: `rstar/rayon` / `RTree::bulk_load_parallel` is on `rstar` master and not yet released in `0.14.0` on crates.io — enable once published.)*

---

## P1 (New) — Upstream `bun:ffi` Audit Findings

- [x] **28. `bun:ffi` zero-copy `CString` decode, 64-bit `bigint` pointers, reusable scratch out-slots, and unboxed `u64` lengths**
  - **Location:** `packages/bun-polars/src/ffi.ts`, `column.ts`, `data-frame.ts`
  - **Resolution:** Added `copyAndFreeString()` using `new CString(rawPtr, 0, len).toString()` (eliminating intermediate `Uint8Array` copies on string/JSON returns), kept native pointers as full 64-bit `bigint` (safe under ARM64 TBI / 5-level paging), reused module-level `BigUint64Array` scratch slots (with a dedicated pair for `readLastError()`), and dropped `BigInt(...)` boxing on length arguments while staying compatible with Bun `>= 1.2.0`.
