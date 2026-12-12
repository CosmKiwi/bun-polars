# Roadmap

This document tracks the current `0.1.x` baseline and planned work for `@cosmkiwi/bun-polars` and `@cosmkiwi/edge-spatial-wasm`. The next milestone (`0.2.0`) prioritizes **production hardening, concurrency safety, and verification of the existing foundation** before expanding the feature surface.

---

## `0.1.x` — Experimental Preview (Shipped)

- **Polars `py-2.2.0` SQL & Streaming Engine (`bun:ffi`):**
  - `LazyFrame` / `DataFrame` with standalone and bound `SQLContext`, `explain()`, `collect({ engine })`, multi-file `scanParquet(string | string[])`, CSV / NDJSON / Arrow IPC I/O, and Zstd `sinkParquet()`.
  - Bulk columnar extraction (`toTypedArray()`, `toBinaryBuffers()`, `iterBatches()`) with zero row-object materialization, plus `DataFrame.fromColumns()` ingestion.
  - Panic-safe FFI boundaries (`catch_unwind`), generational `SlotMap` handles, deterministic `using` (`[Symbol.dispose]()`) cleanup, and `mimalloc` (`local_dynamic_tls`) allocation.
- **Dual-Target Geospatial & Network Core (`cosmkiwi-spatial-core`):**
  - ISO WKB / PostGIS EWKB, `rstar` point-in-polygon (`SpatialIndex` + cached Parquet loader), non-destructive line-to-polygon allocation/clipping (`weights` and `clipped` modes), `earcutr` triangulation, and `petgraph` CSR `.graph.bin` network tracing, flow accumulation, and A* routing.
  - Shared single-crate core compiling to multi-threaded native `bun:ffi` (`rayon`) and single-threaded `wasm32` (`@cosmkiwi/edge-spatial-wasm`, 369 KB packaged).
- **Release & Upstream Automation:**
  - Prebuilt cross-platform npm packages (`linux-x64`, `linux-arm64`, `darwin-arm64`, `darwin-x64`, `win32-x64`, `edge-spatial-wasm`) with keyless OIDC Trusted Publishing and npm provenance.
  - Automated weekly upstream Polars `py-*` tracking workflow with contract tests and Draft PR diagnostics.
  - Unified TypeDoc + `rustdoc` documentation site and 4-engine TPC-H + WKB benchmark harness.

---

## `0.2.0` — Production Hardening (Priority 1)

Make the existing FFI, SQL, and spatial foundations boringly reliable under concurrent and hostile workloads before adding new API surface:

- **`Arc`-Backed Handle Registry & Concurrent Disposal Semantics:**
  - Refactor `HandleEntry` in `crates/bun-polars-ffi/src/registry.rs` to hold `Arc<NativeResource>` (with per-resource synchronization for mutable `DataFrame` operations) so operations acquire an `Arc` clone and release the global `SlotMap` lock immediately before executing.
  - Enforce deterministic concurrent semantics: `dispose()` removes the generational handle immediately (blocking all subsequent acquisitions via that handle), while any operation that already acquired a resource reference completes safely without racing or blocking.
- **FFI Lifecycle & Concurrency Stress-Test Suite:**
  - Dedicated stress suite covering repeated allocation/disposal loops, stale handles, double disposal, concurrent multi-Worker reads, `dispose()` racing against active operations, panic recovery across FFI, large-payload UTF-8 `toBinaryBuffers()` / `iterBatches()` transfers, and long-running Bun `Worker` RSS behavior.
- **Fail-Closed SQL AST Policy & Normalization Pass (`sqlparser::visitor::VisitorMut`):**
  - Single zero-regex AST pass pinned to the exact `sqlparser` version and dialect used by `polars-sql` (preventing parser differentials) before `SQLContext::execute()` that **fails closed** on unrecognized or unsupported syntax/constructs when `{ allowFileScans: false }` is set—explicitly permitting `With` (CTEs), `JOIN`s, `Derived`, `Pivot`, and `Unpivot`, while blocking file-reading table functions (`TableFactor::Table { args: Some(_) }`, `TableFactor::Function`), `COPY`, and DDL/DML statements.
  - Portable `Expr::Cast` type-alias canonicalization (`UINT8`→`UTINYINT`, `UINT16`→`USMALLINT`, `UINT32`→`UINTEGER`, `UINT64`→`UBIGINT`, `STRING`/`TEXT`→`VARCHAR`), native `$1` / `$param` bind parameters (`Value::Placeholder`), plus contract tests for `TRY_CAST` and double-quoted identifier preservation (`quote_style: Some('"')`).
  - Clearly document that SQL-level AST restrictions complement—and never replace—OS/container-level filesystem, network, and memory isolation for genuinely untrusted workloads.
