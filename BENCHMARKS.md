<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.6` (commit `45dd690`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.6` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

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

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.5** | 22.6 | 21.6 | 23.9 | 23.9 | 48.4 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **22.8** | 22.9 | 21.1 | 25.0 | 25.0 | 77.2 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **28.9** | 28.9 | 27.5 | 30.0 | 30.0 | 43.6 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **39.3** | 39.1 | 37.2 | 41.6 | 41.6 | 68.6 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **107.2** | 107.2 | 104.8 | 110.3 | 110.3 | 112.4 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **126.6** | 127.5 | 123.4 | 132.8 | 132.8 | 147.2 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **147.3** | 150.8 | 131.7 | 184.5 | 184.5 | 247.0 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **161.8** | 166.6 | 159.2 | 185.5 | 185.5 | 170.3 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **60.1** | 60.3 | 58.7 | 62.1 | 62.1 | 82.2 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **70.6** | 70.7 | 67.1 | 75.0 | 75.0 | 77.0 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **151.5** | 150.9 | 145.0 | 154.4 | 154.4 | 168.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **168.1** | 168.9 | 161.2 | 193.9 | 193.9 | 207.7 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **126.5** | 133.9 | 122.8 | 204.5 | 204.5 | 171.1 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **129.4** | 137.6 | 125.0 | 209.0 | 209.0 | 195.3 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **185.8** | 186.4 | 179.7 | 193.9 | 193.9 | 195.5 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **319.4** | 321.4 | 317.7 | 336.3 | 336.3 | 312.0 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **30.6** | 31.5 | 28.3 | 35.9 | 35.9 | 57.2 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **186.4** | 188.1 | 178.7 | 203.2 | 203.2 | 198.6 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **3942.7** | 3942.7 | 3942.7 | 3942.7 | 3942.7 | 3942.7 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **11.2** | 13.0 | 10.6 | 27.2 | 27.2 | 22.8 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **101.0** | 102.3 | 97.1 | 113.4 | 113.4 | 112.9 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **254.2** | 256.6 | 251.8 | 267.2 | 267.2 | 263.3 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **13.7** | 14.3 | 13.6 | 16.7 | 16.7 | 20.2 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **48.5** | 48.6 | 47.9 | 49.5 | 49.5 | 58.1 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **202.3** | 203.5 | 202.3 | 204.7 | 204.7 | 206.2 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **36.8** | 38.1 | 36.2 | 44.5 | 44.5 | 38.0 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **8.3** | 8.5 | 5.0 | 11.9 | 11.9 | 17.1 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust CSR) | **22.3** | 23.2 | 21.2 | 28.9 | 28.9 | 29.8 | 97,861 | PASS |
| S4: LineIndex Snap (50k x 50k lines) | bun-polars (Rust rstar) | **215.0** | 218.0 | 213.8 | 231.3 | 231.3 | 225.3 | 49,978 | PASS |

## 4b. Data Validation & Profiling (`V1`–`V2`, 6M rows)

Measures in-memory `df.validate()` (structural + numeric bounds + `allowedValues`, exercising the `topK: 0` fast path) and full single-pass `df.profile()` over 6M rows × 5 columns of TPC-H `lineitem`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| V1: Validate 6M lineitem (structural + bounds) | bun-polars (validate) | **258.9** | 259.2 | 256.8 | 261.2 | 261.2 | 261.1 | 6,001,215 | PASS |
| V2: Profile 6M lineitem (full stats + topK) | bun-polars (profile) | **796.1** | 798.0 | 771.4 | 821.9 | 821.9 | 834.5 | 6,001,215 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~740 KB raw `.wasm`, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.4** | 1.5 | 1.4 | 1.6 | 1.6 | 7.0 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.7** | 21.8 | 20.9 | 22.9 | 22.9 | 35.5 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **8.3** | 8.5 | 8.2 | 9.2 | 9.2 | 13.4 | 50,000 | PASS |
| W4: WASM LineIndex Snap (10k x 10k) | edge-spatial-wasm | **87.8** | 88.2 | 87.7 | 90.4 | 90.4 | 98.6 | 10,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 185.5 | **476** | 1 | 475 |
| Q3: 3-Way Join + GroupBy | python-polars | 216.5 | **459** | 0 | 459 |
| Q3: 3-Way Join + GroupBy | duckdb | 182.9 | **397** | 0 | 397 |
| Q4: Filter -> Zstd Sink | bun-polars | 278.4 | **450** | 1 | 448 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 69.9 | **185** | 18 | 167 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 754.0 | **715** | 48 | 667 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 21.7 | **84** | 1 | 83 |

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
