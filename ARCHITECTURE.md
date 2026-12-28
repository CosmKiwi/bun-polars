# Architecture & Design Document: `@cosmkiwi/bun-polars` & `cosmkiwi-spatial-core`

**Status:** Implemented — Experimental (`0.x`, MIT)  
**Scope:** Native Rust DataFrame, SQL, Geospatial, and Network Connectivity Engine for Bun (`bun:ffi`) and Edge/Browser Runtimes (`wasm32`)

---

## 1. Executive Summary & Goals

`@cosmkiwi/bun-polars` provides a unified Rust execution layer for TypeScript and Bun applications, replacing Node N-API DataFrame wrappers (`nodejs-polars`) and JS-bound GIS loops. Rather than exposing hundreds of fragile expression bindings across FFI, the system pairs **Polars' SQL and streaming `LazyFrame` engine** with a **pure-Rust spatial and graph crate (`cosmkiwi-spatial-core`)**.

### Primary Design Goals
1. **Zero Row-Object Materialization Across FFI:** Millions of rows remain in contiguous Apache Arrow buffers from Parquet/CSV/NDJSON/Arrow IPC ingest through SQL transforms, spatial joins, line-to-polygon clipping, and network flow tracing—exposed to TypeScript binary packers only as contiguous `TypedArray` / packed binary buffers or streamed batches.
2. **Low-Maintenance Upstream Polars Tracking:** Only one thin glue crate (`bun-polars-ffi`) imports `polars`, with all version-sensitive Polars calls isolated behind `src/polars_compat.rs`. The workspace tracks upstream `pola-rs/polars` `py-*` release tags (e.g., `py-2.2.0`) via an automated weekly CI workflow (`polars-update.yml`) and contract test suite.
3. **Dual-Target Execution (Native `bun:ffi` + Edge/Browser `wasm32`):** The spatial and network core compiles cleanly to both multi-threaded native shared libraries (`cdylib` via `bun:ffi` with `rayon` parallelism) and single-threaded WebAssembly (`wasm32-unknown-unknown` via `wasm-bindgen`, ~808 KB raw `.wasm`) for edge workers and browser runtimes.
4. **Domain-Agnostic Core:** Keeps application-specific binary file framing in TypeScript while providing generic, high-throughput Arrow `TypedArray` / packed binary accessors and Rust geometry prep (`geo` / `earcut` triangulation, tile clipping) in the engine.
5. **Bounded Memory, Performance & Panic-Safe FFI:** Supports lazy scans (`scanParquet`, `scanCsv`, including remote HTTP Range reads via Polars `cloud`), streaming sinks (`sinkParquet`), `mimalloc` global allocation, generational handle disposal (`[Symbol.dispose]()`), `catch_unwind` panic boundaries, and explicit buffer ownership.

---

## 2. System Architecture & Crate Topology

The Rust repository is structured as a three-crate Cargo workspace (Rust Edition 2024) with strict dependency boundaries:

