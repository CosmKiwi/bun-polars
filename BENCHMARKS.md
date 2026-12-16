<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.1` (commit `7b4935f`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.1` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `7b4935f`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.1` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.1` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **22.3 ms** | 39.4 ms | 22.0 ms | 29.4 ms |
| **Q2: High-Card GroupBy (200k keys)** | **131.4 ms** | 160.0 ms | 128.7 ms | 106.8 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **59.3 ms** · 447 MB isolated peak RSS | 169.1 ms | 151.5 ms · 471 MB isolated peak RSS | 71.3 ms · 399 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **130.3 ms** · 460 MB isolated peak RSS | 360.7 ms | 126.0 ms | 178.4 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **30.9 ms** · 177 MB isolated peak RSS | 193.3 ms (`toArray`) / 2449.6 ms (`toRecords`, 714 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **12.0 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **14.1 ms** (`rstar`) · 87 MB isolated peak RSS | 47.1 ms (JS ray-cast) | — | 197.6 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **36.4 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **22.4 ms** (`petgraph`) | 7.9 ms (JS BFS only) | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~657 KB raw / ~369 KB packaged):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.3** | 1.4 | 8.4 |
| **W2: Network Trace (100k edges)** | **21.3** | 22.9 | 33.7 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **10.3** | 11.3 | 14.7 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.0** | 22.4 | 21.6 | 25.1 | 25.1 | 120.4 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **22.3** | 22.4 | 21.5 | 23.2 | 23.2 | 107.4 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **29.4** | 29.4 | 28.2 | 30.5 | 30.5 | 109.8 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **39.4** | 39.8 | 38.3 | 42.9 | 42.9 | 175.5 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **106.8** | 108.6 | 105.6 | 116.4 | 116.4 | 159.8 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **128.7** | 129.4 | 125.3 | 137.7 | 137.7 | 180.9 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **131.4** | 140.9 | 126.7 | 168.4 | 168.4 | 239.4 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **160.0** | 163.2 | 155.7 | 193.3 | 193.3 | 211.7 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **59.3** | 59.5 | 57.4 | 61.8 | 61.8 | 93.8 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **71.3** | 72.0 | 69.2 | 77.2 | 77.2 | 112.9 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **151.5** | 152.1 | 146.9 | 157.7 | 157.7 | 218.0 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **169.1** | 172.6 | 162.8 | 210.1 | 210.1 | 245.2 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **126.0** | 133.5 | 123.7 | 203.4 | 203.4 | 185.1 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **130.3** | 136.6 | 119.6 | 200.5 | 200.5 | 259.8 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **178.4** | 180.1 | 171.4 | 191.0 | 191.0 | 263.0 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **360.7** | 365.5 | 352.0 | 397.4 | 397.4 | 494.9 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **30.9** | 32.0 | 28.6 | 39.5 | 39.5 | 54.7 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **193.3** | 194.2 | 185.6 | 203.2 | 203.2 | 199.7 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **2449.6** | 2449.6 | 2449.6 | 2449.6 | 2449.6 | 2449.6 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **12.0** | 13.9 | 11.2 | 25.9 | 25.9 | 57.8 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **105.1** | 106.6 | 101.7 | 115.9 | 115.9 | 118.5 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **256.4** | 257.5 | 252.7 | 261.9 | 261.9 | 261.4 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust petgraph)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **14.1** | 14.6 | 13.6 | 16.9 | 16.9 | 53.2 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **47.1** | 47.4 | 46.0 | 49.2 | 49.2 | 56.7 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **197.6** | 198.1 | 197.6 | 198.5 | 198.5 | 197.5 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **36.4** | 37.1 | 35.4 | 41.7 | 41.7 | 70.0 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **7.9** | 8.6 | 5.0 | 12.0 | 12.0 | 15.0 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust petgraph) | **22.4** | 23.2 | 21.3 | 27.0 | 27.0 | 60.4 | 97,861 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~657 KB raw `.wasm` / ~369 KB packaged npm artifact, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.3** | 1.3 | 1.2 | 1.4 | 1.4 | 8.4 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.3** | 21.6 | 20.9 | 22.9 | 22.9 | 33.7 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **10.3** | 10.4 | 10.0 | 11.3 | 11.3 | 14.7 | 50,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 186.2 | **447** | 1 | 446 |
| Q3: 3-Way Join + GroupBy | python-polars | 266.8 | **471** | 0 | 471 |
| Q3: 3-Way Join + GroupBy | duckdb | 242.2 | **399** | 0 | 399 |
| Q4: Filter -> Zstd Sink | bun-polars | 259.2 | **460** | 1 | 459 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 64.3 | **177** | 30 | 147 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 767.1 | **714** | 48 | 667 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 21.4 | **87** | 1 | 86 |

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
