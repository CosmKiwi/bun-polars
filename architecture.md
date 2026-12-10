# Architecture & Design Document: `@cosmkiwi/bun-polars` & `cosmkiwi-spatial-core`

**Status:** Ready for Implementation (v1.1)  
**Scope:** Native Rust DataFrame, SQL, Geospatial, and Network Connectivity Engine for Bun (`bun:ffi`) and Edge/Browser Runtimes (`wasm32`)

---

## 1. Executive Summary & Goals

`@cosmkiwi/bun-polars` replaces `nodejs-polars` and JS-bound GIS loops across Kea, Wellies, and `@cosmkiwi/anz-address-pack` with a unified Rust execution layer. Rather than exposing hundreds of fragile expression bindings across FFI, the system pairs **Polars' SQL and streaming `LazyFrame` engine** with a **pure-Rust spatial and graph crate (`cosmkiwi-spatial-core`)**.

### Primary Design Goals
1. **Zero Row-Object Materialization Across FFI:** Millions of rows (2.8M+ Kea infrastructure records, 15.99M G-NAF addresses) remain in contiguous Apache Arrow buffers from Parquet/CSV/NDJSON ingest through SQL transforms, spatial joins, line-to-polygon clipping, and network flow tracing—exposed to TypeScript binary packers only as contiguous `TypedArray` slices or streamed batches.
2. **Low-Maintenance Upstream Polars Tracking:** Only one thin glue crate (`bun-polars-ffi`, ~500 LOC) imports `polars`. Tabular expressions run via Polars `SQLContext` plus a tiny handful of native scalar helpers, eliminating custom expression AST maintenance.
3. **Dual-Target Execution (Local/CI + Cloudflare Edge Workers):** The spatial and network core compiles cleanly to both native shared libraries (`cdylib` via `bun:ffi` with `rayon` parallelism) and WebAssembly (`wasm32-unknown-unknown` via `wasm-bindgen`, single-threaded) for edge/browser execution against R2 byte-range artifacts.
4. **Domain-Agnostic Core:** Keeps application-specific binary file framing (`.sagg`, `.sbufpack`, `ztab`, `.bin`) in TypeScript while providing generic, zero-copy Arrow `TypedArray` accessors and Rust geometry prep (`earcutr` triangulation, tile clipping) in the engine.
5. **Bounded Memory & Panic-Safe FFI:** Support lazy scans (`scanParquet`, `scanCsv`) and streaming sinks (`sinkParquet`) alongside generational handle disposal (`[Symbol.dispose]()`), `catch_unwind` panic boundaries, and explicit buffer ownership.

---

## 2. System Architecture & Crate Topology

The Rust repository is structured as a three-crate Cargo workspace with strict dependency boundaries:

```text
┌────────────────────────────────────────────────────────────────────────────┐
│                         TypeScript / Bun Consumers                         │
│        (Kea Engine, Kea Studio, @cosmkiwi/anz-address-pack, MCP)           │
└─────────────────────────────────────┬──────────────────────────────────────┘
                                      │ bun:ffi (Generational u64 Handles + TypedArrays)
┌─────────────────────────────────────▼──────────────────────────────────────┐
│  Crate 2: bun-polars-ffi (cdylib, enables `parallel` feature)              │
│  • Generational SlotMap Registry (LazyFrame, DataFrame, SpatialIndex, Net) │
│  • Panic-safe extern "C" ABI (catch_unwind + thread-local LAST_ERROR)      │
│  • Polars I/O (Parquet, CSV, NDJSON, Arrow IPC, Zstd) + SQLContext         │
│  • Native scalar helpers (FNV-1a hash64, epoch date/bit-pack)              │
│  • Zero-copy Arrow slice extraction (&[f64], Binary offsets)               │
└─────────────────────────────────────┬──────────────────────────────────────┘
                                      │ Raw Rust primitives (&[f64], &[u8], &[u32])
┌─────────────────────────────────────▼──────────────────────────────────────┐
│  Crate 1: cosmkiwi-spatial-core (Pure Rust, wasm32-compatible, zero Polars)│
│  • WKB / EWKB parsing (wkb) & Spatial R-Tree indexing (rstar)              │
│  • Point-in-polygon & non-destructive line-to-polygon clipping (geo)       │
│  • Graph topology, tracing & hierarchical flow accumulation (petgraph)     │
│  • Triangulation (earcutr) & tile/grid clipping                            │
│  • Optional `parallel` feature (rayon vs sequential iterator abstraction)  │
└─────────────────────────────────────┬──────────────────────────────────────┘
                                      │ wasm-bindgen (Uint8Array / Float64Array)
┌─────────────────────────────────────▼──────────────────────────────────────┐
│  Crate 3: edge-spatial-wasm (wasm32-unknown-unknown, no `parallel`)        │
│  • Cloudflare Edge Workers (R2 Range reads) & Browser Web Components       │
└────────────────────────────────────────────────────────────────────────────┘
```