```text
┌────────────────────────────────────────────────────────────────────────────┐
│                         TypeScript / Bun Consumers                         │
│           (CLI Data Pipelines, Servers, Workers, Binary Packers)           │
└─────────────────────────────────────┬──────────────────────────────────────┘
                                      │ bun:ffi (Generational u64 Handles + TypedArrays)
┌─────────────────────────────────────▼──────────────────────────────────────┐
│  Crate 2: bun-polars-ffi (cdylib, `parallel` feature, `mimalloc`)          │
│  • Generational parking_lot::RwLock<SlotMap> Registry (DataFrame,          │
│    Box<LazyFrame>, SpatialIndex, NetworkGraph)                             │
│  • Panic-safe extern "C" ABI (catch_unwind + thread-local LAST_ERROR)      │
│  • Isolated Polars adapter (`polars_compat.rs`): Parquet/CSV/NDJSON/IPC,   │
│    HTTP Range (`cloud`), Zstd streaming sinks, SQLContext                  │
│  • Native scalar helpers (FNV-1a hash64, epoch/ISO date bit-pack)          │
│  • Contiguous Arrow buffer extraction (TypedArray, Utf8View/BinaryView)    │
└─────────────────────────────────────┬──────────────────────────────────────┘
                                      │ Raw Rust primitives (&[f64], &[u8], &[u32])
┌─────────────────────────────────────▼──────────────────────────────────────┐
│  Crate 1: cosmkiwi-spatial-core (Pure Rust, wasm32-compatible, zero Polars)│
│  • Zero-dependency ISO WKB & PostGIS EWKB parser/encoder (`wkb_io`)        │
│  • Spatial R-Tree indexing (`rstar`) & point-in-polygon (`geo`)            │
│  • Geodesic (Haversine) & planar (Euclidean) line lengths (`crsMode`)      │
│  • Non-destructive line-to-polygon clipping & bounds clipping (`geo`)      │
│  • Graph topology, tracing, flow accumulation, Dijkstra & CSR export       │
│  • Parallel polygon triangulation (`geo` / `earcut`)                       │
│  • Optional `parallel` feature (`rayon` gated on `not(target_arch="wasm32")`)
└─────────────────────────────────────┬──────────────────────────────────────┘
                                      │ wasm-bindgen (`--target bundler` & `--target web`)
┌─────────────────────────────────────▼──────────────────────────────────────┐
│  Crate 3: edge-spatial-wasm (wasm32-unknown-unknown, single-threaded)      │
│  • Edge Workers (R2/HTTP Range artifacts) & Browser ESM runtimes           │
└────────────────────────────────────────────────────────────────────────────┘
```

