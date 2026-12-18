<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.5` (commit `9712a56`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.5` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `9712a56`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.5` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.5` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **22.7 ms** | 40.5 ms | 22.3 ms | 28.9 ms |
| **Q2: High-Card GroupBy (200k keys)** | **136.5 ms** | 162.3 ms | 130.9 ms | 109.3 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **60.1 ms** · 460 MB isolated peak RSS | 164.2 ms | 151.4 ms · 470 MB isolated peak RSS | 71.1 ms · 400 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **129.0 ms** · 440 MB isolated peak RSS | 327.5 ms | 125.5 ms | 179.1 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **34.0 ms** · 174 MB isolated peak RSS | 183.4 ms (`toArray`) / 1633.9 ms (`toRecords`, 714 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **13.2 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **13.9 ms** (`rstar`) · 86 MB isolated peak RSS | 45.7 ms (JS ray-cast) | — | 202.1 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **36.8 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **22.6 ms** (`CSR`) | 8.8 ms (JS BFS only) | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~640 KB raw `.wasm`):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.4** | 1.7 | 8.3 |
| **W2: Network Trace (100k edges)** | **21.8** | 23.0 | 34.8 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **8.3** | 8.4 | 12.8 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.3** | 22.6 | 21.3 | 24.6 | 24.6 | 48.6 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **22.7** | 22.9 | 21.7 | 24.8 | 24.8 | 82.7 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **28.9** | 29.3 | 28.5 | 31.0 | 31.0 | 39.8 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **40.5** | 40.3 | 35.7 | 43.5 | 43.5 | 71.4 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **109.3** | 112.3 | 107.0 | 122.5 | 122.5 | 120.4 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **130.9** | 130.8 | 127.1 | 135.5 | 135.5 | 153.0 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **136.5** | 138.4 | 130.0 | 158.5 | 158.5 | 220.4 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **162.3** | 163.1 | 156.2 | 168.9 | 168.9 | 182.7 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **60.1** | 60.3 | 57.5 | 62.9 | 62.9 | 74.7 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **71.1** | 73.7 | 66.8 | 101.9 | 101.9 | 78.2 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **151.4** | 154.9 | 147.6 | 170.3 | 170.3 | 204.2 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **164.2** | 164.9 | 161.0 | 169.3 | 169.3 | 200.8 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **125.5** | 133.7 | 119.7 | 206.8 | 206.8 | 248.4 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **129.0** | 132.1 | 125.9 | 147.9 | 147.9 | 190.5 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **179.1** | 179.5 | 170.3 | 186.2 | 186.2 | 190.5 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **327.5** | 328.1 | 322.1 | 332.7 | 332.7 | 316.5 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **34.0** | 34.2 | 28.1 | 39.6 | 39.6 | 56.0 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **183.4** | 183.9 | 179.8 | 189.2 | 189.2 | 211.1 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **1633.9** | 1633.9 | 1633.9 | 1633.9 | 1633.9 | 1633.9 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **13.2** | 16.1 | 10.8 | 43.9 | 43.9 | 19.2 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **104.7** | 105.6 | 101.6 | 111.5 | 111.5 | 116.3 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **254.9** | 255.1 | 252.1 | 261.1 | 261.1 | 262.3 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **13.9** | 14.1 | 13.4 | 14.7 | 14.7 | 19.3 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **45.7** | 46.3 | 45.5 | 48.2 | 48.2 | 53.5 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **202.1** | 203.6 | 202.1 | 205.1 | 205.1 | 202.5 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **36.8** | 37.5 | 36.2 | 40.0 | 40.0 | 38.5 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **8.8** | 8.9 | 5.2 | 11.4 | 11.4 | 17.4 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust CSR) | **22.6** | 24.0 | 21.7 | 28.2 | 28.2 | 26.5 | 97,861 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~640 KB raw `.wasm`, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.4** | 1.5 | 1.4 | 1.7 | 1.7 | 8.3 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.8** | 21.9 | 20.7 | 23.0 | 23.0 | 34.8 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **8.3** | 8.3 | 8.1 | 8.4 | 8.4 | 12.8 | 50,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 174.1 | **460** | 1 | 459 |
| Q3: 3-Way Join + GroupBy | python-polars | 223.0 | **470** | 0 | 470 |
| Q3: 3-Way Join + GroupBy | duckdb | 184.4 | **400** | 0 | 400 |
| Q4: Filter -> Zstd Sink | bun-polars | 211.8 | **440** | 1 | 438 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 64.4 | **174** | 18 | 157 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 765.5 | **714** | 48 | 667 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 21.9 | **86** | 1 | 85 |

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
