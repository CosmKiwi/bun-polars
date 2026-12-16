<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.1` (commit `a9661bc`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.1` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `a9661bc`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.1` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.1` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **22.0 ms** | 40.4 ms | 22.3 ms | 29.4 ms |
| **Q2: High-Card GroupBy (200k keys)** | **134.5 ms** | 162.2 ms | 128.6 ms | 109.3 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **58.5 ms** · 470 MB isolated peak RSS | 166.6 ms | 150.0 ms · 484 MB isolated peak RSS | 69.7 ms · 407 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **128.7 ms** · 469 MB isolated peak RSS | 322.6 ms | 124.7 ms | 181.6 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **31.3 ms** · 169 MB isolated peak RSS | 192.8 ms (`toArray`) / 3203.8 ms (`toRecords`, 715 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **13.1 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **15.4 ms** (`rstar`) · 81 MB isolated peak RSS | 47.0 ms (JS ray-cast) | — | 197.0 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **37.3 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **23.2 ms** (`petgraph`) | 7.0 ms (JS BFS only) | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~657 KB raw / ~369 KB packaged):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.3** | 1.4 | 5.3 |
| **W2: Network Trace (100k edges)** | **21.8** | 23.2 | 33.7 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **10.3** | 10.7 | 14.5 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **22.0** | 22.2 | 20.6 | 24.3 | 24.3 | 76.9 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.3** | 22.8 | 21.2 | 24.8 | 24.8 | 44.9 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **29.4** | 29.6 | 28.8 | 31.2 | 31.2 | 46.2 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **40.4** | 40.1 | 37.9 | 41.5 | 41.5 | 70.9 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **109.3** | 109.7 | 105.9 | 118.1 | 118.1 | 125.3 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **128.6** | 129.2 | 123.2 | 139.9 | 139.9 | 148.9 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **134.5** | 140.9 | 126.3 | 173.5 | 173.5 | 197.5 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **162.2** | 165.9 | 154.1 | 198.9 | 198.9 | 173.1 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **58.5** | 58.4 | 56.3 | 60.6 | 60.6 | 80.4 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **69.7** | 70.8 | 68.2 | 74.6 | 74.6 | 68.7 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **150.0** | 150.6 | 145.3 | 156.1 | 156.1 | 186.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **166.6** | 169.8 | 163.0 | 185.0 | 185.0 | 202.6 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **124.7** | 128.0 | 123.6 | 150.8 | 150.8 | 169.4 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **128.7** | 130.2 | 123.4 | 148.5 | 148.5 | 194.7 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **181.6** | 183.1 | 175.5 | 190.8 | 190.8 | 193.1 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **322.6** | 322.8 | 317.1 | 329.5 | 329.5 | 313.9 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **31.3** | 32.2 | 29.0 | 39.0 | 39.0 | 59.1 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **192.8** | 220.2 | 179.3 | 315.3 | 315.3 | 215.0 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **3203.8** | 3203.8 | 3203.8 | 3203.8 | 3203.8 | 3203.8 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **13.1** | 13.3 | 12.8 | 14.7 | 14.7 | 21.6 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **101.1** | 101.2 | 95.9 | 109.8 | 109.8 | 109.9 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **260.1** | 261.2 | 255.1 | 274.2 | 274.2 | 265.3 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust petgraph)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **15.4** | 15.8 | 14.9 | 17.4 | 17.4 | 22.0 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **47.0** | 47.0 | 46.6 | 47.4 | 47.4 | 53.5 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **197.0** | 198.1 | 197.0 | 199.2 | 199.2 | 202.7 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **37.3** | 37.9 | 36.6 | 41.2 | 41.2 | 45.1 | 70,586 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **7.0** | 6.6 | 5.3 | 8.3 | 8.3 | 15.4 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust petgraph) | **23.2** | 25.6 | 22.6 | 32.2 | 32.2 | 33.6 | 97,861 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~657 KB raw `.wasm` / ~369 KB packaged npm artifact, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.3** | 1.3 | 1.3 | 1.4 | 1.4 | 5.3 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.8** | 21.9 | 21.3 | 23.2 | 23.2 | 33.7 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **10.3** | 10.4 | 10.2 | 10.7 | 10.7 | 14.5 | 50,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 184.1 | **470** | 1 | 468 |
| Q3: 3-Way Join + GroupBy | python-polars | 223.7 | **484** | 0 | 484 |
| Q3: 3-Way Join + GroupBy | duckdb | 185.1 | **407** | 0 | 407 |
| Q4: Filter -> Zstd Sink | bun-polars | 222.8 | **469** | 1 | 467 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 63.0 | **169** | 30 | 140 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 755.6 | **715** | 48 | 668 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 22.3 | **81** | 1 | 79 |

---

## Reproducing

```bash
# 1. Generate TPC-H SF1 + WKB spatial/network datasets
uv run --project benchmarks python benchmarks/generate-data.py

# 2. Build native release binary
cargo build --release -p bun-polars-ffi

# 3. Run all timing + isolated memory suites and regenerate BENCHMARKS.md
BENCH_RUNS=10 bun benchmarks/run.ts

# 4. Verify BENCHMARKS.md matches benchmarks/results/latest.json (zero drift)
bun run benchmarks:verify-report
```
