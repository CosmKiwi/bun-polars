# Roadmap

This document tracks shipped milestones (`0.1.x` → `0.3.1`) and planned work for `@cosmkiwi/bun-polars` and `@cosmkiwi/edge-spatial-wasm`. With `0.2.0`–`0.3.1` production hardening, exploratory/AI-native DX, profiling/contracts, streaming, spatial proximity indexes, pure-Rust regular-grid contours/zonal weights, GPU contour triangulation, GeoParquet 1.1.0 metadata, and `.graph.bin` v1 formalization complete, the next milestones (`0.3.x` / `0.4.0`) focus on **cloud/sharded I/O, extended spatial/graph primitives, and Arrow interop**.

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

## `0.2.0` / `0.2.1` — Production Hardening & DX Polish (Shipped)

Hardened the FFI, SQL, and spatial foundations under concurrent and hostile workloads, and folded real-world dogfooding ergonomics into the core API:

- **`Arc`-Backed Handle Registry & Concurrent Disposal Semantics:**
  - Refactored `HandleEntry` in `crates/bun-polars-ffi/src/registry.rs` to store `Arc<NativeResource>` (with per-resource `parking_lot::RwLock<DataFrame>` for mutable `DataFrame` operations) so operations acquire an `Arc` clone and release the global `SlotMap` lock immediately before executing.
  - Enforced and barrier-tested deterministic concurrent semantics: `dispose()` removes the generational handle immediately (blocking all subsequent acquisitions via that handle, even after slot reuse), while any in-flight operation completes safely on its `Arc` clone.
- **FFI Lifecycle & Concurrency Stress-Test Suite:**
  - Dedicated Rust barrier concurrency tests + Bun multi-Worker stress suite (`packages/bun-polars/test/memory/concurrency-stress.test.ts`) covering repeated allocation/disposal loops, stale handles, double disposal, concurrent multi-Worker SQL/Spatial/Network execution, `dispose()` racing against active reads/mutations, error recovery, large-payload UTF-8 `toBinaryBuffers()` / `iterBatches()`, and bounded RSS behavior.
