<p align="center">
  <img src="https://raw.githubusercontent.com/CosmKiwi/bun-polars/main/assets/bun-polars-hero.jpg" alt="@cosmkiwi/bun-polars — Native Rust Polars SQL, Spatial R-Tree &amp; Graph Engine for Bun &amp; Edge" width="100%" />
</p>

# `@cosmkiwi/bun-polars`

[![CI](https://github.com/CosmKiwi/bun-polars/actions/workflows/ci.yml/badge.svg)](https://github.com/CosmKiwi/bun-polars/actions/workflows/ci.yml)
[![Polars Update Tracker](https://github.com/CosmKiwi/bun-polars/actions/workflows/polars-update.yml/badge.svg)](https://github.com/CosmKiwi/bun-polars/actions/workflows/polars-update.yml)
[![Rust Edition](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FCosmKiwi%2Fbun-polars%2Fmain%2FCargo.toml&query=%24.workspace.package.edition&label=Rust%20edition&logo=rust&color=orange)](./Cargo.toml)
[![Rust Polars](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FCosmKiwi%2Fbun-polars%2Fmain%2FCargo.toml&query=%24.workspace.dependencies.polars.tag&label=Rust%20Polars&logo=polars&color=24292e)](https://github.com/pola-rs/polars/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)

> [!WARNING]
> **Experimental / Early Preview (`0.x`):** APIs may change before `1.0`. This is an independent community project and is not affiliated with or endorsed by Polars BV or Bun/Oven.

A native **columnar analytics, geospatial allocation, and network computation engine** for TypeScript—powered by Rust, Polars (`py-2.2.0`), Apache Arrow, and a portable spatial core (`cosmkiwi-spatial-core`) compiling to both Bun (`bun:ffi`) and Edge/Browser runtimes (`wasm32`).

Run analytical SQL, process large geospatial datasets, apportion linear features across polygon boundaries, trace network connectivity, and extract packed `TypedArray` / binary buffers **without materializing millions of JavaScript row objects**.

## Documentation & Guides

- **Guides:** [Tabular & SQL](./docs/tabular-and-sql.md) · [Geospatial & Allocation](./docs/spatial.md) · [Network Graphs & CSR](./docs/network-graphs.md) · [Edge & Browser WASM](./docs/edge-wasm.md)
- **Design & Benchmarks:** [ARCHITECTURE.md](https://github.com/CosmKiwi/bun-polars/blob/main/ARCHITECTURE.md) · [ROADMAP.md](https://github.com/CosmKiwi/bun-polars/blob/main/ROADMAP.md) · [BENCHMARKS.md](https://github.com/CosmKiwi/bun-polars/blob/main/BENCHMARKS.md)
- **API Reference & LLM Docs:** [Docs Site (TypeDoc + Rustdoc)](https://cosmkiwi.github.io/bun-polars/) · [`llms.txt`](https://cosmkiwi.github.io/bun-polars/llms.txt) · [`llms-full.txt`](https://cosmkiwi.github.io/bun-polars/llms-full.txt) · [`AGENTS.md`](./AGENTS.md)

## Workspace Layout

- `crates/cosmkiwi-spatial-core`: Pure-Rust WKB/EWKB, `rstar` spatial indexing, non-destructive line-to-polygon allocation/clipping, `geo` (`earcut`) triangulation, and native CSR network connectivity (`parallel` feature for `rayon`, compiles cleanly to `wasm32-unknown-unknown`).
- `crates/bun-polars-ffi`: Thin `cdylib` glue crate (sole `polars` dependency, isolated behind `src/polars_compat.rs`) with `Arc<NativeResource>` generational handles (per-`DataFrame` `parking_lot::RwLock` and lock-free immutable reads) and `catch_unwind` panic boundaries.
- `crates/edge-spatial-wasm`: Single-threaded `wasm-bindgen` bindings for Cloudflare Workers (R2 range reads) and browser runtimes (`@cosmkiwi/edge-spatial-wasm`).
- `packages/bun-polars`: TypeScript API (`@cosmkiwi/bun-polars`) with deterministic `[Symbol.dispose]()` (`using`) cleanup.

## Quickstart (Bun)

### Installation

Prebuilt native binaries are automatically installed for `linux-x64`, `linux-arm64`, `darwin-arm64`, `darwin-x64`, and `win32-x64` (no Rust toolchain required; requires **Bun >= 1.2**):

```bash
bun add @cosmkiwi/bun-polars

# Optional: single-threaded WebAssembly spatial & CSR graph core for Cloudflare Workers / browsers
bun add @cosmkiwi/edge-spatial-wasm
```

### Usage

```ts
import { DataFrame, LazyFrame } from "@cosmkiwi/bun-polars";

// Lazy Parquet scan -> Polars SQL -> streaming collect with deterministic disposal
{
  using raw = LazyFrame.scanParquet("assets.parquet");
  using filtered = raw.sql(
    `SELECT id, length_m FROM self WHERE status = 'ACTIVE'`,
  );
  using df = filtered.collect();

  // Bulk columnar TypedArray extraction (single memcpy, zero row-object materialization)
  const { data, validity } = df.getColumn("length_m").toTypedArray();
  console.log(df.height, data.length, validity?.length);
}

// Multi-table standalone SQL (no separate SQLContext class needed)
{
  using orders = LazyFrame.scanParquet("orders.parquet");
  using customers = LazyFrame.scanParquet("customers.parquet");
  LazyFrame.sql(
    `SELECT o.id, c.region, o.total FROM orders o JOIN customers c ON o.cust_id = c.id`,
    { orders, customers },
  ).sinkParquet("out/joined.parquet", { compression: "zstd" });
}
```

_(TypeScript note: if your `tsconfig.json` defines a custom `"lib"` array, include `"ESNext.Disposable"` so `using` typechecks cleanly.)_

> [!NOTE]
> **Polars 2.x defaults (`py-2.2.0`):** Polars 2.x runs supported lazy `collect()` and SQL queries on the streaming engine (with partitioned group-bys, spilling joins, and automatic spill-to-disk on lazy scans) by default—pass `collect({ engine: "in-memory" })` to opt out (recommended for tiny, latency-sensitive queries where streaming setup adds ~250 µs/query), and inspect `lf.explain()` to verify pushdowns and plan behavior. For memory-constrained hosts or Docker/Kubernetes containers, prefer `LazyFrame.sinkParquet()` over `collect()` for large outputs, set `POLARS_OOC_MEMORY_BUDGET_MB` explicitly below the container/host limit, point `POLARS_TEMP_DIR` to a disk-backed volume (not RAM-backed `tmpfs`), optionally lower `POLARS_MAX_THREADS`, and set `MIMALLOC_PURGE_DELAY=0` on long-lived servers to return freed Rust heap pages promptly. Because streaming `JOIN`, `GROUP BY`, and `ORDER BY` ties do not guarantee input row order across threads, add an explicit `ORDER BY` including a unique/tie-breaker column (e.g. `id` or `lon, lat`) when deterministic output is required, and pass typed integer arrays (`Int32Array` / `Uint32Array` / `BigInt64Array`) to `DataFrame.fromColumns()` for integer ID columns.
>
> **Security:** By default (`policy: "trusted"`), `LazyFrame.sql()` / `DataFrame.sql()` execute Polars `SQLContext` with file-reading table functions (`read_parquet`, `read_csv`, `read_ndjson`, `read_ipc`) enabled. For user- or LLM-generated queries, pass `{ policy: "restricted", params }` to enforce the fail-closed `sqlparser` AST policy (blocking file-reading table functions, `COPY`, DDL/DML, and stacked queries) and safe `$1` / `$name` AST bind parameters—and continue enforcing OS/container-level isolation for untrusted workloads.
>
> **Vite / SSR on Bun:** When using `@cosmkiwi/bun-polars` inside Vite/SvelteKit servers on Bun, run with `bun --bun vite dev`, add `"@cosmkiwi/bun-polars"` to `ssr.external` in `vite.config.ts`, and offload multi-second queries to a Bun `Worker` so synchronous `bun:ffi` calls do not block the HTTP event loop.

## When to Use (and When Not To)

`@cosmkiwi/bun-polars` is designed as a **columnar analytics, geospatial allocation, and network computation runtime for Bun and Edge TypeScript**—keeping data in Rust/Arrow buffers through SQL, spatial indexing, and graph traversal, then exporting bulk `TypedArray` / packed binary buffers straight to your TypeScript application or binary packer.

**Strongest fit:**
- **Bun ETL & binary packers:** Reading Parquet/CSV/NDJSON/Arrow IPC, transforming via Polars SQL, and extracting `toTypedArray()` / `toBinaryBuffers()` without materializing millions of JS row objects.
- **Geospatial & network pipelines:** Point-in-polygon (`rstar`), non-destructive line-to-polygon allocation/clipping (`geo`), polygon triangulation (`geo` / `earcut`), and directed/undirected graph tracing, flow accumulation, and shortest-path routing (native CSR + `.graph.bin`).
- **Edge & browser spatial/graph queries:** Running the same pure-Rust spatial/network core in Cloudflare Workers or browsers via `@cosmkiwi/edge-spatial-wasm` (~740 KB raw `.wasm`, single-threaded, zero `SharedArrayBuffer` / COOP-COEP requirement).

**When another local/edge tool is a better fit:**

| Tool | Reach for it instead when… |
| :--- | :--- |
| **DuckDB (`@duckdb/node-api` / `duckdb-wasm`)** | You need **browser-side SQL analytics** (Polars tabular execution is native-only), rely heavily on DuckDB-specific SQL/extensions (`QUALIFY`, `zipfs`, `ST_Transform` CRS reprojection), or need DuckDB's mature low-RAM buffer manager for complex multi-table SQL ETL. |
| **SQLite (`bun:sqlite` / `sqlite-wasm`)** | Your workload is transactional OLTP, frequent row-level updates, key/point lookups, or FTS5 full-text search over small-to-medium local/client datasets. |
| **Python Polars** | You are working in Python notebooks / ML workflows (`scikit-learn`, PyTorch, PyArrow) or rely on Polars' full Python expression-builder API. |
| **`nodejs-polars`** | You are running on **Node.js** (not Bun) and need an N-API DataFrame binding with expression-builder chaining rather than Polars SQL. |

## Benchmarks (TPC-H SF1, WKB Spatial & Edge WASM)

<!-- BENCHMARKS:START -->
Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `45dd690`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.6` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.6` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **22.8 ms** | 39.3 ms | 22.5 ms | 28.9 ms |
| **Q2: High-Card GroupBy (200k keys)** | **147.3 ms** | 161.8 ms | 126.6 ms | 107.2 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **60.1 ms** · 476 MB isolated peak RSS | 168.1 ms | 151.5 ms · 459 MB isolated peak RSS | 70.6 ms · 397 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **129.4 ms** · 450 MB isolated peak RSS | 319.4 ms | 126.5 ms | 185.8 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **30.6 ms** · 185 MB isolated peak RSS | 186.4 ms (`toArray`) / 3942.7 ms (`toRecords`, 715 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **11.2 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **13.7 ms** (`rstar`) · 84 MB isolated peak RSS | 48.5 ms (JS ray-cast) | — | 202.3 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **36.8 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **22.3 ms** (`CSR`) | 8.3 ms (JS BFS only) | — | — |
| **S4: LineIndex Snap (50k × 50k lines)** | **215.0 ms** (`rstar`) | — | — | — |
| **V1: Validate 6M lineitem (5 cols)** | **258.9 ms** | — | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~740 KB raw `.wasm`):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.4** | 1.6 | 7.0 |
| **W2: Network Trace (100k edges)** | **21.7** | 22.9 | 35.5 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **8.3** | 9.2 | 13.4 |
| **W4: LineIndex Snap (10k × 10k lines)** | **87.8** | 90.4 | 98.6 |

See [BENCHMARKS.md](https://github.com/CosmKiwi/bun-polars/blob/main/BENCHMARKS.md) for the full programmatically generated report (`median`, `mean`, `min`, `p95`, `max`, `cold`, `B3` dispatch microbenchmark, and isolated per-process Peak RSS breakdown), verified against [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via `bun run benchmarks:verify-report`.
<!-- BENCHMARKS:END -->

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

## Inspirations & References

- **Core Foundations:** Built on [Polars](https://pola.rs/) (Arrow-native SQL & streaming engine), [Bun](https://bun.sh/) (`bun:ffi`), and the Rust geospatial ecosystem ([`geo`](https://github.com/georust/geo), [`rstar`](https://github.com/georust/rstar), and [`mimalloc`](https://github.com/microsoft/mimalloc)).
- **Polars 2.x Streaming & Spilling:** Khuyen Tran ([CodeCut](https://codecut.ai/)) — practical benchmarks on Polars 2.x streaming defaults, partitioned group-bys, spilling joins, and DuckDB vs. Polars memory trade-offs.
- **Production Embedded TypeScript Analytics:** Barry Jones (Violet Labs, _Ducks in a Row_) — production container lessons on allocator RSS retention, isolated spill directories, and safe SQL sandboxing for multi-tenant dashboards and AI agents.
- **Future Geospatial & Distributed Directions:** Geoff Boeing ([OSMnx](https://osmnx.readthedocs.io/)) for local `.osm.pbf` road/network graph extraction and Hardcharger for Parquet row-group sharding patterns (see [ROADMAP.md](https://github.com/CosmKiwi/bun-polars/blob/main/ROADMAP.md)).

## License

MIT
