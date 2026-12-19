<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.8` (commit `0bd19e9`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.8` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `0bd19e9`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.8` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.8` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **22.6 ms** | 39.5 ms | 22.5 ms | 29.5 ms |
| **Q2: High-Card GroupBy (200k keys)** | **137.5 ms** | 156.5 ms | 134.5 ms | 108.3 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **59.6 ms** · 441 MB isolated peak RSS | 166.0 ms | 153.8 ms · 494 MB isolated peak RSS | 69.5 ms · 399 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **130.3 ms** · 448 MB isolated peak RSS | 325.5 ms | 126.4 ms | 177.9 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **31.1 ms** · 184 MB isolated peak RSS | 186.8 ms (`toArray`) / 5786.8 ms (`toRecords`, 712 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **11.6 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **14.0 ms** (`rstar`) · 87 MB isolated peak RSS | 49.6 ms (JS ray-cast) | — | 198.7 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **37.0 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **22.6 ms** (`CSR`) | 9.0 ms (JS BFS only) | — | — |
| **S4: LineIndex Snap (50k × 50k lines)** | **219.2 ms** (`rstar`) | — | — | — |
| **V1: Validate 6M lineitem (5 cols)** | **262.2 ms** | — | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~784 KB raw `.wasm`):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.5** | 1.6 | 6.7 |
| **W2: Network Trace (100k edges)** | **21.5** | 23.4 | 34.9 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **8.3** | 8.8 | 12.3 |
| **W4: LineIndex Snap (10k × 10k lines)** | **88.4** | 90.1 | 99.1 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.5** | 22.9 | 22.0 | 24.6 | 24.6 | 51.0 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **22.6** | 22.8 | 21.7 | 24.7 | 24.7 | 77.9 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **29.5** | 29.6 | 27.9 | 31.7 | 31.7 | 48.7 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **39.5** | 39.5 | 36.8 | 42.4 | 42.4 | 70.1 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **108.3** | 107.9 | 104.7 | 110.0 | 110.0 | 124.1 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **134.5** | 134.3 | 125.5 | 144.5 | 144.5 | 153.0 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **137.5** | 146.8 | 128.9 | 182.8 | 182.8 | 251.0 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **156.5** | 158.2 | 152.5 | 168.8 | 168.8 | 188.1 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **59.6** | 60.0 | 57.5 | 63.0 | 63.0 | 79.0 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **69.5** | 71.3 | 68.3 | 77.9 | 77.9 | 76.6 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **153.8** | 155.5 | 147.6 | 167.3 | 167.3 | 201.0 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **166.0** | 169.4 | 163.2 | 195.8 | 195.8 | 212.0 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **126.4** | 126.7 | 124.7 | 128.9 | 128.9 | 176.8 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **130.3** | 132.3 | 127.6 | 144.8 | 144.8 | 207.2 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **177.9** | 179.3 | 174.3 | 185.0 | 185.0 | 188.1 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **325.5** | 326.7 | 319.7 | 336.7 | 336.7 | 320.7 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **31.1** | 32.0 | 28.7 | 36.4 | 36.4 | 56.2 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **186.8** | 189.6 | 181.5 | 202.8 | 202.8 | 255.3 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **5786.8** | 5786.8 | 5786.8 | 5786.8 | 5786.8 | 5786.8 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **11.6** | 13.2 | 11.2 | 21.2 | 21.2 | 21.6 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **102.7** | 104.9 | 98.6 | 113.9 | 113.9 | 115.6 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **256.1** | 256.6 | 251.4 | 266.4 | 266.4 | 261.6 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **14.0** | 14.2 | 13.4 | 14.9 | 14.9 | 21.9 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **49.6** | 49.7 | 48.5 | 51.5 | 51.5 | 56.5 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **198.7** | 202.7 | 198.7 | 206.7 | 206.7 | 199.5 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **37.0** | 38.0 | 36.6 | 42.8 | 42.8 | 40.9 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **9.0** | 9.4 | 5.0 | 11.7 | 11.7 | 17.8 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust CSR) | **22.6** | 23.7 | 21.3 | 30.3 | 30.3 | 28.6 | 97,861 | PASS |
| S4: LineIndex Snap (50k x 50k lines) | bun-polars (Rust rstar) | **219.2** | 222.3 | 216.8 | 235.5 | 235.5 | 225.4 | 49,978 | PASS |

## 4b. Data Validation & Profiling (`V1`–`V2`, 6M rows)

Measures in-memory `df.validate()` (structural + numeric bounds + `allowedValues`, exercising the `topK: 0` fast path) and full single-pass `df.profile()` over 6M rows × 5 columns of TPC-H `lineitem`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| V1: Validate 6M lineitem (structural + bounds) | bun-polars (validate) | **262.2** | 262.7 | 261.1 | 265.6 | 265.6 | 263.9 | 6,001,215 | PASS |
| V2: Profile 6M lineitem (full stats + topK) | bun-polars (profile) | **809.3** | 807.1 | 779.6 | 835.2 | 835.2 | 838.5 | 6,001,215 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~784 KB raw `.wasm`, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.5** | 1.5 | 1.4 | 1.6 | 1.6 | 6.7 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.5** | 21.6 | 20.2 | 23.4 | 23.4 | 34.9 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **8.3** | 8.3 | 8.1 | 8.8 | 8.8 | 12.3 | 50,000 | PASS |
| W4: WASM LineIndex Snap (10k x 10k) | edge-spatial-wasm | **88.4** | 88.7 | 88.1 | 90.1 | 90.1 | 99.1 | 10,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 179.3 | **441** | 1 | 439 |
| Q3: 3-Way Join + GroupBy | python-polars | 258.8 | **494** | 0 | 494 |
| Q3: 3-Way Join + GroupBy | duckdb | 185.7 | **399** | 0 | 399 |
| Q4: Filter -> Zstd Sink | bun-polars | 244.8 | **448** | 1 | 446 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 66.4 | **184** | 30 | 155 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 761.4 | **712** | 48 | 664 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 21.6 | **87** | 1 | 86 |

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