### Crate Responsibilities
* **`cosmkiwi-spatial-core`:** Pure Rust (`std` + `alloc`, `wasm32-compatible`), containing all geometry, spatial indexing, clipping, graph traversal, and triangulation logic. Takes only standard Rust slices (`&[f64]`, `&[u8]`, `&[u32]`). Never imports `polars`, `bun`, or `wasm-bindgen`. Gates `rayon` behind `#[cfg(feature = "parallel")]` using an internal iterator helper so native builds saturate all CPU cores while `wasm32` builds compile single-threaded with zero `SharedArrayBuffer` dependencies.
* **`bun-polars-ffi`:** The sole crate importing `polars`. Enables `cosmkiwi-spatial-core/parallel`, manages generational handle lifecycles, executes `LazyFrame` / `SQLContext` plans, extracts Arrow buffers to pass into `cosmkiwi-spatial-core`, and wraps returned buffers back into Polars `Series` / `DataFrame`s.
* **`edge-spatial-wasm`:** Depends on `cosmkiwi-spatial-core` (with `default-features = false`, disabling `parallel`) + `wasm-bindgen`. Exposes functions to V8 isolates (Cloudflare Workers and browsers) for on-demand R2 tile clipping, point-in-polygon lookups, and live network outage tracing.

---

## 3. FFI Contract, Concurrency & Memory Management (`bun:ffi`)

### 3.1 Generational Handle Slab & Deterministic Cleanup
Arrow buffers allocated in Rust are invisible to JavaScriptCore's garbage collector. To prevent memory leaks and use-after-free bugs:
* All native objects live in `RwLock<SlotMap<DefaultKey, HandleEntry>>` registries in Rust. Handles cross FFI via `KeyData::as_ffi()` / `KeyData::from_ffi(u64)`, providing built-in generational protection against double-dispose or stale handle access.
* Every TypeScript wrapper (`LazyFrame`, `DataFrame`, `SpatialIndex`, `NetworkGraph`) implements `Disposable` (`[Symbol.dispose]()`) for deterministic cleanup with TypeScript's `using` keyword, backed by a `FinalizationRegistry` fallback.

```typescript
using raw = DataFrame.scanParquet("assets.parquet");
using filtered = raw.sql(`SELECT * FROM self WHERE status = 'ACTIVE'`);
using materialized = filtered.collect({ streaming: true });
// Handles automatically freed in Rust at scope exit
```

### 3.2 Panic Safety & Buffer Ownership Contract
* **Zero Uncaught Panics:** Every `extern "C"` entrypoint wraps its body in `std::panic::catch_unwind`. Uncaught Rust panics never unwind across `bun:ffi` into Bun.
* **Thread-Local Error Channel:** On error or caught panic, Rust records a descriptive message in a thread-local `LAST_ERROR: RefCell<String>` and returns `0` (invalid `u64` handle) or `-1` status code. TypeScript reads failures via `bp_last_error()`.
* **Explicit Buffer Lifetimes:** Rust-allocated return buffers (Arrow IPC streams, contiguous column copies, JSON metadata, error strings) are returned as `(ptr, len)` pairs owned by the caller and freed explicitly via `bp_free_bytes(ptr, len)` immediately after copying into JS `TypedArray`s. Raw pointers into `SlotMap`-owned Arrow buffers are never handed across FFI without ref-counting or explicit copy.