- **Spatial Allocation Conservation & Determinism Verification:**
  - Property and regression tests proving metric conservation ($\sum \text{allocated} + \text{unallocated} = L_{\text{total}}$ within documented floating-point tolerance) across multipart geometries, zero-length/degenerate lines, invalid geometries, overlapping polygons, and shared polygon boundaries (`boundaryMode: "split" | "first" | "allow_overlap"`).
  - Content-hash determinism contract test verifying that explicit `ORDER BY` + `writeParquet()` / `sinkParquet()` produces bit-identical output after streaming `JOIN` / `GROUP BY`.
- **Benchmark Rigor & Independent WASM Benchmarks:**
  - Upgrade `benchmarks/` to report 10–20 repetition medians, p95 latency, cold vs. warmed runs, and peak RSS across multiple dataset scales (including 10M–50M row out-of-core spilling `GROUP BY` and wide-key `FULL OUTER JOIN` → `sinkParquet()` tests on constrained ARM SBCs and cgroup-limited Docker containers).
  - Add independent `@cosmkiwi/edge-spatial-wasm` benchmarks measuring WASM load, `.graph.bin` CSR deserialization, point-in-polygon, and tracing against Cloudflare Workers bundle/memory budgets (single-threaded, zero `SharedArrayBuffer` / COOP-COEP requirement).

---

## `0.2.x` — Spatial Completeness & SQL Ergonomics (Priority 2)

- **Spatial Proximity, Centroids & Geometry Prep (`cosmkiwi-spatial-core`, native + `wasm32`):**
  - Zero new crate dependencies (`geo`, `rstar`, `wkb_io`), compiling cleanly to both multi-threaded native `bun:ffi` (`rayon`) and single-threaded `wasm32`:
    - `mode: "dominant"` on line-to-polygon allocation (1:1 highest-share `poly_id` per `row_idx`, plus mixed `Point` + `LineString` WKB support alongside `weights` and `clipped`).
    - `df.simplify(geomCol, tolerance, { algorithm?: "rdp" | "vw", preserveTopology? })` (`geo::Simplify` / `geo::SimplifyVwPreserve`) and `df.geometryBounds(geomCol)` (parallel WKB pass returning contiguous `min_x, min_y, max_x, max_y`) to support JS-free vector tile preparation.
    - `df.polygonCentroids(geomCol, { mode?: "centroid" | "interior_point" })` — parallel `geo::Centroid` and guaranteed-interior `geo::InteriorPoint` extraction returning contiguous TypedArrays or WKB points.
    - `SpatialIndex.nearest(xs, ys, { maxDistanceMeters?, crsMode? })` — R-Tree nearest-polygon lookup (`k=1`) using latitude-compensated `cos(lat)` pruning and exact geometry distance verification (not bounding-box distance alone).
    - `PointIndex` (`fromCoords` / `fromWkb`, `nearest`, `withinTolerance`) — point-to-nearest-point and radius lookups via `rstar` for reverse-geocoding and point-enrichment workloads.
    - `LineIndex` (`fromWkb` / `fromParquetCached`, `nearest`, `withinTolerance`) — point-to-nearest-line and corridor/buffer searches returning flat TypedArrays / CSR pair tables (`line_id`, `distance_m`, snapped `snap_x`/`snap_y`, and `0.0..1.0` linear-referencing `fraction`), plus direct snapping of external point demands onto `NetworkGraph` edges.
    - General entity-graph ergonomics on `NetworkGraph.fromEdges()`: optional edge weights (defaulting to unit weight `1.0` for hop-only / non-GIS entity, k-NN, and contagion graphs).