- **Fail-Closed SQL AST Policy & Normalization Pass (`sqlparser::visitor::VisitorMut`):**
  - Single zero-regex AST pass pinned to `sqlparser 0.63.0` (`polars-sql`'s exact version and `GenericDialect`) before `SQLContext::execute()`, exposed via `policy: "restricted"` (distinct from trusted default execution) that **fails closed** on unrecognized or unsupported syntax/constructs—explicitly permitting `With` (CTEs), `JOIN`s, `Derived`, `Pivot`, and `Unpivot`, while blocking file-reading table functions (`TableFactor::Table { args: Some(_) }`, `TableFactor::Function`), `COPY`, stacked queries, and DDL/DML statements.
  - Portable `Expr::Cast` type-alias canonicalization (`UINT8`→`UTINYINT`, `UINT16`→`USMALLINT`, `UINT32`→`UINTEGER`, `UINT64`→`UBIGINT`, `STRING`/`TEXT`→`VARCHAR`), native `$1` / `$param` bind parameters (`Value::Placeholder`), trusted-mode fast path, plus contract tests for `TRY_CAST`, double-quoted identifier preservation (`quote_style: Some('"')`), and streaming `ORDER BY` + `sinkParquet()` byte-identical determinism.
  - Documented that SQL-level AST restrictions complement—and never replace—OS/container-level filesystem, network, and memory isolation for genuinely untrusted workloads.
- **Spatial Allocation Conservation & Determinism Verification:**
  - Hardened overlapping-polygon fast-path determinism in `clipping.rs` and added conservation property tests proving $\sum \text{allocated} + \text{unallocated} = L_{\text{total}}$ (within `1e-6`) across multipart geometries, zero-length/degenerate lines, overlapping polygons, and all three boundary modes (`split` | `first` | `allow_overlap`).
- **Fuzzing & `.graph.bin` (`CKGR`) Binary Format Hardening:**
  - Hardened `wkb_io.rs` against untrusted `u32::MAX` OOM allocation bombs (`validate_count` before `Vec::with_capacity`) and stack-overflow recursion (`MAX_WKB_DEPTH = 32`), plus 1,024 deterministic malformed-input fuzz tests.
  - Hardened `NetworkGraph::from_csr_bytes` with checked integer arithmetic (safe on 32-bit `wasm32`), `row_ptr` endpoint validation, `col_idx < num_nodes` bounds validation, and finite non-negative weight checks, plus 500 deterministic CSR fuzz tests.
- **Programmatic Benchmarks, Isolated Peak RSS & Independent WASM Benchmarks:**
  - Upgraded `benchmarks/` to report 10-repetition medians (`BENCH_RUNS`), mean, min, p95, max, cold-start latency, and isolated per-process Peak RSS (`benchmarks/memory-profile.ts`) across all 4 native engines (`bun-polars`, `nodejs-polars`, `python-polars`, `duckdb`).
  - Added `benchmarks/generate-report.ts` to deterministically generate `BENCHMARKS.md` and sync the `README.md` table from `benchmarks/results/latest.json` (`bun run benchmarks:verify-report`).
  - Added independent `@cosmkiwi/edge-spatial-wasm` (`04-edge-wasm.ts`) benchmarks measuring single-threaded `wasm32` CSR `.graph.bin` deserialization (`1.1 ms` for 100k edges / 1.7 MB), network tracing (`21.9 ms`), and point-in-polygon (`10.4 ms` for 50k × 100 zones).
- **Columnar DX & Packaging (`0.2.0` / `0.2.1`):**
  - Added `df.toColumnar()`, `StringView` / `BinaryView` (with `equals(a, b)` and `byteAt(i)` for zero-string-decoding sorted-run packing), zero-scan `LazyFrame.columns` / `schema` / `schemaFields`, and `CsvOptions.allStrings` (`inferSchemaLength: 0` alias) for dirty raw CSV staging.
  - Added `NodeNext` ESM `dist/*.js` + `dist/*.d.ts` build (`bun run build:ts`).

---

## `0.2.2` — Audit, Performance & Edge Optimization (Shipped)

Resolved all 28 findings from the internal and upstream dependency audits (`polars`, `geo`, `rstar`, `petgraph`, `bun:ffi`, `hyparquet`) in `ISSUES.md`, cutting binary sizes and FFI overhead across native and `wasm32`:

- **FFI & Memory Efficiency:**
  - Eliminated redundant JS `ArrayBuffer.slice()` double-copies (`toOwnedArrayBuffer()`), switched string/JSON FFI returns to direct `new CString(ptr, 0, len)` decoding with full 64-bit `bigint` pointers and reusable scratch slots, bulk-copied Arrow chunks without `.rechunk()`, made `export_binary_buffers()` single-pass, and lazily cached `DataFrame` height/schema metadata (`B1` 1.5M-row extraction: **32.4 ms**, **171 MB** isolated Peak RSS — 4.1× lower than `nodejs-polars.toRecords()`).
- **Leaner Spatial & Native CSR Graph Core:**
  - Upgraded `geo 0.29 → 0.34` (`default-features = false`, `earcut`, `i_overlay 9.3`) and `rstar 0.12 → 0.14` (zero-allocation `locate_in_envelope_intersecting_int`), and dropped `petgraph` (+ `indexmap`/`fixedbitset`) and standalone `earcutr` in favour of native flat-array Dijkstra & path-compressed Union-Find over `OnceLock<CachedCsrAdjacency>`.
  - Added zero-JSON `traceReachableEdgeIds()` and `connectedComponentIds()` (`Uint32Array`) to `@cosmkiwi/edge-spatial-wasm`, trimmed unused Polars dtypes (`dtype-full` → explicit dtypes) and `"cloud"` (-2.4–3.8 MB unpacked per platform), and added `wasm-opt -Oz` (**~441 KB** raw `.wasm` / **~363 KB** packaged, down 31% raw).
- **Correctness, SQL Hardening & Parquet Producer Controls:**
  - Fixed `collect({ engine: "in-memory" })` to invoke Polars' true `Engine::InMemory` path; hardened `policy: "restricted"` with native `SQLContext.with_file_reads(false).with_file_writes(false)` + quoted-path rejection; enabled `PIVOT`, `SEMI`/`ANTI` joins, and `RANK()`/`ROW_NUMBER()`.
  - Wired `compressionLevel` and added `rowGroupSize?: number` / `dataPageSize?: number` to `WriteParquetOptions` (`writeParquet()` and `sinkParquet()`).
  - Preserved original `edge_idx` order across `.graph.bin` round-trips (`CSR_FLAG_EDGE_IDS`), kept 1:1 DataFrame row alignment in `NetworkGraph.fromWkb()`, fixed closed-edge `connectedComponents()` and parallel-edge `shortestPath()`, and added native `Date`/`Datetime` support to `toColumnar()` and `withUnixDate()`.
- **Docs, AX & Release Tooling:**
  - Added task-oriented Markdown guides (`docs/*.md`, including **Inspecting Results** in `docs/tabular-and-sql.md` and the end-to-end `bun-polars` → R2 → `hyparquet` → `@cosmkiwi/edge-spatial-wasm` Cloudflare Worker recipe in `docs/edge-wasm.md`), AX-focused `llms.txt` (GitHub Pages + bundled in the npm package) + `llms-full.txt` (`bun run docs:llms`), repo-root `AGENTS.md`, tag-as-source-of-truth stamping in `.github/workflows/release.yml`, and `bun run verify:release` (`scripts/verify-release.ts`).

---

## `0.2.3` — Exploratory & AI-Native DX (Shipped)

Added zero-Rust-risk exploratory inspection, REPL formatting, uniform scalar access, and AST-generated API discovery while keeping `toColumnar()` as the bulk hot path:

- **JSON-Safe `df.toRows({ offset?, limit?, jsonSafe? })`:** Slices `offset`/`limit` in Rust before extracting columns and defaults to `jsonSafe: true` (`Int64`/`UInt64` → exact decimal strings, `Date`/`Datetime` → UTC ISO-8601, `NaN`/`±Infinity` → `null`, `Binary` → `<Binary N bytes>` preview) with `{ jsonSafe: false }` for raw `bigint` / owned `Uint8Array` copies.
- **Shared Polars-Style REPL Formatter (`format.ts`):** `df.toString(opts?)` (pure), `df.show(limit?, opts?)` (prints & returns `this`), and `Bun.inspect(df)` (`Symbol.for("nodejs.util.inspect.custom")`) slicing head/tail rows on demand with UTF-8 truncation and safe `DataFrame [disposed]` handling.
- **Uniform Scalar Access & Typed Extractors:** `col.get(i)` (O(1) Rust slice, negative indexing, strict null distinction, owned `Uint8Array` copies) plus `df.getStringView()`, `df.getBinaryView()`, and `df.getTypedArray()` with strict `TypeError` dtype validation.
- **AST-Generated Interactive `help()`:** `help(topic?, { format?: "text" | "json" })`, `df.help()`, and `lf.help()` returning versioned JSON metadata (`v1.0`, 82 items) generated directly from TypeScript/JSDoc via `bun run docs:llms` — works deterministically without loading the native binary.
- **Docs & CI:** Expanded **"Inspecting Results"** in `docs/tabular-and-sql.md`, added `README.md` Quickstart installation, synced `v0.2.2` benchmarks (`~441 KB` raw `.wasm`), and split CI change detection to skip cross-platform Rust builds on docs/script-only PRs.

---

## `0.2.4` — Data Profiling, Contracts & Out-of-Core Streaming (Shipped)

Expanded `@cosmkiwi/bun-polars` from a columnar SQL engine into a full data-quality, profiling, and out-of-core streaming runtime:

- **Deterministic Native Profiling & Lazy Previews (`df.profile()`, `df.describe()`, `lf.head()`, `lf.collectPreview()`, `lf.show()`):**
  - `df.profile(opts?)` returns a versioned `DataFrameProfile` (`schemaVersion: "1.0"`) separating `metadata` (`exact` vs. deterministic strided `sampled`), measured `stats` (`nullCount`, `nullPct`, `uniqueCount`, `uniquenessRatio`, finite `min`/`max`/`mean`/`std`, anomaly counts `nanCount`/`infCount`/`emptyStringCount`, exact null-aware Shannon entropy `entropyBits`/`entropyNorm`, deterministic tie-broken `topK`), and heuristic `advisory` (`suggestedRole`, `reasons[]`, `edgeHints[]` including `lon`/`lat` coordinate candidates). Skips `Binary` (WKB) value scans by default.
  - Added `df.describe()` (summary `DataFrame`), lazy `lf.head(n)`, bounded eager `lf.collectPreview({ limit })`, and `lf.show(limit)`.
- **SQL-Backed Data Contracts & Drift Detection (`df.validate()`, `diffProfile()`):**
  - `df.validate(contract)` separates structural, statistical, and tightly validated `policy: "restricted"` SQL row checks into a typed `ValidationReport` with per-check `failureCount` and JSON-safe `sampleRows`.
  - Pure-TS `diffProfile(baseline, current, tolerances)` (zero native dependency, default `"warn"` severity) detects schema changes, row-count swings, null/uniqueness drift, and configurable sentinel flooding.
- **Native Polars 2.2 `QueryParams` & SQL Dialect Coverage:**
  - Wired `SQLContext::execute_with_params()` (`QueryParams::Positional` / `QueryParams::Named`) supporting `?`, `$1`, `$name`, and `:name` with zero double-parsing in `trusted` mode while preserving fail-closed `sqlparser` AST + native file-access guards in `restricted` mode.
  - Added contract tests for `PIVOT`, `COPY (...) TO` (trusted vs. restricted), and time-series `DATE_TRUNC` + `INTERVAL` YoY queries.
- **Packed Columnar Ingestion, Expanded `withUnixDate()` & Out-of-Core Streaming:**
  - Added `PackedBinaryColumnInput` (`{ offsets: Uint32Array, data: Uint8Array, validity?, isUtf8? }`) to `DataFrame.fromColumns()` with strict offset, bounds, UTF-8, and 4 GB validation.
  - Expanded `withUnixDate()` with `"yyyymmdd_str"`, `"year_month_u16"`, `"year"`, and explicit `inputFormat` (`"auto" | "epoch" | "iso" | "yyyymmdd"`).
  - Added `LazyFrame.scanNdjson(path)`, `LazyFrame.sinkCsv(path, opts?)`, `LazyFrame.sinkNdjson(path)`, and true out-of-core `LazyFrame.iterBatches(opts?)` (`sink_batches` + 1-batch channel backpressure + immediate cancellation/disposal on `break` or error).

---

## `0.2.5` — Spatial Geometry Prep, Dominant Allocation & Fast Validation (Shipped)

Completed pure-Rust geometry preparation (`cosmkiwi-spatial-core` + `edge-spatial-wasm` + `bun-polars-ffi`, zero new Rust crates) and eliminated unnecessary cardinality work during `df.validate()`:

- **Fast `df.validate()` / `df.profile()` Cardinality Scoping:**
  - Added `cardinalityColumns?: readonly string[]` to `ProfileOptions`, a direct `non_null.n_unique()` fast path when `topK: 0`, and zero-copy `drop_nulls()` skip when `nullCount === 0`.
  - `df.validate()` automatically passes `{ topK: 0, cardinalityColumns: uniqueCols }` unless overridden, skipping `value_counts()` hash/sort tables on non-`unique` columns.
- **Spatial Geometry Prep & Dominant Allocation (Native + `wasm32`):**
  - `mode: "dominant"` on `df.allocateLineToPolygons()` (1:1 winning `poly_id` per input row with deterministic lexicographical tie-breaking) plus mixed `Point` / `MultiPoint` WKB support alongside `LineString` / `MultiLineString`.
  - `df.geometryBounds(geomCol)` (parallel WKB pass returning contiguous `minX, minY, maxX, maxY` `Float64Array`s) + `geometryBoundsWkb()` in `@cosmkiwi/edge-spatial-wasm`.
  - `df.simplify(geomCol, tolerance, { targetCol?, algorithm?: "rdp" | "vw", preserveTopology? })` + `simplifyWkb()` in `@cosmkiwi/edge-spatial-wasm`.
  - `df.polygonCentroids(geomCol, { mode?: "centroid" | "interior_point" })` (area-weighted centroids & guaranteed interior points) + `polygonCentroidWkb()` in `@cosmkiwi/edge-spatial-wasm`.
  - Optional `weightCol` / `lengthCol` on `NetworkGraph.fromEdges()` (defaults to unit weight `1.0` for hop-only / non-GIS entity graphs).

---

## `0.2.6` — Spatial Proximity Indexes & AX Observability (Shipped)

Completed the pure-Rust spatial proximity toolkit across native `bun:ffi` (`rayon`) and `@cosmkiwi/edge-spatial-wasm` (`wasm32`, zero new Rust crates), plus opt-in local AX call-trace logging and expanded regression benchmarks:

- **Shared Proximity & Cache Infrastructure (`proximity.rs`, `index-cache.ts`):**
  - Unified mtime-invalidated `ParquetIndexCache` across `SpatialIndex`, `PointIndex`, and `LineIndex`.
  - Separated CRS-aware distance and pruning kernels: exact Euclidean AABB lower bounds in `projected` mode, and mathematically conservative Haversine lower bounds (`cos(max(|lat_min|, |lat_max|))` + antimeridian split-envelope wrapping across `±180°`) in `geographic` mode.
- **Spatial Proximity Indexes (Native + `wasm32`):**
  - `PointIndex` (`fromCoords`, `fromWkb`, `fromParquetCached`, `nearest`, `withinTolerance`, `matchNearest`, `withinToleranceDf`) with deterministic tie-breaking and explicit `null` / `NaN` no-match sentinels.
  - `SpatialIndex.nearest()` / `matchNearest()` (`k=1` nearest-polygon lookup with exact exterior + interior-hole distance verification, plus `nearestJson()` in WASM).
  - `LineIndex` (`fromWkb`, `fromParquetCached`, `nearest`, `withinTolerance`, `matchNearest`, `withinToleranceDf`) with per-segment R-Tree leaves, multipart linear-referencing `fraction` (`0.0..=1.0`), zero-length line handling, per-line deduplication, and preserved `edge_idx` for decoupled demand-to-edge snapping into `NetworkGraph`.
- **Opt-In Local AX Call-Trace (`BUN_POLARS_TRACE`) & Benchmarks:**
  - Added off-by-default append-only JSONL tracing (`BUN_POLARS_TRACE=<path|1>`) recording `{ ts, sessionId, category, api, ok, durationMs, errorClass?, meta? }` (top-level calls only, zero data values).
  - Added `V1`/`V2` (`df.validate()` vs `df.profile()` on 6M `lineitem`) and `S4`/`W4` (`LineIndex` snapping) benchmark suites.

---

## `0.2.7` — Pure-Rust Regular-Grid Contours & Interpolation (Shipped)

Added zero-GDAL regular-grid raster primitives across `cosmkiwi-spatial-core`, `@cosmkiwi/edge-spatial-wasm` (`wasm32`, zero-JSON flat TypedArray returns), and `@cosmkiwi/bun-polars` (`bun:ffi`, WKB `DataFrame` output):

- **Bilinear Sampling & Frame Interpolation (`grid.rs`):** `sampleGridBilinear()` (antimeridian `±360°` longitude normalization, `NaN` corner masking, parallel batch sampling) and `lerpGridFrames()` for smooth timeline scrubbing.
- **Stitched Marching-Squares Isolines (`isolinesFromGrid`):** Asymptotic-decider saddle disambiguation, `NaN` cell masking, and exact `EdgeKey` topological polyline stitching emitting continuous chains and closed loops (`GridIsolines` in WASM; `DataFrame (level, geom_wkb)` in native).
- **Watertight Filled Contour Bands (`contoursFromGrid` / `contourPolygonsFromGrid`):** 4-triangle cell splitting + directed half-edge cancellation supporting open-ended `±Infinity` thresholds and interior holes (`GridContourPolygons` in WASM; `DataFrame (band_idx, min_value, max_value, geom_wkb)` compatible with `SpatialIndex`, `simplify()`, and `triangulatePolygons()` in native).

---

## `0.2.8` — Zero-`HashMap` Grid Contours & `Float32Array` WASM Buffers (Shipped)

Performance pass driven directly by 60 FPS Web Worker telemetry on real 0.25° synoptic weather grids:

- **Zero-`HashMap` `contour_polygons_from_grid()` (`grid.rs`):** Replaced per-band SipHash `HashMap` edge/coordinate maps with reusable flat `Vec` + `sort_unstable` adjacent opposite-edge cancellation and binary-search ring stitching.
- **Half-Size `Float32Array` WASM Vertex Transfer (`edge-spatial-wasm`):** Added `verticesF32` (`Float32Array`) getters to `GridIsolines` and `GridContourPolygons` (halving WASM→JS transfer size for Canvas2D/WebGL workers).
- **Docs:** Documented the `@cosmkiwi/edge-spatial-wasm/web` subpath for Bun tests and manual-init Web Workers in `docs/edge-wasm.md`.

---

## `0.3.0` — Zonal Grid Weights, GPU Contour Triangulation, GeoParquet 1.1.0 & Packaged Skill (Shipped)

- **Regular-Grid Zonal Aggregation (`gridPolygonWeights`):** Pure-Rust exact cell-box clipping against WKB polygons (full-cell containment fast path, `cos(lat)` geographic area weighting, per-polygon `{-360, 0, +360}` antimeridian wrapping, and `interior_point`/`centroid` sub-cell fallback) emitting sparse `(polygon_idx, cell_idx, area_weight)` tables across both native Bun (`rayon`) and `@cosmkiwi/edge-spatial-wasm`.
- **GPU-Ready Contour Triangulation (`GridContourPolygons.triangulate()`):** Hole-preserving `geo::TriangulateEarcut` triangulation in `@cosmkiwi/edge-spatial-wasm` returning `GridContourMesh` (`verticesF32`, globally vertex-offset `triangleIndices`, `bandIndexOffsets`) for single-buffer WebGL2/WebGPU `drawElements` rendering.
- **GeoParquet 1.1.0 `geo` Metadata:** Opt-in `WriteParquetOptions.geo` on `df.writeParquet()` (auto-computing `bbox` & `geometry_types` in parallel when omitted) and `lf.sinkParquet()`, distinguishing omitted OGC:CRS84 vs explicit `crs: null` vs PROJJSON, plus footer-only `readGeoParquetMeta(path)`.
- **Network & Snapping Hardening:** Enforced shared `MAX_GRAPH_NODES`, strict finite non-negative validation on edge lengths, custom shortest-path costs, and `snap_tolerance_m`, and replaced the legacy geographic snapping heuristic in `from_wkb_snapped()` with `proximity::search_envelopes()` (verified at high latitudes, poles, and `±180°`).
- **Oracle Verification & Packaged Agent DX:** Added independent conservation/fuzz oracle tests (`gridPolygonWeights`, `GridContourPolygons.triangulate()`, `allocateLineToPolygons`), standalone `crates/edge-spatial-wasm/README.md`, and a bundled `skills/bun-polars/SKILL.md` validated in CI via `bun run docs:verify-skill`.

---

## `0.3.1` — Production-Trust Patch: Flow Conservation, SQL Hardening, `.graph.bin` v1 & Linux `glibc 2.35` (Shipped)

- **Directed Flow Conservation & SCC Cycle Breaking (`NetworkGraph.accumulateFlow`):** Rejects undirected graphs and non-finite demands; replaces Kahn-only stopping in `CycleHandling::Break` with iterative Tarjan SCC + deterministic back-edge breaking so upstream demand entering cycles propagates cleanly into all downstream DAG branches with exact sink-total conservation.
- **SQL Restricted Policy Hardening:** Unquotes identifiers (`ObjectNamePart::as_ident()`) to block quoted/schema-qualified file functions (`"read_parquet"(...)`, `pl."read_csv"(...)`), allowlists `TableFactor::Table` strictly against `registered_tables ∪ active CTE aliases`, recursively allowlists `SetExpr::{Select, Query, SetOperation, Values}`, and tests directly against live `sql_execute_with_opts()`.
- **Formal `.graph.bin` (`CKGR` v1) Spec & Strict Parser:** Documented byte layout in `docs/graph-bin-spec.md`, tightened `from_csr_bytes()` to reject trailing bytes, unknown reserved `flags` bits, and non-monotonic `row_ptr`, and added a committed `golden-v1.graph.bin` fixture tested identically in native Bun and `@cosmkiwi/edge-spatial-wasm`.
- **Linux `glibc 2.35` Floor, View Bounds & Spatial Guardrails:** Lowered Linux release builds to `ubuntu-22.04` / `ubuntu-22.04-arm` (`objdump -T` `GLIBC_2.35` ceiling check, `"libc": ["glibc"]`, clear `dlopen()` diagnostic); hardened `BinaryView`/`StringView` with negative indexing and `RangeError` bounds checks; rejected WKB trailing bytes & non-finite coordinates and added `|lat| > 90°` / `|lon| > 360°` geographic guardrails (preserving `[0, 360)` longitudes).
- **Doc-Schema Parity:** Aligned `docs/spatial.md`, `docs/network-graphs.md`, and `docs/edge-wasm.md` with runtime output schemas and Dijkstra routing, locked by `doc-schema-parity.test.ts`.

---

## `0.3.x` — Distributed Execution, Cloud I/O & Extended Ecosystem (Next)

- **Cloud & Async Object-Store I/O (`s3://`, `gs://`, `az://`, `https://`):**
  - Wire Polars `cloud` / `aws` / `gcp` / `azure` / `http` features with typed `cloudOptions` (credentials, custom endpoints for Cloudflare R2 / MinIO, retry/timeout settings) and contract tests for parallel HTTP/S3 Parquet range reads.
- **Parquet Row-Group & Slice Sharding:**
  - Expose `slice` / row-group range options on `scanParquet()` to support horizontal sharding across Bun `Worker` threads or multi-node workers, exchanging partial aggregates via Arrow IPC (`toIpc()` / `readIpc()`).
- **Extended Spatial & Graph Capabilities:**
  - Cloud-native static catalog interop (GeoParquet + STAC JSON + column docs from `df.profile()` & `geometryBounds()`) and polygon-to-polygon spatial joins / overlay operations.
  - Local OpenStreetMap `.osm.pbf` reader (`readOsmPbf` / `scanOsmPbf` via pure-Rust `osmpbf`) producing Polars DataFrames of nodes and routable edges with WKB geometries that feed directly into `SpatialIndex` (`rstar`) and `NetworkGraph` (native CSR).
  - Tarjan's single-point-of-failure analysis (`bridges()` / `articulationPoints()`) directly over cached CSR adjacency (native + `wasm32`, zero extra dependencies) for identifying critical pipes, cables, and junctions.
  - Incremental graph mutation / dynamic edge-weight overlays without rebuilding the full CSR `.graph.bin`.
- **Browser / Client Web Worker Orchestration (`@cosmkiwi/edge-spatial-wasm` + `hyparquet`):**
  - Prototype dedicated Web Worker orchestration (offloading synchronous WASM spatial/graph calls and `hyparquet` Parquet range-reads with `Transferable` typed arrays for 60 FPS UIs without `SharedArrayBuffer`) in consumer applications first, then fold proven RPC/packing patterns back into an optional bundler-friendly helper or companion package.
- **Enterprise & Interop (`0.3.x+` → `1.0.0`):**
  - **Arrow C Data Interface Interop:** Zero-copy Arrow C Data Interface handoff with explicit ownership/lifetime contracts for interop with other native analytics libraries.
  - **Parquet Column Encryption:** Expose Polars `ParquetEncryptionProperties` / `ParquetDecryptionProperties` for column-level encryption of sensitive fields.
  - **`1.0.0` Stability Freeze:** Lock the public TypeScript API, C ABI stability policy, and `.graph.bin` (`CKGR`) binary format guarantees.

---

## Explicit Non-Goals

- **No C++ `PROJ` / `GDAL` on-the-fly CRS reprojection:** Keeping `cosmkiwi-spatial-core` 100% pure Rust with `crsMode: "geographic" | "projected"` avoids heavy C/C++ cross-compilation dependencies and keeps `@cosmkiwi/edge-spatial-wasm` compact (~808 KB raw `.wasm`). Reproject upstream when mixing coordinate systems.
- **No full Python Polars expression-builder AST parity:** SQL (`SQLContext`) + targeted native Rust scalar/spatial primitives remain the primary API surface rather than mirroring hundreds of expression-builder methods.
