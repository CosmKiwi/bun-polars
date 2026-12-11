# `@cosmkiwi/bun-polars` Benchmark & Parity Harness

Isolated 4-engine validation and benchmark suite comparing:

1. **`@cosmkiwi/bun-polars`** (Rust Polars 0.55.2 + `cosmkiwi-spatial-core` via `bun:ffi`)
2. **`nodejs-polars`** (official Node N-API bindings)
3. **Python Polars** (via `uv`, same Rust Polars core)
4. **DuckDB** (via `uv`, including DuckDB Spatial)

## Setup & Usage

```bash
# 1. Build bun-polars-ffi in release mode (REQUIRED for fair timing!)
cargo build --release -p bun-polars-ffi

# 2. Install isolated JS benchmark deps (keeps nodejs-polars out of root bun.lock)
cd benchmarks
bun install

# 3. Generate TPC-H SF1 (~6M lineitem rows) + WKB spatial/network Parquet fixtures
uv run --project . python generate-data.py --sf 1

# 4. Run full 4-engine parity + benchmark suite
bun run.ts
```

### Scale Options
- `--sf 0.25` (~1.5M `lineitem` rows) — quick local sanity run
- `--sf 1` (~6.0M `lineitem` rows, default) — standard TPC-H SF1 single-machine benchmark
- `--spatial-rows 500000` (default `250000`) — number of synthetic WKB points/lines for spatial & boundary benchmarks

## Suites
- `suites/01-sql-parquet.ts`: Scan + filter + high-cardinality `GROUP BY` + 3-way hash join + Zstd streaming sink (`bun-polars` vs `nodejs-polars`).
- `suites/02-boundary-ffi.ts`: Host-language columnar extraction (`toTypedArray` + `toBinaryBuffers` vs `nodejs-polars` `.toRecords()` / `.toArray()`) and 1,000-query FFI dispatch overhead.
- `suites/03-spatial-graph.ts`: Point-in-polygon (`SpatialIndex`), non-destructive line-to-polygon clipping/allocation, `earcutr` triangulation, and `NetworkGraph` CSR tracing (`bun-polars` vs JS baseline).
- `suites/baseline.py`: Identical TPC-H SQL queries and spatial point-in-polygon in Python Polars and DuckDB (via `uv`).
