# Roadmap

This document tracks the current baseline and potential future directions for `@cosmkiwi/bun-polars` and `@cosmkiwi/edge-spatial-wasm`. Items in `0.2.x` and beyond are exploratory and prioritized based on real-world usage and community feedback.

---

## `0.1.x` — Experimental Preview (Current)

- **Polars `py-2.2.0` SQL & Streaming Engine (`bun:ffi`):**
  - `LazyFrame` / `DataFrame` with standalone and bound `SQLContext`, `explain()`, `collect({ engine })`, multi-file `scanParquet(string | string[])`, CSV / NDJSON / Arrow IPC I/O, and Zstd `sinkParquet()`.
  - Zero-row-object columnar export (`toTypedArray()`, `toBinaryBuffers()`, `iterBatches()`) and `DataFrame.fromColumns()` ingestion.
  - Panic-safe FFI boundaries, generational `SlotMap` handles, deterministic `using` (`[Symbol.dispose]()`) cleanup, and `mimalloc` allocator.
- **Dual-Target Geospatial & Network Core (`cosmkiwi-spatial-core`):**
  - ISO WKB / PostGIS EWKB, `rstar` point-in-polygon (`SpatialIndex` + cached Parquet loader), non-destructive line-to-polygon allocation and bounds clipping, `earcutr` triangulation, and `petgraph` CSR `.graph.bin` network tracing, flow accumulation, and A* routing.
  - Shared single-crate core compiling to multi-threaded native `bun:ffi` (`rayon`) and single-threaded `wasm32` (`@cosmkiwi/edge-spatial-wasm`).
- **Release & Upstream Automation:**
  - Prebuilt cross-platform npm packages (`linux-x64`, `linux-arm64`, `darwin-arm64`, `darwin-x64`, `win32-x64`, `edge-spatial-wasm`).
  - Automated weekly upstream Polars `py-*` tracking workflow with contract tests and Draft PR diagnostics.
  - Unified TypeDoc + `rustdoc` documentation site and 4-engine TPC-H + WKB benchmark harness.

---

## `0.2.x` — Production Hardening & Edge Scale

- **Spatial Proximity & Centroids (`cosmkiwi-spatial-core`, native + `wasm32`):**
  - Completes a minimal 5-primitive spatial core (alongside `0.1`'s containment and line-to-polygon allocation/clipping) with zero new crate dependencies:
    - `df.polygonCentroids(geomCol, { mode?: "centroid" | "interior_point" })` — parallel `geo::Centroid` and guaranteed-interior `geo::InteriorPoint` extraction returning contiguous TypedArrays or WKB points.
    - `SpatialIndex.nearest(xs, ys, { maxDistanceMeters?, crsMode? })` — R-Tree nearest-polygon lookup (`k=1`) for points slightly outside polygon boundaries (e.g. road-frontage addresses).
    - `LineIndex` (`fromWkb` / `fromParquetCached`, `nearest`, `withinTolerance`) — point-to-nearest-line and corridor/buffer searches returning flat TypedArrays / CSR pair tables (`line_id`, `distance_m`, snapped `snap_x`/`snap_y`, and `0.0..1.0` linear-referencing `fraction`), plus direct snapping of external point demands onto `NetworkGraph` edges.
  - Uses latitude-compensated `cos(lat)` R-Tree pruning + exact `Haversine` distance in `geographic` mode and exact `Euclidean` distance in `projected` mode.
- **SQL Sandbox (`{ allowFileScans: false }`) for Multi-Tenant & AI Agents:**
  - AST-level SQL validation (via `sqlparser`, already in the `polars-sql` dependency tree) before `SQLContext::execute()` to optionally block file-reading table functions (`read_parquet`, `read_csv`, `read_ndjson`, `read_ipc`) and DDL/`COPY` write statements. Because `SQLContext` only exposes explicitly bound frames, this provides a zero-config SQL sandbox for Bun MCP servers, AI agents, and multi-tenant dashboards without interfering with host/TLS access.
- **Polars 2.2 SQL Enhancements (`COPY TO`, `PIVOT`, Views/Macros & Bind Parameters):**
  - Contract tests for `COPY (...) TO`, `PIVOT`, and SQL views/macros, plus native `$1` / `$param` parameter bindings on `LazyFrame.sql()` / `DataFrame.sql()` to eliminate string interpolation.
- **Cloud & Async Object-Store I/O (`s3://`, `gs://`, `az://`, `https://`):**
  - Wire Polars `cloud` / `aws` / `gcp` / `azure` / `http` features with typed `cloudOptions` (credentials, custom endpoints for Cloudflare R2 / MinIO, retry/timeout settings) and contract tests for parallel HTTP/S3 Parquet range reads.
- **Parquet Row-Group & Slice Sharding:**
  - Expose `slice` / row-group range options on `scanParquet()` to support horizontal sharding across Bun `Worker` threads or multi-node workers, exchanging partial aggregates via zero-copy Arrow IPC (`toIpc()` / `readIpc()`).
- **Additional Streaming Sinks:**
  - Add `LazyFrame.sinkCsv()` and `LazyFrame.sinkNdjson()` alongside `sinkParquet()` for out-of-core high-cardinality exports.
- **Out-of-Core Edge & Container Benchmarks:**
  - Add reproducible 30M–100M row spilling `GROUP BY` and `JOIN` benchmarks targeting memory-constrained ARM SBCs and cgroup-limited Docker containers (`POLARS_OOC_MEMORY_BUDGET_MB`, `POLARS_TEMP_DIR`, `POLARS_MAX_THREADS`, `MIMALLOC_PURGE_DELAY`).

---

## `0.3.x+` — Enterprise & Extended Spatial / Analytics

- **Parquet Column Encryption:**
  - Expose Polars `ParquetEncryptionProperties` / `ParquetDecryptionProperties` for column-level encryption of sensitive fields while keeping non-sensitive columns readable without keys.
- **Arrow C Data Interface Interop:**
  - Explore zero-copy Arrow C Data Interface handoff with other native libraries.
- **Extended Spatial & Graph Capabilities:**
  - Local OpenStreetMap `.osm.pbf` reader (`readOsmPbf` / `scanOsmPbf` via pure-Rust `osmpbf`) producing Polars DataFrames of nodes and routable edges with WKB geometries that feed directly into `SpatialIndex` (`rstar`) and `NetworkGraph` (`petgraph`) without Overpass API limits.
  - Polygon-to-polygon spatial joins / overlay operations and GeoParquet metadata / CRS preservation.
  - Incremental graph mutation / dynamic edge-weight overlays without rebuilding the full CSR `.graph.bin`.
- **`1.0.0` Stability Freeze:**
  - Lock the public TypeScript API, C ABI stability policy, and `.graph.bin` (`CKGR`) binary format guarantees.

---

## Explicit Non-Goals

- **No C++ `PROJ` / `GDAL` on-the-fly CRS reprojection:** Keeping `cosmkiwi-spatial-core` 100% pure Rust with `crsMode: "geographic" | "projected"` avoids heavy C/C++ cross-compilation dependencies and keeps `@cosmkiwi/edge-spatial-wasm` compact (~369 KB). Reproject upstream when mixing coordinate systems.
- **No full Python Polars expression-builder AST parity:** SQL (`SQLContext`) + targeted native Rust scalar/spatial primitives remain the primary API surface rather than mirroring hundreds of expression-builder methods.
