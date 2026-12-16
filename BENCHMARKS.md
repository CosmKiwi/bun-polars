<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.2` (commit `f0bf9d8`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.2` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `f0bf9d8`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.2` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.2` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **22.1 ms** | 39.8 ms | 22.1 ms | 29.6 ms |
| **Q2: High-Card GroupBy (200k keys)** | **144.0 ms** | 156.7 ms | 134.0 ms | 108.9 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **61.3 ms** · 457 MB isolated peak RSS | 166.9 ms | 153.5 ms · 478 MB isolated peak RSS | 70.1 ms · 395 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **133.7 ms** · 446 MB isolated peak RSS | 328.8 ms | 125.4 ms | 178.8 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **32.4 ms** · 171 MB isolated peak RSS | 190.1 ms (`toArray`) / 769.3 ms (`toRecords`, 706 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **12.3 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **13.9 ms** (`rstar`) · 85 MB isolated peak RSS | 46.1 ms (JS ray-cast) | — | 201.6 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **36.3 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **22.9 ms** (`CSR`) | 9.8 ms (JS BFS only) | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~441 KB raw / ~363 KB packaged):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.4** | 1.8 | 9.5 |
| **W2: Network Trace (100k edges)** | **21.4** | 23.3 | 34.6 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **8.3** | 8.5 | 12.8 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.1** | 22.1 | 21.3 | 23.0 | 23.0 | 46.3 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **22.1** | 22.8 | 21.7 | 24.7 | 24.7 | 92.2 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **29.6** | 29.4 | 28.4 | 30.3 | 30.3 | 38.4 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **39.8** | 39.9 | 38.1 | 42.9 | 42.9 | 70.0 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **108.9** | 110.9 | 105.7 | 119.2 | 119.2 | 127.0 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **134.0** | 133.6 | 128.1 | 136.0 | 136.0 | 162.7 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **144.0** | 147.5 | 131.3 | 171.8 | 171.8 | 249.8 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **156.7** | 162.1 | 155.3 | 178.1 | 178.1 | 189.8 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **61.3** | 61.2 | 57.5 | 64.8 | 64.8 | 85.0 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **70.1** | 70.6 | 67.5 | 79.6 | 79.6 | 78.2 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **153.5** | 153.9 | 150.1 | 160.6 | 160.6 | 178.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **166.9** | 167.5 | 163.5 | 173.0 | 173.0 | 215.4 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **125.4** | 140.9 | 122.8 | 203.6 | 203.6 | 233.2 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **133.7** | 142.3 | 126.4 | 212.4 | 212.4 | 213.2 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **178.8** | 181.3 | 169.8 | 200.6 | 200.6 | 182.4 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **328.8** | 331.6 | 327.1 | 338.5 | 338.5 | 319.1 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **32.4** | 32.2 | 27.9 | 38.9 | 38.9 | 58.5 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **190.1** | 193.1 | 181.0 | 214.8 | 214.8 | 215.0 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **769.3** | 769.3 | 769.3 | 769.3 | 769.3 | 769.3 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **12.3** | 14.4 | 11.2 | 25.6 | 25.6 | 21.6 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **102.8** | 103.6 | 97.2 | 109.5 | 109.5 | 116.5 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **252.8** | 256.2 | 251.0 | 268.1 | 268.1 | 262.7 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **13.9** | 14.3 | 13.4 | 15.4 | 15.4 | 24.3 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **46.1** | 46.5 | 45.5 | 48.2 | 48.2 | 56.6 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **201.6** | 203.1 | 201.6 | 204.6 | 204.6 | 205.2 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **36.3** | 37.3 | 35.2 | 41.2 | 41.2 | 38.5 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **9.8** | 10.1 | 6.5 | 12.1 | 12.1 | 15.9 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust CSR) | **22.9** | 24.0 | 21.4 | 29.9 | 29.9 | 25.6 | 97,861 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~441 KB raw `.wasm` / ~363 KB packaged npm artifact, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.4** | 1.5 | 1.4 | 1.8 | 1.8 | 9.5 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.4** | 21.8 | 21.0 | 23.3 | 23.3 | 34.6 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **8.3** | 8.3 | 8.2 | 8.5 | 8.5 | 12.8 | 50,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 178.0 | **457** | 1 | 456 |
| Q3: 3-Way Join + GroupBy | python-polars | 230.0 | **478** | 0 | 478 |
| Q3: 3-Way Join + GroupBy | duckdb | 186.1 | **395** | 0 | 395 |
| Q4: Filter -> Zstd Sink | bun-polars | 232.3 | **446** | 1 | 445 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 64.5 | **171** | 30 | 141 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 756.7 | **706** | 48 | 658 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 23.2 | **85** | 1 | 84 |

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
