<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.3.1` (commit `07d45a9`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.5.0` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.3.1` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.5.0`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `07d45a9`):

- **Versions:** `@cosmkiwi/bun-polars@0.3.1` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.3.1` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **22.1 ms** | 39.8 ms | 22.8 ms | 29.3 ms |
| **Q2: High-Card GroupBy (200k keys)** | **133.3 ms** | 158.6 ms | 132.0 ms | 108.4 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **60.6 ms** · 443 MB isolated peak RSS | 164.0 ms | 152.7 ms · 468 MB isolated peak RSS | 70.6 ms · 396 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **130.3 ms** · 442 MB isolated peak RSS | 329.0 ms | 126.5 ms | 181.2 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **33.0 ms** · 160 MB isolated peak RSS | 187.8 ms (`toArray`) / 6991.9 ms (`toRecords`, 704 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **11.0 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **13.9 ms** (`rstar`) · 77 MB isolated peak RSS | 43.9 ms (JS ray-cast) | — | 203.5 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **36.3 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **22.3 ms** (`CSR`) | 5.7 ms (JS BFS only) | — | — |
| **S4: LineIndex Snap (50k × 50k lines)** | **219.4 ms** (`rstar`) | — | — | — |
| **V1: Validate 6M lineitem (5 cols)** | **254.4 ms** | — | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~820 KB raw `.wasm`):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.5** | 2.9 | 37.4 |
| **W2: Network Trace (100k edges)** | **21.7** | 22.9 | 35.1 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **7.8** | 8.6 | 12.4 |
| **W4: LineIndex Snap (10k × 10k lines)** | **88.0** | 88.2 | 106.2 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **22.1** | 22.4 | 20.7 | 25.8 | 25.8 | 94.8 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.8** | 22.7 | 21.4 | 24.1 | 24.1 | 51.9 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **29.3** | 29.2 | 27.8 | 30.1 | 30.1 | 42.4 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **39.8** | 39.9 | 36.1 | 41.8 | 41.8 | 69.3 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **108.4** | 109.8 | 104.9 | 117.9 | 117.9 | 122.0 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **132.0** | 132.9 | 124.4 | 150.6 | 150.6 | 151.5 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **133.3** | 141.5 | 127.7 | 167.4 | 167.4 | 191.8 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **158.6** | 162.1 | 157.8 | 184.7 | 184.7 | 174.3 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **60.6** | 60.6 | 58.0 | 62.9 | 62.9 | 75.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **70.6** | 72.6 | 66.5 | 80.3 | 80.3 | 81.7 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **152.7** | 153.7 | 145.9 | 169.8 | 169.8 | 170.0 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **164.0** | 164.5 | 162.8 | 168.3 | 168.3 | 195.6 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **126.5** | 133.8 | 121.8 | 203.7 | 203.7 | 176.3 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **130.3** | 132.1 | 122.3 | 155.0 | 155.0 | 182.9 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **181.2** | 184.1 | 172.6 | 200.4 | 200.4 | 190.6 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **329.0** | 328.3 | 317.3 | 336.7 | 336.7 | 315.6 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **33.0** | 32.9 | 31.0 | 35.3 | 35.3 | 58.7 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **187.8** | 203.4 | 179.1 | 254.4 | 254.4 | 173.8 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **6991.9** | 6991.9 | 6991.9 | 6991.9 | 6991.9 | 6991.9 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **11.0** | 13.1 | 10.3 | 28.7 | 28.7 | 20.8 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **102.6** | 106.4 | 100.2 | 127.8 | 127.8 | 116.5 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **254.9** | 256.2 | 252.3 | 269.5 | 269.5 | 261.6 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **13.9** | 14.4 | 13.5 | 15.6 | 15.6 | 21.8 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **43.9** | 44.1 | 43.4 | 45.0 | 45.0 | 51.3 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **203.5** | 205.1 | 203.5 | 206.7 | 206.7 | 208.6 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **36.3** | 37.1 | 35.7 | 42.1 | 42.1 | 40.6 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **5.7** | 6.4 | 5.0 | 10.4 | 10.4 | 17.4 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust CSR) | **22.3** | 22.9 | 22.0 | 26.1 | 26.1 | 29.4 | 97,861 | PASS |
| S4: LineIndex Snap (50k x 50k lines) | bun-polars (Rust rstar) | **219.4** | 220.3 | 216.2 | 226.4 | 226.4 | 223.4 | 49,978 | PASS |

## 4b. Data Validation & Profiling (`V1`–`V2`, 6M rows)

Measures in-memory `df.validate()` (structural + numeric bounds + `allowedValues`, exercising the `topK: 0` fast path) and full single-pass `df.profile()` over 6M rows × 5 columns of TPC-H `lineitem`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| V1: Validate 6M lineitem (structural + bounds) | bun-polars (validate) | **254.4** | 254.5 | 253.1 | 255.4 | 255.4 | 258.4 | 6,001,215 | PASS |
| V2: Profile 6M lineitem (full stats + topK) | bun-polars (profile) | **784.0** | 790.2 | 773.4 | 827.7 | 827.7 | 790.9 | 6,001,215 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~820 KB raw `.wasm`, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.5** | 1.8 | 1.4 | 2.9 | 2.9 | 37.4 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.7** | 21.6 | 20.3 | 22.9 | 22.9 | 35.1 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **7.8** | 8.0 | 7.7 | 8.6 | 8.6 | 12.4 | 50,000 | PASS |
| W4: WASM LineIndex Snap (10k x 10k) | edge-spatial-wasm | **88.0** | 88.0 | 87.8 | 88.2 | 88.2 | 106.2 | 10,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 184.4 | **443** | 1 | 441 |
| Q3: 3-Way Join + GroupBy | python-polars | 221.5 | **468** | 0 | 468 |
| Q3: 3-Way Join + GroupBy | duckdb | 186.1 | **396** | 0 | 396 |
| Q4: Filter -> Zstd Sink | bun-polars | 257.3 | **442** | 1 | 441 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 64.2 | **160** | 30 | 130 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 777.7 | **704** | 48 | 656 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 21.3 | **77** | 1 | 75 |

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
