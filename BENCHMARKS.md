<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->

# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)

Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).

## Environment & Methodology

- **Package Version:** `@cosmkiwi/bun-polars@0.2.4` (commit `be05fb4`)
- **Hardware / OS:** AMD Ryzen 7 5825U with Radeon Graphics (16 logical cores, 28 GB RAM) on `linux-x64`
- **Toolchains:** Bun `1.4.5` · Rust `1.100.0 (0ef1bc386 2026-11-09)` · Native build: `release` (`mimalloc`)
- **Engine Versions:** `bun-polars` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.4` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`
- **Timing Protocol:** 2 warmup runs + 10 timed runs per benchmark. `Median`, `Mean`, `Min`, `p95`, and `Max` are computed strictly from the timed runs using nearest-rank percentiles (`ceil(p / 100 * N) - 1`; at `N = 10`, `p95` equals the maximum observation—set `BENCH_RUNS=30`+ for finer tail distributions). `Cold` records the first warmup execution.
- **Parity Gate:** 100% row-count and checksum parity verified across comparable engines.

---

## Executive Summary (Pivoted)

Measured on `linux-x64` (AMD Ryzen 7 5825U with Radeon Graphics, 16 threads, Bun `1.4.5`, `release` with `mimalloc`, 2 warmup + 10 timed runs, commit `be05fb4`):

- **Versions:** `@cosmkiwi/bun-polars@0.2.4` (Rust Polars `py-2.2.0`) · `@cosmkiwi/edge-spatial-wasm` `0.2.4` · `nodejs-polars` `0.26.2` · `python-polars` `2.2.0` · `duckdb` `2.0.1`

| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |
| :--- | ---: | ---: | ---: | ---: |
| **Q1: Scan + Filter + Agg (6M lineitem)** | **23.2 ms** | 39.0 ms | 22.8 ms | 29.1 ms |
| **Q2: High-Card GroupBy (200k keys)** | **134.6 ms** | 160.1 ms | 128.9 ms | 108.9 ms |
| **Q3: 3-Way Join + GroupBy (TPC-H)** | **60.1 ms** · 464 MB isolated peak RSS | 169.9 ms | 155.4 ms · 477 MB isolated peak RSS | 68.9 ms · 402 MB isolated peak RSS |
| **Q4: Filter → Zstd Parquet Sink (1.7M)** | **130.3 ms** · 437 MB isolated peak RSS | 321.2 ms | 123.0 ms | 172.4 ms |
| **B1: Extract 1.5M `f64` + UTF-8 to JS** | **31.7 ms** · 182 MB isolated peak RSS | 190.9 ms (`toArray`) / 1531.6 ms (`toRecords`, 710 MB isolated peak RSS) | — | — |
| **B2: Extract 250k `f64` + WKB Binary** | **13.1 ms** | Unsupported | — | — |
| **S1: Point-in-Polygon (250k × 100)** | **14.2 ms** (`rstar`) · 86 MB isolated peak RSS | 49.1 ms (JS ray-cast) | — | 206.0 ms (`spatial`) |
| **S2: Line-to-Polygon Clip (50k × 100)** | **36.1 ms** (`geo`) | — | — | — |
| **S3: Network Trace + Flow + CSR (100k)** | **22.2 ms** (`CSR`) | 8.8 ms (JS BFS only) | — | — |

_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._

**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~441 KB raw / ~363 KB packaged):**

| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |
| :--- | ---: | ---: | ---: |
| **W1: CSR `.graph.bin` Deserialize (100k edges / 1.7 MB)** | **1.6** | 1.7 | 6.2 |
| **W2: Network Trace (100k edges)** | **21.7** | 22.9 | 35.0 |
| **W3: Point-in-Polygon (50k × 100 zones)** | **8.3** | 8.5 | 12.8 |

---

## 1. Analytical SQL & Parquet (`Q1`–`Q4`)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| Q1: Scan + Filter + Agg (lineitem) | python-polars | **22.8** | 23.1 | 22.2 | 23.9 | 23.9 | 48.6 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | bun-polars | **23.2** | 23.1 | 21.4 | 24.6 | 24.6 | 78.7 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | duckdb | **29.1** | 29.2 | 28.3 | 30.6 | 30.6 | 46.9 | 739,781 | PASS |
| Q1: Scan + Filter + Agg (lineitem) | nodejs-polars | **39.0** | 40.5 | 37.4 | 44.7 | 44.7 | 66.5 | 739,781 | PASS |
| Q2: High-Card GroupBy (l_partkey) | duckdb | **108.9** | 110.1 | 107.1 | 117.9 | 117.9 | 134.8 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | python-polars | **128.9** | 130.2 | 123.4 | 140.7 | 140.7 | 149.6 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | bun-polars | **134.6** | 136.9 | 130.0 | 149.8 | 149.8 | 204.8 | 200,000 | PASS |
| Q2: High-Card GroupBy (l_partkey) | nodejs-polars | **160.1** | 159.0 | 153.5 | 161.5 | 161.5 | 176.9 | 200,000 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | bun-polars | **60.1** | 60.4 | 58.6 | 63.1 | 63.1 | 107.7 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | duckdb | **68.9** | 69.0 | 67.2 | 72.0 | 72.0 | 83.8 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | python-polars | **155.4** | 159.3 | 149.0 | 173.0 | 173.0 | 179.1 | 1,214,743 | PASS |
| Q3: 3-Way Join + GroupBy (TPC-H) | nodejs-polars | **169.9** | 170.7 | 167.0 | 176.4 | 176.4 | 210.1 | 1,214,743 | PASS |
| Q4: Filter -> Zstd Parquet Sink | python-polars | **123.0** | 131.6 | 118.0 | 204.2 | 204.2 | 168.1 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | bun-polars | **130.3** | 138.1 | 121.0 | 210.2 | 210.2 | 252.2 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | duckdb | **172.4** | 173.8 | 165.1 | 181.3 | 181.3 | 172.3 | 1,714,588 | PASS |
| Q4: Filter -> Zstd Parquet Sink | nodejs-polars | **321.2** | 324.4 | 319.9 | 348.6 | 348.6 | 311.2 | 1,714,588 | PASS |

## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)

Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B1: Extract 1.5M f64 + UTF-8 to JS | bun-polars | **31.7** | 33.1 | 29.5 | 38.8 | 38.8 | 58.6 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toArray) | **190.9** | 194.6 | 188.4 | 206.4 | 206.4 | 257.0 | 1,500,000 | PASS |
| B1: Extract 1.5M f64 + UTF-8 to JS | nodejs-polars (toRecords) | **1531.6** | 1531.6 | 1531.6 | 1531.6 | 1531.6 | 1531.6 | 1,500,000 | PASS |
| B2: Extract 250k f64 + WKB Binary | bun-polars | **13.1** | 15.7 | 10.9 | 37.6 | 37.6 | 21.5 | 250,000 | PASS |

## 3. Small-Query Dispatch Microbenchmark (`B3`)

Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: "in-memory" })`.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| B3: 1,000x small query dispatch | nodejs-polars | **106.4** | 107.1 | 99.2 | 120.3 | 120.3 | 116.2 | 75,500 | PASS |
| B3: 1,000x small query dispatch | bun-polars | **257.1** | 257.5 | 252.5 | 266.2 | 266.2 | 260.2 | 75,500 | PASS |

## 4. Native Geospatial & Network (`S1`–`S3`)

_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| S1: Point-in-Polygon (250k x 100) | bun-polars (Rust rstar) | **14.2** | 14.2 | 13.7 | 14.7 | 14.7 | 20.1 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | JS baseline (ray-cast) | **49.1** | 49.7 | 48.7 | 50.9 | 50.9 | 56.3 | 250,000 | PASS |
| S1: Point-in-Polygon (250k x 100) | duckdb-spatial | **206.0** | 207.2 | 206.0 | 208.5 | 208.5 | 209.0 | 250,000 | PASS |
| S2: Line-to-Polygon Clip (50k x 100) | bun-polars (Rust geo) | **36.1** | 37.1 | 35.9 | 41.4 | 41.4 | 39.7 | 70,704 | PASS |
| S3: Network Trace + Flow + CSR (100k) | JS baseline (BFS) | **8.8** | 10.2 | 7.7 | 16.8 | 16.8 | 17.4 | 97,861 | PASS |
| S3: Network Trace + Flow + CSR (100k) | bun-polars (Rust CSR) | **22.2** | 24.0 | 21.6 | 28.7 | 28.7 | 26.5 | 97,861 | PASS |

## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)

Executed directly against the single-threaded `wasm32` package (~441 KB raw `.wasm` / ~363 KB packaged npm artifact, zero `SharedArrayBuffer` / COOP-COEP requirement).

| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| W1: WASM CSR Deserialize (100k edges) | edge-spatial-wasm | **1.6** | 1.6 | 1.4 | 1.7 | 1.7 | 6.2 | 2,100,024 | PASS |
| W2: WASM Network Trace (100k edges) | edge-spatial-wasm | **21.7** | 21.9 | 21.0 | 22.9 | 22.9 | 35.0 | 97,861 | PASS |
| W3: WASM Point-in-Polygon (50k x 100) | edge-spatial-wasm | **8.3** | 8.3 | 8.3 | 8.5 | 8.5 | 12.8 | 50,000 | PASS |

## 6. Isolated Per-Process Peak Memory Profile

Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).

| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Q3: 3-Way Join + GroupBy | bun-polars | 179.6 | **464** | 1 | 462 |
| Q3: 3-Way Join + GroupBy | python-polars | 225.3 | **477** | 0 | 477 |
| Q3: 3-Way Join + GroupBy | duckdb | 188.4 | **402** | 0 | 402 |
| Q4: Filter -> Zstd Sink | bun-polars | 243.1 | **437** | 1 | 435 |
| B1: Extract 1.5M f64 + UTF-8 | bun-polars | 59.9 | **182** | 30 | 153 |
| B1: Extract 1.5M f64 + UTF-8 | nodejs-polars (toRecords) | 770.0 | **710** | 48 | 663 |
| S1: Point-in-Polygon (250k x 100) | bun-polars (rstar) | 23.0 | **86** | 1 | 85 |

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