### 3.3 Synchronous FFI & Event-Loop Guidance
* `bun:ffi` calls are synchronous. This is optimal (zero async scheduling overhead) for CLI batch runs (`kea run`, `anz-address-pack`) and metadata/schema inspection (`nRows: 0`).
* In **Kea Studio** (SvelteKit server), multi-second materializations or full pipeline runs must execute inside a Bun `Worker` or child process so the main HTTP event loop stays responsive.

---

## 4. Tabular & SQL Execution Engine

Most tabular transforms compile to SQL executed against Polars' `SQLContext` (which lowers to `LazyFrame` logical plans with projection/predicate pushdown and streaming execution), complemented by a small set of native Rust column helpers where PostgreSQL-style SQL dialects are awkward or require exact bit/hash parity.

### 4.1 Core TypeScript API

| Category | Methods / Operations | Notes |
| :--- | :--- | :--- |
| **I/O & Construction** | `scanParquet(path)`, `readParquet(path, { nRows, columns })`, `scanCsv(path)`, `readCsv(path, opts)`, `readNdjson(bytes)`, `fromColumns(record)`, `writeParquet(path, { compression: "zstd" })`, `sinkParquet(path)` | `scan*` returns `LazyFrame` for bounded-RAM streaming; `read*` returns eager `DataFrame`. |
| **Combining** | `DataFrame.concat(dfs, { how: "vertical" \| "diagonal" })` | Native Polars vertical and diagonal schema-aligning concat. |
| **Metadata** | `columns: string[]`, `height: number`, `schema: Record<string, DType>` | Safely reports `Binary` (WKB) and `List(Float64)` columns without throwing. |
| **SQL Querying** | `df.sql(query: string, tables?: Record<string, DataFrame \| LazyFrame>)` | Registers `self` (plus any named lookup/join frames) in a local `SQLContext`. |
| **Native Scalar Helpers** | `df.withHash64(sources, target)`, `df.withUnixDate(src, target, format)` | Runs directly on Arrow buffers in Rust for exact FNV-1a and bit-packed date parity. |
| **Inspection** | `rows()`, `row(idx)`, `slice(offset, len)`, `getColumn(name)` | Used only for Studio UI previews, scalar test assertions, and small summaries. |

### 4.2 Mapping Existing Kea Transforms to SQL & Native Helpers

| Kea Plugin | Execution Target | Implementation Strategy |
| :--- | :--- | :--- |
| `concat_text` | Polars SQL | `SELECT *, CONCAT_WS(sep, COALESCE(CAST("a" AS VARCHAR), ''), ...) AS "target" FROM self` |
| `unique` / `filter` / `agg` | Polars SQL | `SELECT DISTINCT ON (...)`, `WHERE ... IS NOT NULL`, `GROUP BY ... ORDER BY ...` |
| `lookup` | Polars SQL | Materialize YAML dictionary as small `DataFrame` (`lookup_tbl`) and run parallel `LEFT JOIN` preserving Kea's distinct `[NULL]` vs `[BLANK]` sentinel keys |
| `unix_to_date` / `year_month` | `bun-polars-ffi` | Native Rust Arrow pass over epoch/ISO timestamps (avoids PostgreSQL-dialect quirks in Polars SQL and guarantees exact `YYYYMMDD` / `(year << 4) \| month` bit-packing) |
| `composite_hash64` | `bun-polars-ffi` | Native FNV-1a 64-bit scalar function over Arrow string slices (preserves exact legacy hash parity) |
| `geometry_length` | `cosmkiwi-spatial-core` | Parallel `geo::HaversineLength` over `List(Float64)` or WKB `LineString` slices |
| `spatial_taxonomy` | `cosmkiwi-spatial-core` | Cached `rstar::RTree` + `wkb` + `geo::PreparedGeometry` point/midpoint/centroid/apportionment match |

---

## 5. Geospatial & Network Capabilities (`cosmkiwi-spatial-core`)

