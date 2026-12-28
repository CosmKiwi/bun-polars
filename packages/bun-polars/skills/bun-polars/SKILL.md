---
name: bun-polars
description: >-
  Use this skill when working with @cosmkiwi/bun-polars (native Rust Polars 2.x SQL/LazyFrame,
  geospatial rstar/geo/earcut, GeoParquet 1.1.0 metadata, regular-grid contours/zonal weights,
  and native CSR network connectivity in Bun) or @cosmkiwi/edge-spatial-wasm (single-threaded
  wasm32 spatial & .graph.bin CSR engine for browsers and Cloudflare Workers).
---

# `@cosmkiwi/bun-polars` v0.3.0 & `@cosmkiwi/edge-spatial-wasm`

Native Rust Polars 2.x SQL / `LazyFrame`, geospatial (`rstar` R-Tree, `geo` clipping, `earcut` triangulation), regular-grid contours & zonal weights, GeoParquet 1.1.0 metadata, and network connectivity (native CSR + `.graph.bin`) engine for Bun (`bun:ffi`, Bun >= 1.2) and Edge/Browser runtimes (`@cosmkiwi/edge-spatial-wasm`, single-threaded `wasm32`).

- **Authoritative API Contract:** Check `llms.txt`, `dist/*.d.ts`, or `help(topic, { format: "json" })` for the exact installed API surface.

---

## Choosing the Right API

| Goal | Recommended API | Notes |
| :--- | :--- | :--- |
| Multi-file ETL / GeoParquet output | `LazyFrame.scanParquet(...).sql(...).sinkParquet(out, { compression: "zstd", rowGroupSize: 100_000, geo? })` | Streams in Rust; `df.writeParquet(out, { geo: { column: "geom" } })` auto-computes GeoParquet 1.1.0 `bbox` & `geometry_types`; `readGeoParquetMeta(path)` reads footer only |
| Multi-table SQL query | `LazyFrame.sql(query, { orders, customers }, { policy, params })` | No separate `SQLContext` class; supports `?`, `$1`, `$name`, and `:name` native `QueryParams` |
| Cold-start exploration & profiling | `lf.show(10)` / `lf.collectPreview({ limit: 10 })` / `df.profile()` / `df.describe()` | `lf.head(n)` stays lazy; `df.profile()` separates measured `stats` from heuristic `advisory`; `df.validate(contract)` + `diffProfile()` check quality & drift |
| Small summary / JSON / REPL preview | `df.toRows({ limit: 20 })` / `df.show()` / `col.get(i)` | `toRows()` defaults to `jsonSafe: true`; `col.get(-1)` supports negative indexing |
| Millions of rows → JS / binary packer | `df.toColumnar(cols?)` / `df.getStringView()` / `df.getTypedArray()` | Bulk columnar buffers (single memcpy, zero row objects); `DataFrame.fromColumns()` accepts packed `{ offsets, data, validity?, isUtf8? }` |
| Interactive API discovery | `help(topic?, { format: "json" })` / `df.help()` / `lf.help()` | Versioned JSON metadata generated from TS/JSDoc; works without loading the native binary |
| Point-in-polygon / proximity / line snapping | `SpatialIndex` (`matchPoints`, `nearest`), `PointIndex`, `LineIndex`, `df.allocateLineToPolygons(...)` | Parallel Rust `rstar` / `geo`; CRS-aware `projected` Euclidean & antimeridian-safe `geographic` Haversine |
| Geometry prep | `df.geometryBounds()`, `df.simplify()`, `df.polygonCentroids()`, `df.triangulatePolygons()` | Parallel WKB bounds, RDP/VW simplification, area-weighted centroids & guaranteed interior points |
| Regular-grid contours & zonal weights | `sampleGridBilinear()`, `lerpGridFrames()`, `isolinesFromGrid()`, `contoursFromGrid()`, `gridPolygonWeights()` | Pure-Rust marching squares, antimeridian-safe bilinear sampling, exact cell-to-polygon area weights (`cos(lat)` + sub-cell fallback), and `GridContourPolygons.triangulate()` in WASM |
| Network tracing / edge WASM | `NetworkGraph.fromWkb(...)` / `fromEdges(...)` → `.toCsr()` → `@cosmkiwi/edge-spatial-wasm` | ~16 B/edge `.graph.bin`; WASM exports `SpatialIndex`, `PointIndex`, `LineIndex`, `NetworkGraph`, `GridIsolines`, `GridContourPolygons.triangulate()`, and `gridPolygonWeights()` |

---

## Critical Gotchas

