<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.7` (commit `43335ff`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.7` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `43335ff`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.7` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.7` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **23.3 ms** | 41.0 ms | 23.1 ms | 29.4 ms |
| **Q2: High-Card GroupBy (200k keys)** | **138.8 ms** | 156.2 ms | 133.3 ms | 108.2 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **61.0 ms** · 463 MB isolated peak RSS | 168.5 ms | 148.6 ms · 463 MB isolated peak RSS | 69.9 ms · 398 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **133.0 ms** · 450 MB isolated peak RSS | 329.3 ms | 126.5 ms | 189.0 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **29.5 ms** · 172 MB isolated peak RSS | 211.3 ms (`toArray`) / 7419.9 ms (`toRecords`, 715 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **11.3 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **13.8 ms** (`rstar`) · 89 MB isolated peak RSS | 49.3 ms (JS ray-cast) | — | 199.4 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **36.9 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **23.2 ms** (`CSR`) | 8.8 ms (JS BFS only) | — | — |
| **S4: LineIndex Snap (50k × 50k lines)** | **218.0 ms** (`rstar`) | — | — | — |
| **V1: Validate 6M lineitem (5 cols)** | **261.5 ms** | — | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~784 KB raw `.wasm`):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.4** | 1.7 | 8.5 |
| **W2: Network Trace (100k edges)** | **21.7** | 23.2 | 36.0 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **8.3** | 8.7 | 13.7 |
| **W4: LineIndex Snap (10k × 10k lines)** | **88.5** | 89.0 | 98.5 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **23.1** | 23.3 | 21.5 | 26.2 | 26.2 | 55.3 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **23.3** | 23.4 | 22.3 | 24.9 | 24.9 | 76.3 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **29.4** | 29.6 | 28.9 | 31.0 | 31.0 | 70.8 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **41.0** | 41.9 | 36.1 | 46.0 | 46.0 | 66.7 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **108.2** | 112.0 | 105.3 | 127.3 | 127.3 | 125.3 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **133.3** | 133.6 | 128.4 | 137.7 | 137.7 | 153.7 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **138.8** | 142.1 | 132.6 | 159.3 | 159.3 | 250.8 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **156.2** | 159.4 | 154.0 | 166.1 | 166.1 | 185.8 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **61.0** | 61.1 | 58.8 | 63.2 | 63.2 | 77.6 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **69.9** | 71.2 | 67.8 | 76.2 | 76.2 | 116.2 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **148.6** | 150.0 | 146.2 | 153.8 | 153.8 | 202.8 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **168.5** | 170.4 | 162.3 | 185.4 | 185.4 | 214.5 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **126.5** | 130.7 | 123.1 | 168.7 | 168.7 | 188.6 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **133.0** | 133.3 | 124.0 | 144.9 | 144.9 | 187.3 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **189.0** | 198.0 | 170.1 | 231.3 | 231.3 | 209.7 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **329.3** | 329.7 | 325.1 | 334.6 | 334.6 | 322.6 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **29.5** | 30.5 | 28.5 | 33.3 | 33.3 | 62.0 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **211.3** | 219.1 | 189.0 | 304.0 | 304.0 | 213.6 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **7419.9** | 7419.9 | 7419.9 | 7419.9 | 7419.9 | 7419.9 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **11.3** | 13.6 | 10.8 | 30.4 | 30.4 | 58.4 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **103.0** | 105.3 | 100.9 | 113.3 | 113.3 | 118.9 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **252.1** | 253.6 | 248.4 | 265.7 | 265.7 | 262.1 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **13.8** | 14.0 | 13.4 | 14.8 | 14.8 | 51.4 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **49.3** | 49.7 | 48.6 | 52.0 | 52.0 | 56.1 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **199.4** | 199.4 | 199.4 | 199.5 | 199.5 | 198.3 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **36.9** | 37.8 | 36.0 | 42.1 | 42.1 | 68.5 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **8.8** | 9.6 | 7.3 | 12.5 | 12.5 | 17.0 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust CSR) | **23.2** | 24.9 | 21.8 | 30.3 | 30.3 | 64.8 | 97,861 | PASS |
| S4: LineIndex Snap (50k x 50k lines) | bun-polars (Rust rstar) | **218.0** | 221.1 | 215.0 | 236.5 | 236.5 | 253.8 | 49,978 | PASS |

## 4b. Data Validation & Profiling (`V1`–`V2`, 6M rows)

Measures in-memory `df.validate()` (structural + numeric bounds + `allowedValues`, exercising the `topK: 0` fast path) and full single-pass `df.profile()` over 6M rows × 5 columns of TPC-H `lineitem`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| V1: Validate 6M lineitem (structural + bounds) | bun-polars (validate) | **261.5** | 261.5 | 259.7 | 262.9 | 262.9 | 295.2 | 6,001,215 | PASS |
| V2: Profile 6M lineitem (full stats + topK) | bun-polars (profile) | **795.3** | 803.3 | 779.0 | 855.5 | 855.5 | 817.1 | 6,001,215 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~784 KB raw `.wasm`, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.4** | 1.5 | 1.4 | 1.7 | 1.7 | 8.5 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.7** | 21.9 | 20.4 | 23.2 | 23.2 | 36.0 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **8.3** | 8.3 | 8.0 | 8.7 | 8.7 | 13.7 | 50,000 | PASS |
| W4: WASM LineIndex Snap (10k x 10k) | edge-spatial-wasm | **88.5** | 88.6 | 88.4 | 89.0 | 89.0 | 98.5 | 10,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 178.8 | **463** | 1 | 462 |
| Q3: 3-Way Join + GroupBy | python-polars | 259.0 | **463** | 0 | 463 |
| Q3: 3-Way Join + GroupBy | duckdb | 190.5 | **398** | 0 | 398 |
| Q4: Filter -> Zstd Sink | bun-polars | 249.3 | **450** | 1 | 448 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 65.7 | **172** | 30 | 143 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 775.4 | **715** | 48 | 668 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 21.1 | **89** | 1 | 87 |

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
