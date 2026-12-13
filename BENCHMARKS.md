<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.1` (commit `c69c08b`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.1` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `c69c08b`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.1` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.1` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **22.8 ms** | 40.3 ms | 21.9 ms | 30.7 ms |
| **Q2: High-Card GroupBy (200k keys)** | **133.1 ms** | 160.6 ms | 126.0 ms | 107.9 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **58.2 ms** · 461 MB isolated peak RSS | 164.3 ms | 150.3 ms · 459 MB isolated peak RSS | 68.6 ms · 389 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **137.0 ms** · 444 MB isolated peak RSS | 327.9 ms | 123.8 ms | 180.9 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **39.9 ms** · 197 MB isolated peak RSS | 190.1 ms (`toArray`) / 698.2 ms (`toRecords`, 712 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **12.0 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **15.3 ms** (`rstar`) · 89 MB isolated peak RSS | 46.2 ms (JS ray-cast) | — | 196.3 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **37.2 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **23.1 ms** (`petgraph`) | 10.3 ms (JS BFS only) | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~657 KB raw / ~369 KB packaged):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.3** | 1.4 | 5.8 |
| **W2: Network Trace (100k edges)** | **21.8** | 23.1 | 34.4 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **10.1** | 10.4 | 15.1 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **21.9** | 22.1 | 21.1 | 23.8 | 23.8 | 48.4 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **22.8** | 23.0 | 21.5 | 25.0 | 25.0 | 88.0 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **30.7** | 31.3 | 28.8 | 34.5 | 34.5 | 40.5 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **40.3** | 40.7 | 36.5 | 46.7 | 46.7 | 66.2 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **107.9** | 108.2 | 106.2 | 110.1 | 110.1 | 129.3 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **126.0** | 128.2 | 124.5 | 135.8 | 135.8 | 140.6 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **133.1** | 140.8 | 127.3 | 174.7 | 174.7 | 207.8 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **160.6** | 162.2 | 158.5 | 175.8 | 175.8 | 198.3 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **58.2** | 58.4 | 56.9 | 59.4 | 59.4 | 78.9 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **68.6** | 69.6 | 65.7 | 75.5 | 75.5 | 76.0 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **150.3** | 150.7 | 148.1 | 155.4 | 155.4 | 169.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **164.3** | 165.7 | 162.3 | 170.4 | 170.4 | 210.4 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **123.8** | 132.3 | 121.8 | 207.1 | 207.1 | 236.2 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **137.0** | 144.3 | 128.5 | 202.2 | 202.2 | 204.1 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **180.9** | 186.3 | 176.1 | 203.7 | 203.7 | 185.7 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **327.9** | 327.5 | 324.7 | 330.1 | 330.1 | 317.7 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **39.9** | 41.5 | 38.4 | 48.8 | 48.8 | 72.7 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **190.1** | 216.8 | 184.1 | 300.0 | 300.0 | 209.5 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **698.2** | 698.2 | 698.2 | 698.2 | 698.2 | 698.2 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **12.0** | 12.0 | 10.9 | 13.5 | 13.5 | 18.9 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **103.5** | 105.2 | 101.3 | 114.5 | 114.5 | 120.0 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **255.3** | 256.4 | 251.0 | 266.1 | 266.1 | 260.4 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust petgraph)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **15.3** | 15.7 | 15.1 | 16.6 | 16.6 | 26.9 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **46.2** | 46.6 | 46.0 | 49.1 | 49.1 | 54.4 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **196.3** | 197.2 | 196.3 | 198.2 | 198.2 | 197.6 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **37.2** | 37.8 | 36.4 | 40.3 | 40.3 | 40.5 | 70,586 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **10.3** | 10.5 | 6.5 | 14.5 | 14.5 | 15.4 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust petgraph) | **23.1** | 24.0 | 21.7 | 29.4 | 29.4 | 27.4 | 97,861 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~657 KB raw `.wasm` / ~369 KB packaged npm artifact, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.3** | 1.3 | 1.3 | 1.4 | 1.4 | 5.8 | 1,700,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.8** | 21.8 | 20.9 | 23.1 | 23.1 | 34.4 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **10.1** | 10.2 | 10.0 | 10.4 | 10.4 | 15.1 | 50,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 172.6 | **461** | 1 | 460 |
| Q3: 3-Way Join + GroupBy | python-polars | 223.6 | **459** | 0 | 459 |
| Q3: 3-Way Join + GroupBy | duckdb | 182.7 | **389** | 0 | 389 |
| Q4: Filter -> Zstd Sink | bun-polars | 248.7 | **444** | 1 | 443 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 74.8 | **197** | 35 | 162 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 747.7 | **712** | 48 | 664 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 22.7 | **89** | 1 | 88 |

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