### Crate Responsibilities
* **`cosmkiwi-spatial-core`:** Pure Rust (`std` + `alloc`, `wasm32-compatible`), containing all geometry, spatial indexing, clipping, graph traversal, and triangulation logic. Takes only standard Rust slices (`&[f64]`, `&[u8]`, `&[u32]`). Never imports `polars`, `bun`, or `wasm-bindgen`. Gates `rayon` behind `#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]` so native builds saturate all CPU cores while `wasm32` builds always compile single-threaded with zero `SharedArrayBuffer` dependencies.
* **`bun-polars-ffi`:** The sole crate importing `polars` (pinned to `pola-rs/polars` `py-*` tags with Polars' `hashbrown` `[patch.crates-io]` fork). Uses `mimalloc` (with `local_dynamic_tls` for safe `dlopen` on Linux ARM64) as `#[global_allocator]` to reduce multi-threaded heap contention, enables `cosmkiwi-spatial-core/parallel`, manages generational handle lifecycles, executes `LazyFrame` / `SQLContext` plans, extracts Arrow buffers to pass into `cosmkiwi-spatial-core`, and wraps returned buffers back into Polars `DataFrame`s.
* **`edge-spatial-wasm`:** Depends on `cosmkiwi-spatial-core` (with `default-features = false`) + `wasm-bindgen`. Exposes ESM + `.d.ts` bindings (`@cosmkiwi/edge-spatial-wasm`) for on-demand tile clipping, point-in-polygon lookups, triangulation, and live CSR `.graph.bin` network tracing in edge workers and browsers.

---

## 3. FFI Contract, Concurrency & Memory Management (`bun:ffi`)

### 3.1 Generational Handle Slab & Deterministic Cleanup
Arrow buffers allocated in Rust are invisible to JavaScriptCore's garbage collector. To prevent memory leaks, lock contention, and use-after-free bugs:
* **`Arc`-Backed Generational Registry (`registry.rs`):** All native objects live in a global `parking_lot::RwLock<SlotMap<DefaultKey, Arc<NativeResource>>>` (`parking_lot::RwLock` never poisons if a panic is caught, and `LazyFrame` is boxed). Handles cross FFI via `KeyData::as_ffi()` / `KeyData::from_ffi(u64)`.
  * **Acquire & release immediately:** Every FFI operation locks the global `SlotMap` only long enough to validate the generational key and clone `Arc<NativeResource>`, then drops the global lock before executing.
  * **Per-resource synchronization:** Immutable resources (`LazyFrame`, `SpatialIndex`, `NetworkGraph`) execute lock-free through their cloned `Arc`; `DataFrame` uses a per-resource `parking_lot::RwLock<DataFrame>` so concurrent reads run in parallel and mutations lock only that single `DataFrame`.
  * **Concurrent disposal semantics:** `dispose()` removes the generational key immediately—blocking all subsequent acquisitions via that handle (even after slot reuse)—while any in-flight operation holding a cloned `Arc` completes safely and drops the underlying resource when its last reference exits.
* Every TypeScript wrapper (`LazyFrame`, `DataFrame`, `SpatialIndex`, `NetworkGraph`) extends `NativeHandle` implementing `Disposable` (`[Symbol.dispose]()`) for deterministic cleanup with TypeScript's `using` keyword, backed by a `FinalizationRegistry` fallback.

```typescript
using raw = DataFrame.scanParquet("assets.parquet");
using filtered = raw.sql(`SELECT * FROM self WHERE status = 'ACTIVE'`);
using materialized = filtered.collect(); // streaming by default in Polars 2.x
// Handles automatically freed in Rust at scope exit
```

### 3.2 Panic Safety & Buffer Ownership Contract
* **Zero Uncaught Panics:** Every `extern "C"` entrypoint wraps its body in `std::panic::catch_unwind`. Uncaught Rust panics never unwind across `bun:ffi` into Bun.
* **Thread-Local Error Channel:** On error or caught panic, Rust records a descriptive message in a thread-local `LAST_ERROR: RefCell<String>` and returns `0` (invalid `u64` handle) or `-1` status code. TypeScript reads failures immediately via `bp_last_error()`.
* **Explicit Buffer Lifetimes (Copy-and-Free Contract):** Because `bun:ffi` does not support returning C structs by value, Rust-allocated return buffers (Arrow IPC streams, contiguous column copies, JSON metadata, error strings) are written into caller-provided out-pointer parameters `(out_ptr, out_len)` via `Vec::into_boxed_slice()` (guaranteeing `capacity == len`), copied into JS `TypedArray`s in a single bulk `memcpy`, and freed immediately via `bp_free_bytes(ptr, len)`. In `0.x`, `@cosmkiwi/bun-polars` intentionally favors this predictable copy-and-free bulk transfer over borrowed external `ArrayBuffer`s to avoid dangling-pointer lifetimes across GC boundaries.

### 3.3 Synchronous FFI & Event-Loop Guidance
* `bun:ffi` calls are synchronous, giving zero async scheduling overhead for CLI batch pipelines and fast metadata/schema inspection (`nRows: 0`).
* In long-running HTTP servers, multi-second materializations or large pipeline runs should execute inside a Bun `Worker` or child process so the main HTTP event loop stays responsive.

---

## 4. Tabular & SQL Execution Engine

Most tabular transforms compile to SQL executed against Polars' `SQLContext` (lowering to `LazyFrame` logical plans with projection/predicate pushdown and streaming execution), complemented by native Rust scalar helpers where PostgreSQL-style SQL dialects are awkward or exact bit/hash parity is required.

### 4.1 Core TypeScript API

| Category | Methods / Operations | Notes |
| :--- | :--- | :--- |
| **I/O & Construction** | `LazyFrame.scanParquet(pathOrPaths)`, `DataFrame.readParquet(path, { nRows, columns })`, `LazyFrame.scanCsv(path, opts)`, `DataFrame.readCsv(path, opts)`, `LazyFrame.scanNdjson(path)`, `DataFrame.readNdjson(bytes)`, `DataFrame.readIpc(bytes)`, `df.writeIpc()`, `DataFrame.fromColumns(record)`, `df.writeParquet(path, opts)`, `lf.sinkParquet(path, opts)`, `lf.sinkCsv(path, opts)`, `lf.sinkNdjson(path)` | `LazyFrame.scanParquet()` accepts a single path, glob, or `string[]` list of paths and returns a lazy `LazyFrame` (canonical out-of-core entry point); `DataFrame.readParquet()` returns an eager `DataFrame`. |
| **Execution & Planning** | `lf.collect({ engine?: "auto" \| "streaming" \| "in-memory" })`, `lf.explain(optimized?)` | Polars 2.x runs on the streaming engine (with spill-to-disk) by default; `explain()` returns the logical query plan for inspecting pushdowns. |
| **Combining** | `DataFrame.concat(dfs, { how: "vertical" \| "diagonal" })`, `LazyFrame.concat(frames, opts)` | Native Polars vertical and diagonal schema-aligning concat. |
| **Metadata** | `columns: string[]`, `height: number`, `schema: Record<string, DType>` | Safely reports `Binary` (WKB) and `List(Float64)` columns without throwing. |
| **SQL Querying** | `LazyFrame.sql(query, tables?)`, `DataFrame.sql(query, tables?)`, `lf.sql(query, tables?)`, `df.sql(query, tables?)` | Standalone static overloads query `read_parquet(...)` / named tables directly; instance methods also register `self` in a local `SQLContext` (passing 64-bit generational handles as decimal strings). |
| **Native Scalar Helpers** | `df.withHash64(sources, target, opts?)`, `df.withUnixDate(src, target, format)` | Runs directly on Arrow buffers in Rust for FNV-1a 64-bit hashing and `YYYYMMDD` / `(year << 4) \| month` bit-packing. |
| **Inspection** | `rows(offset?, len?)`, `row(idx)`, `slice(offset, len)`, `getColumn(name)` | Used for previews, scalar assertions, and small summaries. |

### 4.2 Common Tabular & Spatial Transform Patterns

| Transform Pattern | Execution Target | Strategy |
| :--- | :--- | :--- |
| Text concatenation | Polars SQL | `SELECT *, CONCAT_WS(sep, COALESCE(CAST("a" AS VARCHAR), ''), ...) AS "target" FROM self` |
| Deduplication / filter / aggregation | Polars SQL | `SELECT DISTINCT ON (...)`, `WHERE ... IS NOT NULL`, `GROUP BY ... ORDER BY ...` |
| Dictionary / lookup joins | Polars SQL | Materialize lookup table via `DataFrame.fromColumns(...)` and run parallel `LEFT JOIN` (supporting distinct `[NULL]` vs `[BLANK]` sentinel keys) |
| Epoch / ISO date encoding | `bun-polars-ffi` | Native Rust Arrow pass (`withUnixDate`) producing `UInt32` `YYYYMMDD` or `(year << 4) \| month` |
| Composite 64-bit hashing | `bun-polars-ffi` | Native FNV-1a 64-bit pass (`withHash64`) over Arrow UTF-8 slices |
| Linear geometry length | `cosmkiwi-spatial-core` | Parallel Haversine (`geographic`) or Euclidean (`projected`) length over `Binary` (WKB) or `List(Float64)` coordinate slices |
| Spatial polygon matching | `cosmkiwi-spatial-core` | Cached `rstar::RTree` + `wkb_io` point / midpoint / centroid containment |

---

## 5. Geospatial & Network Capabilities (`cosmkiwi-spatial-core`)

### 5.1 Spatial Indexing & Point-in-Polygon (`SpatialIndex`)
* Parses ISO WKB and PostGIS EWKB (2D/Z/M/ZM, SRID, LE/BE) via an internal zero-dependency parser (`wkb_io.rs`) into `geo::Geometry<f64>` and extracts bounding envelopes.
* Builds a thread-safe (`Send + Sync`) `rstar::RTree` over polygon envelopes with `MultiPolygon::contains` testing across exterior rings and interior holes, parallelized via `par::map_slice`.
* Supports opt-in boundary-layer caching via `SpatialIndex.fromParquetCached(filePath, { idCol, geomCol })` keyed by `(resolvedPath, idCol, geomCol, mtimeMs)` with explicit cleanup via `SpatialIndex.clearCache()`.

### 5.2 Non-Destructive Line-to-Polygon Allocation & Clipping
Apportions linear features across intersecting polygons **without mutating or dropping source geometries or attributes**:

* **Fast-Path Containment:** Tests `poly.contains(&line)` before clipping. Lines wholly inside a single polygon receive `share = 1.0` immediately (~80–90% of segments), skipping boolean clipping.
* **Boolean Clipping (`geo::BooleanOps::clip`):** Boundary-crossing lines are clipped against candidate polygons in planar coordinate space to compute sub-lengths ($L_{\text{part}}$) and proportional shares ($L_{\text{part}} / L_{\text{total}}$). `crsMode: "geographic"` measures line lengths using Haversine (meters), while `crsMode: "projected"` uses planar Euclidean distance; note that Haversine length measurement does not make planar clipping geodesically exact, so datasets spanning large extents, high latitudes, or the antimeridian should project to a local metric CRS (`crsMode: "projected"`) prior to clipping.
* **Two Output Modes:**
  * `mode: "weights"` — Emits a compact allocation table `(row_idx, poly_id, allocated_m, share)` for metric rollups (`metric * share`).
  * `mode: "clipped"` — Preserves all parent DataFrame columns (including untouched original `geom`) while appending `row_idx`, `poly_id`, `clipped_geom` (WKB), `clipped_length_m`, and `share` (controllable via `preserveParentColumns`).
* **Boundary & Remainder Controls:**
  * `includeUnallocated: true` emits a `poly_id = null` remainder row when $\sum L_{\text{part}} < L_{\text{total}}$ so shares always sum to `1.0`.
  * `boundaryMode: "split" | "first" | "allow_overlap"` prevents double-counting lines running along shared polygon borders.
* **Antimeridian Note:** Planar `geo::BooleanOps::clip` in `EPSG:4326` works accurately away from `±180°`; datasets spanning the antimeridian should normalize longitudes (`lon < 0 ? lon + 360 : lon`) or project to a local projected CRS (with `crsMode: "projected"`) prior to clipping.

### 5.3 Network & Flow Connectivity (`NetworkGraph`)
Builds directed or undirected topological graphs (native cached CSR adjacency + Compressed Sparse Row `.graph.bin`) directly from edge `DataFrame`s:

* **Dual Graph Construction:**
  1. *Topological (`NetworkGraph.fromEdges`):* Uses explicit `from_node` / `to_node` / `length_m` (and optional `is_open`) columns.
  2. *Spatial Snapping (`NetworkGraph.fromWkb`):* Clusters `LineString` start/end coordinates within `snapToleranceMeters` using an `rstar::RTree` when explicit node IDs are absent.
* **Non-Destructive Graph Operations:**
  * `connectedComponents()`: Union-Find island/orphan detection (`edge_idx`, `component_id`, `component_size`, `is_isolated`).
  * `trace({ seeds, direction, maxDistanceMeters, maxHops })`: Upstream/downstream/both Dijkstra traversal respecting open/closed edge status (`edge_idx`, `is_reachable`, `hop_count`, `network_distance_m`).
  * `accumulateFlow(df, { demandCol, cycleHandling })`: Reverse topological rollup from extremities to outfalls/sinks (`edge_idx`, `cumulative_<metric>`, `upstream_edge_count`).
  * `shortestPath(fromNode, toNode, cost?)`: Least-cost routing via cached CSR Dijkstra, using edge `length_m` by default or an optional custom `costCol`.
* **Edge Portability:** Serializes to a compact binary CSR `.graph.bin` (`CKGR` header) artifact via `toCsr()` / `fromCsr()` for low-latency live tracing inside edge workers via `edge-spatial-wasm` (Polars tabular execution remains native-only; WASM executes only `cosmkiwi-spatial-core` algorithms within single-threaded linear memory).

---

## 6. Columnar Export & Render-Prep Primitives

Rather than embedding application-specific binary file formats inside Rust, `@cosmkiwi/bun-polars` provides generic, high-throughput columnar extraction and geometry-preparation primitives so any TypeScript binary packer can stream directly to disk with minimal RAM and zero per-row JS object allocation:

* **Contiguous Typed-Array Extraction (`col.toTypedArray({ fillNull? })`):**
  * Calls `.rechunk()` in Rust and copies numeric/boolean Arrow buffers (`UInt8`..`UInt64`, `Int8`..`Int64`, `Float32`, `Float64`, `Boolean`) directly into JS `TypedArray`s in a single `memcpy`. Returns `{ dtype, data, validity? }` (dense `1`/`0` `Uint8Array` validity mask when nulls are present and `fillNull` is omitted).
* **Packed Binary / UTF-8 Views (`col.toBinaryBuffers()`):**
  * Calls `.rechunk()` and normalizes Polars' internal Arrow `Utf8View` / `BinaryView` / chunked buffers into contiguous `{ offsets, data, validity?, isUtf8 }` (`Uint32Array` offsets, auto-upgrading to `BigUint64Array` if payload > 4 GB).
* **Batched Arrow Streaming (`LazyFrame.iterBatches(opts)` & `DataFrame.iterBatches(batchSize)`):**
  * `LazyFrame.iterBatches(opts)` executes out-of-core via Polars `sink_batches` backed by a `BatchStream` handle (`parking_lot::Mutex<BatchStream>` on a bounded `sync_channel(1)` for backpressure, with immediate producer cancellation on `break`, exception, or handle disposal).
  * `DataFrame.iterBatches(batchSize)` yields sliced `DataFrame` handles with automatic disposal on each iteration, acquiring the per-`DataFrame` `parking_lot::RwLock` only during each slice and dropping the global `SlotMap` lock immediately after `Arc::clone`.
* **Generic Tile & Polygon Render Prep (`cosmkiwi-spatial-core`):**
  * `df.triangulatePolygons(geomCol)` — Parallel `geo` (`earcut`) triangulation across WKB polygons returning flat `{ vertices: Float64Array, indices: Uint32Array, featureOffsets: Uint32Array }`.
  * `df.clipToBounds(geomCol, bounds, targetCol?)` — Clips geometries against `[minX, minY, maxX, maxY]` bounding boxes in Rust (`geo::BooleanOps::clip` / `intersection`).

---

## 7. CI, Upstream Polars Tracking, Benchmarking & Packaging

* **Continuous Integration (`.github/workflows/ci.yml`):** Runs `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo test -p cosmkiwi-spatial-core --no-default-features`, `cargo check -p edge-spatial-wasm --target wasm32-unknown-unknown`, `bun run typecheck`, and `bun test` across Linux (PRs + `main` merges) and macOS/Windows (PRs + manual dispatch), with `Swatinem/rust-cache` and `CARGO_PROFILE_DEV_DEBUG=0`.
* **Automated Polars Release Tracking (`.github/workflows/polars-update.yml` + `scripts/check-polars-update.ts`):** Weekly cron + manual `workflow_dispatch` (supporting `py-*` release tags by default, or explicit crates.io `--version` / git `--rev`). Runs the full compatibility & contract test suite and opens a ready-to-merge PR on pass—or a **Draft PR** with the bumped `Cargo.toml` and compiler/test diagnostics on API breaks.
* **Cross-Platform npm & WASM Release (`.github/workflows/release.yml`):** Tag-triggered (`v*`) + manual (`dry_run` supported) pipeline building 5 native platform packages (`@cosmkiwi/bun-polars-{linux-x64,linux-arm64,darwin-arm64,darwin-x64,win32-x64}`) and `@cosmkiwi/edge-spatial-wasm` (`wasm-bindgen --target bundler` & `--target web`), publishing platform packages first and `@cosmkiwi/bun-polars` last (auto-tagging pre-releases with `--tag next`).
* **API Documentation (`.github/workflows/docs.yml`):** Builds TypeScript API docs (`typedoc`) and Rust docs (`cargo doc --no-deps --workspace`) into a unified GitHub Pages site.
* **Isolated 4-Engine Benchmark Suite (`benchmarks/`):** Excluded from npm/Cargo workspaces; verifies row/checksum parity and benchmarks `@cosmkiwi/bun-polars` against `nodejs-polars`, Python Polars, and DuckDB (including DuckDB Spatial) on TPC-H SF1 and WKB spatial/network workloads.
