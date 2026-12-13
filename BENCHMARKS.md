<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.0-alpha.1` (commit `unknown`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.1.0-alpha.2` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs; `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.2** | 22.6 | 21.6 | 25.9 | 25.9 | 47.8 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **23.0** | 23.6 | 21.9 | 26.0 | 26.0 | 84.4 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **29.3** | 29.6 | 28.4 | 32.3 | 32.3 | 42.0 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **41.5** | 41.6 | 39.4 | 44.7 | 44.7 | 76.3 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **110.9** | 112.6 | 107.0 | 123.5 | 123.5 | 126.5 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **126.2** | 126.8 | 120.5 | 132.1 | 132.1 | 153.3 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **133.3** | 138.3 | 129.6 | 166.1 | 166.1 | 197.9 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **161.7** | 167.3 | 155.1 | 194.1 | 194.1 | 167.7 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **58.5** | 58.6 | 57.2 | 60.5 | 60.5 | 73.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **69.0** | 70.3 | 65.3 | 77.6 | 77.6 | 81.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **148.5** | 151.4 | 146.0 | 163.3 | 163.3 | 176.0 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **168.5** | 172.1 | 163.6 | 181.1 | 181.1 | 202.8 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **123.9** | 134.6 | 122.0 | 221.4 | 221.4 | 189.0 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **133.9** | 137.3 | 125.5 | 157.7 | 157.7 | 172.0 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **181.0** | 185.6 | 171.6 | 218.7 | 218.7 | 184.6 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **324.1** | 324.7 | 320.0 | 329.8 | 329.8 | 309.4 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **40.6** | 43.8 | 39.0 | 53.2 | 53.2 | 70.9 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **186.6** | 188.3 | 180.8 | 205.5 | 205.5 | 208.2 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **729.5** | 729.5 | 729.5 | 729.5 | 729.5 | 729.5 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **12.0** | 13.4 | 10.5 | 28.5 | 28.5 | 19.7 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches. Under Polars 2.x's default streaming engine, per-query streaming pipeline setup adds ~250 µs/query; for latency-sensitive tiny queries, pass `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **100.4** | 102.1 | 97.9 | 107.5 | 107.5 | 114.3 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **250.6** | 251.1 | 249.2 | 256.2 | 256.2 | 255.4 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **15.1** | 15.6 | 14.6 | 16.6 | 16.6 | 22.2 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **48.2** | 48.2 | 45.9 | 50.1 | 50.1 | 57.9 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **196.6** | 197.0 | 196.6 | 197.5 | 197.5 | 198.1 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **37.2** | 38.0 | 35.5 | 44.9 | 44.9 | 40.8 | 70,586 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **7.4** | 8.6 | 5.3 | 14.4 | 14.4 | 14.0 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust petgraph) | **23.4** | 24.0 | 22.0 | 27.3 | 27.3 | 30.4 | 97,861 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~657 KB raw `.wasm` / ~369 KB packaged npm artifact, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.1** | 1.1 | 1.1 | 1.1 | 1.1 | 5.4 | 1,700,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.9** | 21.8 | 20.6 | 23.0 | 23.0 | 36.1 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **10.4** | 10.4 | 10.3 | 10.5 | 10.5 | 15.0 | 50,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 181.9 | **460.8** | 1.3 | 459.5 |
| Q3: 3-Way Join + GroupBy | python-polars | 225.6 | **478.7** | 0.0 | 478.7 |
| Q3: 3-Way Join + GroupBy | duckdb | 186.8 | **391.8** | 0.0 | 391.8 |
| Q4: Filter -> Zstd Sink | bun-polars | 224.9 | **429.6** | 1.3 | 428.3 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 69.9 | **196.5** | 35.3 | 161.2 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 746.5 | **709.7** | 47.5 | 662.2 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 23.7 | **86.6** | 1.3 | 85.3 |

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