- **Native Scalar Helpers, Lazy I/O & Columnar Ingestion Parity:**
  - Expand `withUnixDate()` to handle mixed numeric epoch-ms (including `0`), numeric strings, ISO-8601 strings, and nulls/blanks across `YYYYMMDD` (`UInt32` & `Utf8`), `(year << 4) | month` (`UInt16`), and `year`-only (`UInt16`).
  - Add packed binary & UTF-8 column ingestion (`{ offsets: Uint32Array, data: Uint8Array, validity?: Uint8Array, isUtf8?: boolean }`) to `DataFrame.fromColumns()` for zero-row-object WKB and large-text ingestion.
  - Add file-backed `LazyFrame.scanNdjson(path)` (`LazyJsonLineReader`, zero new features) and an `allStrings?: boolean` convenience alias (`inferSchemaLength: 0`) on `scanCsv()` / `readCsv()` for dirty raw CSV staging.
- **Polars 2.2 SQL Enhancements (`COPY TO`, `PIVOT`, Views/Macros):**
  - Contract tests for `COPY (...) TO`, `PIVOT`, and SQL views/macros.
- **Additional Streaming Sinks:**
  - Add `LazyFrame.sinkCsv()` and `LazyFrame.sinkNdjson()` alongside `sinkParquet()` for out-of-core high-cardinality exports.

---

## `0.3.x` — Distributed Execution, Cloud I/O & Extended Ecosystem (Priority 3)

- **Cloud & Async Object-Store I/O (`s3://`, `gs://`, `az://`, `https://`):**
  - Wire Polars `cloud` / `aws` / `gcp` / `azure` / `http` features with typed `cloudOptions` (credentials, custom endpoints for Cloudflare R2 / MinIO, retry/timeout settings) and contract tests for parallel HTTP/S3 Parquet range reads.
- **Parquet Row-Group & Slice Sharding:**
  - Expose `slice` / row-group range options on `scanParquet()` to support horizontal sharding across Bun `Worker` threads or multi-node workers, exchanging partial aggregates via Arrow IPC (`toIpc()` / `readIpc()`).
- **Extended Spatial & Graph Capabilities:**
  - GeoParquet metadata / CRS preservation and polygon-to-polygon spatial joins / overlay operations.
  - Pure-Rust raster/DEM contour polygonization (`contoursFromGrid` via marching squares, native + `wasm32`, zero GDAL) converting flat elevation grids into WKB contour/inundation polygons ready for `SpatialIndex`, `simplify()`, and `triangulatePolygons()`.
  - Local OpenStreetMap `.osm.pbf` reader (`readOsmPbf` / `scanOsmPbf` via pure-Rust `osmpbf`) producing Polars DataFrames of nodes and routable edges with WKB geometries that feed directly into `SpatialIndex` (`rstar`) and `NetworkGraph` (`petgraph`).
  - Incremental graph mutation / dynamic edge-weight overlays without rebuilding the full CSR `.graph.bin`.
- **Enterprise & Interop (`0.3.x+` → `1.0.0`):**
  - **Arrow C Data Interface Interop:** Zero-copy Arrow C Data Interface handoff with explicit ownership/lifetime contracts for interop with other native analytics libraries.
  - **Parquet Column Encryption:** Expose Polars `ParquetEncryptionProperties` / `ParquetDecryptionProperties` for column-level encryption of sensitive fields.
  - **`1.0.0` Stability Freeze:** Lock the public TypeScript API, C ABI stability policy, and `.graph.bin` (`CKGR`) binary format guarantees.

---

## Explicit Non-Goals

- **No C++ `PROJ` / `GDAL` on-the-fly CRS reprojection:** Keeping `cosmkiwi-spatial-core` 100% pure Rust with `crsMode: "geographic" | "projected"` avoids heavy C/C++ cross-compilation dependencies and keeps `@cosmkiwi/edge-spatial-wasm` compact (369 KB packaged). Reproject upstream when mixing coordinate systems.
- **No full Python Polars expression-builder AST parity:** SQL (`SQLContext`) + targeted native Rust scalar/spatial primitives remain the primary API surface rather than mirroring hundreds of expression-builder methods.