### 5.1 Spatial Indexing & Point-in-Polygon (`SpatialIndex`)
* Parses ISO WKB and PostGIS EWKB (`wkb` crate) into `geo::Geometry` and extracts bounding envelopes.
* Builds an `rstar::RTree` cached by `(filePath, keyColumn)` so reference boundary layers (meshblocks, suburbs, territorial authorities, catchments) are indexed once per pipeline run.
* Wraps candidate polygons in `geo::PreparedGeometry` for fast containment testing across exterior rings and interior holes, parallelized via `#[cfg(feature = "parallel")]`.

### 5.2 Non-Destructive Line-to-Polygon Allocation & Clipping
Apportions linear assets (pipes, cables, roads, rail) across intersecting polygons **without mutating or dropping source geometries or attributes**:

* **Fast-Path Containment:** Tests `prepared_poly.contains(&line)` before clipping. Lines wholly inside a single polygon receive `share = 1.0` immediately (~80–90% of segments), skipping boolean clipping.
* **Boolean Clipping (`geo::BooleanOps::clip`):** Boundary-crossing lines are clipped against candidate polygons to compute exact geodesic sub-lengths ($L_{\text{part}}$) and proportional shares ($L_{\text{part}} / L_{\text{total}}$).
* **Two Output Modes:**
  * `mode: "weights"` — Emits a compact allocation table `(row_idx, poly_id, allocated_m, share)` (or joins directly onto untouched source columns) for metric rollups (`metric * share`).
  * `mode: "clipped"` — Preserves the original `geom` column untouched while appending `poly_id`, `clipped_geom` (WKB), `clipped_length_m`, and `share` (zero-copy `Arc` sharing of parent columns).
* **Boundary & Remainder Controls:**
  * `includeUnallocated: true` emits a `poly_id = null` remainder row when $\sum L_{\text{part}} < L_{\text{total}}$ (e.g., coastal bridges or out-of-bounds segments) so shares always sum to `1.0`.
  * `boundaryMode: "split" | "first" | "allow_overlap"` prevents double-counting lines running along shared polygon borders.
* **Antimeridian Note:** Planar `geo::BooleanOps::clip` in `EPSG:4326` works accurately across mainland NZ (`166°E–179°E`); datasets spanning the `180°` antimeridian (e.g., Chatham Islands at `-176.5°`) should normalize longitudes (`lon < 0 ? lon + 360 : lon`) or project to `EPSG:2193` (NZTM2000) prior to clipping.

### 5.3 Network & Flow Connectivity (`NetworkGraph`)
Builds directed or undirected topological graphs (`petgraph` / Compressed Sparse Row CSR) directly from edge `DataFrame`s:

* **Dual Graph Construction:**
  1. *Topological:* Uses explicit `from_node` / `to_node` columns when available.
  2. *Spatial Snapping:* Clusters `LineString` start/end coordinates within `snapToleranceMeters` using an `rstar::RTree` when explicit node IDs are absent.
* **Non-Destructive Graph Operations:**
  * `connectedComponents()`: Union-Find island/orphan detection (`component_id`, `component_size`, `is_isolated`).
  * `trace({ seeds, direction, maxDistanceMeters, maxHops })`: Upstream/downstream BFS/Dijkstra traversal respecting open/closed switch or valve status columns (`is_reachable`, `hop_count`, `network_distance_m`).
  * `accumulateFlow({ demandCol, cycleHandling })`: Reverse topological rollup from extremities to outfalls/substations, computing cumulative downstream load (`cumulative_<metric>`, `upstream_edge_count`).
  * `shortestPath(from, to, costCol)`: Least-cost / geodesic routing via `petgraph::algo::astar`.
* **Edge Portability:** Serializes to a compact binary CSR `.graph.bin` artifact for sub-millisecond live tracing inside Cloudflare Workers via `edge-spatial-wasm`.

---

## 6. Columnar Export & Render-Prep Primitives

Rather than embedding application-specific file formats (`.sagg`, `.sbufpack`, `ztab`, `.bin`) inside Rust, `@cosmkiwi/bun-polars` provides generic, high-throughput columnar extraction and geometry-preparation primitives so any TypeScript binary packer can stream directly to disk with minimal RAM and zero per-row JS object allocation:

