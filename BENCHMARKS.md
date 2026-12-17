<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.3` (commit `c72fc0f`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.3` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `c72fc0f`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.3` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.3` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **22.8 ms** | 39.7 ms | 22.8 ms | 28.6 ms |
| **Q2: High-Card GroupBy (200k keys)** | **131.5 ms** | 163.4 ms | 130.8 ms | 106.8 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **60.1 ms** · 476 MB isolated peak RSS | 168.7 ms | 150.8 ms · 465 MB isolated peak RSS | 71.1 ms · 399 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **131.8 ms** · 431 MB isolated peak RSS | 320.5 ms | 126.1 ms | 181.9 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **31.8 ms** · 171 MB isolated peak RSS | 187.1 ms (`toArray`) / 1651.5 ms (`toRecords`, 710 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **12.3 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **14.2 ms** (`rstar`) · 86 MB isolated peak RSS | 49.9 ms (JS ray-cast) | — | 204.1 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **35.8 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **22.9 ms** (`CSR`) | 5.1 ms (JS BFS only) | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~441 KB raw / ~363 KB packaged):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.4** | 1.6 | 6.2 |
| **W2: Network Trace (100k edges)** | **21.9** | 22.0 | 33.1 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **8.1** | 8.4 | 14.6 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **22.8** | 23.1 | 21.7 | 25.9 | 25.9 | 90.4 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.8** | 22.8 | 21.8 | 24.2 | 24.2 | 47.3 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **28.6** | 29.2 | 28.2 | 31.0 | 31.0 | 44.5 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **39.7** | 40.0 | 37.3 | 42.3 | 42.3 | 72.7 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **106.8** | 107.0 | 104.0 | 109.8 | 109.8 | 123.1 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **130.8** | 134.4 | 125.4 | 149.4 | 149.4 | 144.4 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **131.5** | 133.8 | 128.1 | 141.7 | 141.7 | 196.9 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **163.4** | 167.9 | 158.7 | 204.7 | 204.7 | 178.1 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **60.1** | 60.3 | 57.2 | 62.4 | 62.4 | 88.3 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **71.1** | 71.5 | 67.2 | 75.3 | 75.3 | 84.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **150.8** | 152.6 | 146.9 | 162.1 | 162.1 | 176.0 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **168.7** | 174.9 | 163.5 | 197.8 | 197.8 | 199.5 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **126.1** | 133.7 | 121.0 | 205.0 | 205.0 | 170.6 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **131.8** | 139.6 | 124.7 | 208.8 | 208.8 | 192.2 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **181.9** | 182.3 | 173.7 | 193.8 | 193.8 | 190.2 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **320.5** | 322.4 | 315.6 | 340.9 | 340.9 | 313.2 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **31.8** | 32.3 | 28.9 | 37.9 | 37.9 | 57.0 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **187.1** | 189.7 | 178.7 | 203.9 | 203.9 | 257.2 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **1651.5** | 1651.5 | 1651.5 | 1651.5 | 1651.5 | 1651.5 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **12.3** | 16.1 | 10.9 | 45.1 | 45.1 | 19.4 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **101.6** | 100.9 | 94.8 | 104.8 | 104.8 | 110.6 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **254.9** | 256.3 | 251.4 | 264.3 | 264.3 | 261.2 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **14.2** | 14.4 | 13.8 | 15.2 | 15.2 | 20.7 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **49.9** | 50.0 | 49.5 | 50.3 | 50.3 | 56.0 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **204.1** | 204.6 | 204.1 | 205.0 | 205.0 | 203.6 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **35.8** | 36.5 | 35.6 | 39.7 | 39.7 | 41.5 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **5.1** | 6.1 | 4.8 | 9.8 | 9.8 | 16.2 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust CSR) | **22.9** | 23.2 | 21.2 | 25.4 | 25.4 | 28.8 | 97,861 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~441 KB raw `.wasm` / ~363 KB packaged npm artifact, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.4** | 1.5 | 1.4 | 1.6 | 1.6 | 6.2 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.9** | 21.7 | 20.7 | 22.0 | 22.0 | 33.1 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **8.1** | 8.2 | 8.1 | 8.4 | 8.4 | 14.6 | 50,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 176.5 | **476** | 1 | 474 |
| Q3: 3-Way Join + GroupBy | python-polars | 221.0 | **465** | 0 | 465 |
| Q3: 3-Way Join + GroupBy | duckdb | 185.8 | **399** | 0 | 399 |
| Q4: Filter -> Zstd Sink | bun-polars | 258.6 | **431** | 1 | 429 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 64.0 | **171** | 30 | 141 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 760.6 | **710** | 48 | 663 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 23.8 | **86** | 1 | 84 |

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