1. **Always dispose native handles with `using` (or `.dispose()`):** `LazyFrame`, `DataFrame`, `SpatialIndex`, `PointIndex`, `LineIndex`, and `NetworkGraph` hold Rust generational handles. `df.toColumnar()` returns independently owned JS buffers, so dispose `df` immediately after extracting.
2. **There is no `SQLContext` import:** Use `LazyFrame.sql(query, tables?, opts?)` for standalone/multi-table SQL, or `lf.sql(...)` / `df.sql(...)` where `self` refers to the receiver frame.
3. **Dirty / sparse CSV columns:** Pass `{ allStrings: true }` to `LazyFrame.scanCsv()` / `DataFrame.readCsv()` and cast explicitly in SQL with `TRY_CAST(col AS UINTEGER)`.
4. **Deterministic row order under Polars 2.x streaming:** Add an explicit `ORDER BY` including a unique tie-breaker column when deterministic output is required.
5. **Tiny latency-sensitive queries:** Pass `lf.collect({ engine: "in-memory" })` to avoid ~250 µs streaming setup overhead.
6. **Untrusted / LLM-generated SQL:** Pass `{ policy: "restricted", params }` for the fail-closed `sqlparser` AST gate and safe AST bind parameters.
7. **`@cosmkiwi/edge-spatial-wasm/web` for Bun & manual-init Web Workers:** The default `"@cosmkiwi/edge-spatial-wasm"` entrypoint resolves to `./bundler/` (no `initSync`). Import from `"@cosmkiwi/edge-spatial-wasm/web"` in Bun tests and manual-init Web Workers.

---

## Canonical Recipes

### 1. Zero-Row-Object Sorted-Run Packing

```ts
import { LazyFrame, type StringView, type TypedArrayResult } from "@cosmkiwi/bun-polars";

const { n, key, val } = (() => {
  using raw = LazyFrame.scanCsv("data.csv", { allStrings: true });
  using lf = raw.sql(
    `SELECT group_key, TRY_CAST(amount AS DOUBLE) AS amount FROM self ORDER BY group_key, amount`,
  );
  using df = lf.collect();
  const cols = df.toColumnar(["group_key", "amount"]);
  return {
    n: df.height,
    key: cols.group_key as StringView,
    val: (cols.amount as TypedArrayResult).data as Float64Array,
  };
})();

for (let i = 0; i < n; i++) {
  if (i === 0 || !key.equals(i, i - 1)) {
    const label = key.getOrEmpty(i);
    void label;
  }
  const v = val[i];
  void v;
}
```

### 2. Multi-Table Restricted SQL with Bind Parameters

```ts
import { LazyFrame } from "@cosmkiwi/bun-polars";

using orders = LazyFrame.scanParquet("orders.parquet");
using customers = LazyFrame.scanParquet("customers.parquet");
using query = LazyFrame.sql(
  `SELECT c.region, COUNT(*) AS n, SUM(o.total) AS revenue
   FROM orders o JOIN customers c ON o.cust_id = c.id
   WHERE o.total >= $min_total
   GROUP BY c.region ORDER BY c.region`,
  { orders, customers },
  { policy: "restricted", params: { min_total: 100 } },
);
using summary = query.collect();

summary.show(10);
const rows = summary.toRows({ limit: 50 });
void rows;
```

### 3. Regular-Grid Zonal Weights & GeoParquet 1.1.0 Metadata

```ts
import {
  DataFrame,
  gridPolygonWeights,
  readGeoParquetMeta,
  type GridSpec,
} from "@cosmkiwi/bun-polars";

const spec: GridSpec = {
  width: 161,
  height: 97,
  lonMin: 150.0,
  latMin: -52.0,
  dx: 0.25,
  dy: 0.25,
};

using catchments = DataFrame.readParquet("catchments.parquet");
using weights = gridPolygonWeights(spec, catchments, {
  geomCol: "geom",
  crsMode: "geographic",
});

// Write GeoParquet 1.1.0 with auto-computed bbox & geometry_types
catchments.writeParquet("catchments.geoparquet", {
  compression: "zstd",
  geo: { column: "geom" },
});
const meta = readGeoParquetMeta("catchments.geoparquet");
void weights;
void meta;
```

### 4. Spatial Allocation & Edge WASM `.graph.bin`

```ts
import { DataFrame, NetworkGraph, SpatialIndex } from "@cosmkiwi/bun-polars";

const idx = SpatialIndex.fromParquetCached("zones.parquet", {
  idCol: "zone_id",
  geomCol: "geom_wkb",
});
using lines = DataFrame.readParquet("pipes.parquet");
using weights = lines.allocateLineToPolygons(idx, {
  geomCol: "geom_wkb",
  mode: "weights",
  boundaryMode: "split",
  includeUnallocated: true,
  crsMode: "projected",
});

using graph = NetworkGraph.fromWkb(lines, {
  geomCol: "geom_wkb",
  snapToleranceMeters: 0.5,
  crsMode: "projected",
  openCol: "valve_open",
});
await Bun.write("dist/network.graph.bin", graph.toCsr());
void weights;
```