* **Contiguous Typed-Array Column Extraction (`col.toTypedArray({ fillNull? })`):**
  * Calls `.rechunk()` in Rust and copies numeric/boolean Arrow buffers (`UInt8`..`UInt64`, `Int8`..`Int64`, `Float32`, `Float64`) directly into JS `TypedArray`s (`Uint32Array`, `Float64Array`, etc.) in a single `memcpy`. Returns `{ data: TypedArray, validity?: Uint8Array }` (or applies `fillNull` when specified) so callers can cleanly distinguish `null` from `0`.
* **Packed Binary Column Views (`col.toBinaryBuffers()`):**
  * Calls `.rechunk()` and normalizes Polars' internal Arrow `Utf8View` / `BinaryView` / chunked buffers into contiguous `{ offsets: Uint32Array, data: Uint8Array, validity?: Uint8Array }` (upgrading to `BigUint64Array` offsets if payload > 4 GB), letting TS binary packers slice or hash raw bytes without allocating millions of `Buffer` or `string` wrappers.
* **Batched Arrow Streaming (`df.iterBatches(batchSize)`):**
  * Yields `DataFrame` slices (e.g., 65,536 rows per batch) so TypeScript packers can serialize multi-million-row outputs directly into a `Bun.file().writer()` sink with flat ~10–20 MB peak memory.
* **Generic Tile & Polygon Render Prep (`cosmkiwi-spatial-core`):**
  * `df.triangulatePolygons(geomCol)` — Runs `earcutr` triangulation in parallel across WKB polygons in Rust, returning flat `{ vertices: Float64Array, indices: Uint32Array, featureOffsets: Uint32Array }` buffers ready for direct binary tile packing.
  * `df.clipToBounds(geomCol, bounds)` — Clips geometries against tile bounding boxes in Rust (`geo::BooleanOps::clip`) prior to serialization.

---

## 7. Implementation Roadmap & CI Packaging

### Phase 1: Core `bun:ffi` + Polars SQL Runtime
* Scaffold Cargo workspace (`cosmkiwi-spatial-core`, `bun-polars-ffi`, `edge-spatial-wasm`) with `Swatinem/rust-cache` / `sccache` configured in GitHub Actions from day one.
* Implement generational `SlotMap` registries, `[Symbol.dispose]()`, `catch_unwind` + `bp_last_error()` + `bp_free_bytes()`, Parquet/CSV/NDJSON/Arrow IPC I/O, `concat`, metadata inspection, `SQLContext` execution, `withHash64` / `withUnixDate` scalar helpers, and `toTypedArray()` / `toBinaryBuffers()` / `iterBatches()`.
* Migrate `concat_text`, `unix_to_date`, `composite_hash64`, `lookup`, `unique`, and `spatial_aggregate` in Kea to `@cosmkiwi/bun-polars` and verify full test parity.

### Phase 2: Native Spatial, Clipping & Network Engine
* Implement `SpatialIndex` (`wkb` + `rstar` + `PreparedGeometry`), `geometryLength`, `allocateLineToPolygons`, `triangulatePolygons`, and `NetworkGraph` (`trace`, `accumulateFlow`, CSR binary export) in `cosmkiwi-spatial-core`.
* Wire into `bun-polars-ffi` and retire JS geometry/WKB loops in `spatial_taxonomy.ts`, `geometry_length.ts`, and tile triangulation.

### Phase 3: Edge WASM, Trans-Tasman Address Pack & Public Release
* Compile `edge-spatial-wasm` (`wasm-bindgen`, `parallel` disabled) and validate R2 range-backed clipping and network tracing in a Cloudflare Worker.
* Adopt `@cosmkiwi/bun-polars` in `@cosmkiwi/anz-address-pack` for streaming 15.99M-row G-NAF joins and binary index generation.
* Publish prebuilt platform binaries (`@cosmkiwi/bun-polars-{linux,darwin,win32}-{x64,arm64}`) via GitHub Actions `optionalDependencies` under MIT.