<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.3.0` (commit `19451c6`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.5.0` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.3.0` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.5.0`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `19451c6`):

- **Versions:** `@cosmkiwi/bun-polars@0.3.0` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.3.0` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **21.9 ms** | 38.7 ms | 22.6 ms | 29.2 ms |
| **Q2: High-Card GroupBy (200k keys)** | **143.3 ms** | 156.5 ms | 128.6 ms | 108.5 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **59.8 ms** · 445 MB isolated peak RSS | 167.5 ms | 151.9 ms · 483 MB isolated peak RSS | 69.6 ms · 400 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **132.5 ms** · 438 MB isolated peak RSS | 340.0 ms | 124.8 ms | 188.8 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **32.2 ms** · 162 MB isolated peak RSS | 192.6 ms (`toArray`) / 688.4 ms (`toRecords`, 711 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **13.9 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **14.4 ms** (`rstar`) · 76 MB isolated peak RSS | 46.3 ms (JS ray-cast) | — | 202.1 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **36.3 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **22.5 ms** (`CSR`) | 5.9 ms (JS BFS only) | — | — |
| **S4: LineIndex Snap (50k × 50k lines)** | **214.7 ms** (`rstar`) | — | — | — |
| **V1: Validate 6M lineitem (5 cols)** | **252.2 ms** | — | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~808 KB raw `.wasm`):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.4** | 1.4 | 7.0 |
| **W2: Network Trace (100k edges)** | **21.1** | 22.3 | 34.7 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **7.8** | 9.2 | 12.8 |
| **W4: LineIndex Snap (10k × 10k lines)** | **87.1** | 87.9 | 96.1 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **21.9** | 22.3 | 20.6 | 24.5 | 24.5 | 84.5 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.6** | 22.6 | 21.3 | 24.0 | 24.0 | 52.3 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **29.2** | 29.2 | 28.3 | 29.8 | 29.8 | 65.6 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **38.7** | 38.7 | 36.0 | 41.1 | 41.1 | 68.5 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **108.5** | 110.2 | 105.3 | 120.4 | 120.4 | 125.9 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **128.6** | 129.5 | 125.0 | 135.1 | 135.1 | 158.5 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **143.3** | 143.1 | 128.4 | 159.7 | 159.7 | 215.5 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **156.5** | 157.8 | 151.2 | 166.9 | 166.9 | 186.3 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **59.8** | 60.3 | 58.7 | 62.7 | 62.7 | 78.9 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **69.6** | 70.9 | 66.6 | 87.2 | 87.2 | 77.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **151.9** | 152.6 | 145.2 | 158.3 | 158.3 | 166.8 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **167.5** | 170.9 | 162.5 | 192.3 | 192.3 | 210.2 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **124.8** | 133.0 | 119.6 | 204.7 | 204.7 | 235.8 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **132.5** | 138.4 | 126.8 | 198.4 | 198.4 | 172.1 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **188.8** | 193.5 | 174.9 | 255.8 | 255.8 | 174.0 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **340.0** | 340.8 | 321.2 | 370.5 | 370.5 | 325.3 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **32.2** | 32.0 | 27.8 | 38.5 | 38.5 | 56.3 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **192.6** | 210.2 | 179.4 | 289.1 | 289.1 | 202.4 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **688.4** | 688.4 | 688.4 | 688.4 | 688.4 | 688.4 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **13.9** | 16.8 | 12.0 | 41.3 | 41.3 | 51.0 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **99.7** | 101.0 | 96.5 | 108.7 | 108.7 | 114.0 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **250.9** | 252.3 | 248.4 | 258.3 | 258.3 | 259.7 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **14.4** | 14.2 | 13.1 | 15.2 | 15.2 | 24.6 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **46.3** | 46.5 | 45.8 | 47.6 | 47.6 | 50.0 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **202.1** | 202.9 | 202.1 | 203.7 | 203.7 | 201.4 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **36.3** | 36.8 | 35.4 | 40.0 | 40.0 | 70.0 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **5.9** | 6.9 | 4.7 | 10.6 | 10.6 | 14.8 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust CSR) | **22.5** | 23.0 | 21.3 | 24.7 | 24.7 | 32.0 | 97,861 | PASS |
| S4: LineIndex Snap (50k x 50k lines) | bun-polars (Rust rstar) | **214.7** | 214.7 | 211.7 | 219.1 | 219.1 | 221.0 | 49,978 | PASS |

## 4b. Data Validation & Profiling (`V1`–`V2`, 6M rows)

Measures in-memory `df.validate()` (structural + numeric bounds + `allowedValues`, exercising the `topK: 0` fast path) and full single-pass `df.profile()` over 6M rows × 5 columns of TPC-H `lineitem`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| V1: Validate 6M lineitem (structural + bounds) | bun-polars (validate) | **252.2** | 252.4 | 251.6 | 253.1 | 253.1 | 254.3 | 6,001,215 | PASS |
| V2: Profile 6M lineitem (full stats + topK) | bun-polars (profile) | **790.5** | 791.0 | 757.8 | 837.2 | 837.2 | 798.6 | 6,001,215 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~808 KB raw `.wasm`, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.4** | 1.4 | 1.4 | 1.4 | 1.4 | 7.0 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.1** | 21.0 | 20.0 | 22.3 | 22.3 | 34.7 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **7.8** | 8.1 | 7.6 | 9.2 | 9.2 | 12.8 | 50,000 | PASS |
| W4: WASM LineIndex Snap (10k x 10k) | edge-spatial-wasm | **87.1** | 87.3 | 87.0 | 87.9 | 87.9 | 96.1 | 10,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 178.0 | **445** | 1 | 443 |
| Q3: 3-Way Join + GroupBy | python-polars | 258.4 | **483** | 0 | 483 |
| Q3: 3-Way Join + GroupBy | duckdb | 187.0 | **400** | 0 | 400 |
| Q4: Filter -> Zstd Sink | bun-polars | 238.5 | **438** | 1 | 437 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 61.1 | **162** | 18 | 144 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 780.1 | **711** | 48 | 663 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 21.2 | **76** | 1 | 75 |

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
