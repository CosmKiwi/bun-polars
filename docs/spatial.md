# Geospatial Indexing, Line-to-Polygon Allocation & Triangulation

`@cosmkiwi/bun-polars` embeds `cosmkiwi-spatial-core` (an `rstar` R-Tree with per-polygon component leaves, `geo::BooleanOps` clipping, Haversine/Euclidean length, and parallel `geo` / `earcut` triangulation) running directly over Arrow **Binary ISO WKB / PostGIS EWKB** columns in Rust with Rayon parallelism.

---

## 1. Building & Caching a `SpatialIndex`

A `SpatialIndex` indexes a polygon/multipolygon WKB column into an R-Tree with prepared geometries for fast parallel point-in-polygon and geometry queries.

```ts
import { DataFrame, SpatialIndex } from "@cosmkiwi/bun-polars";

// From an in-memory DataFrame
using polygons = DataFrame.readParquet("data/regions.parquet", {
  columns: ["region_id", "geom_wkb"],
});
using idx = SpatialIndex.fromDataFrame(polygons, {
  idCol: "region_id",
  geomCol: "geom_wkb",
});
```

### Caching reference boundary layers across pipeline steps

`SpatialIndex.fromParquetCached()` caches the R-Tree in memory keyed by `(resolvedPath, idCol, geomCol, mtimeMs)` so shared boundary layers are indexed once per process:

```ts
const regionIdx = SpatialIndex.fromParquetCached("data/regions.parquet", {
  idCol: "region_id",
  geomCol: "geom_wkb",
});

// Do NOT call regionIdx.dispose() on cached instances; release all at shutdown:
SpatialIndex.clearCache();
```

---

## 2. Point-in-Polygon & Geometry Matching

### Matching `(x, y)` coordinate columns

```ts
using points = DataFrame.readParquet("data/sensors.parquet");
using matched = idx.matchPoints(points, "lon", "lat", "region_id");
// Appends nullable String column "region_id" (null when outside all polygons)
```

### Matching WKB geometries (`point | centroid | midpoint`)

```ts
using assets = DataFrame.readParquet("data/assets.parquet");
using tagged = idx.matchGeometries(assets, "geom_wkb", "region_id", "midpoint");
```

| Strategy | Behavior |
|---|---|
| `"point"` | Extracts the point coordinate from WKB `Point` geometries |
| `"centroid"` | Uses the geometry centroid (`Polygon`, `MultiPolygon`, `LineString`) |
| `"midpoint"` | Uses the midpoint along a `LineString` / `MultiLineString` |

---

## 3. Line Length & Non-Destructive Line-to-Polygon Allocation

### Parallel geometry length

```ts
// Geographic (EPSG:4326 lon/lat) -> Haversine meters
using withLen = lines.geometryLength("geom_wkb", "length_m", {
  crsMode: "geographic",
});

// Projected metric CRS (e.g. EPSG:2193, UTM) -> Euclidean meters
using withProjLen = lines.geometryLength("geom_wkb", "length_m", {
  crsMode: "projected",
});
```

### Apportioning lines across polygons (`allocateLineToPolygons`)

Splits or apportions linear assets (pipes, roads, cables) across intersecting polygons while preserving exact length conservation:

$$\sum L_{\text{allocated}} + L_{\text{unallocated}} = L_{\text{original}}$$

```ts
// Mode 1: "weights" — compact 1:N allocation table (no clipped WKB emitted)
using weights = lines.allocateLineToPolygons(idx, {
  geomCol: "geom_wkb",
  mode: "weights",              // "weights" | "clipped"
  boundaryMode: "split",        // "split" | "first" | "allow_overlap"
  includeUnallocated: true,     // emit remainder outside all polygons as polygon_id = null
  crsMode: "projected",         // "geographic" | "projected"
});

// Output columns:
// parent_row_idx (UInt32), polygon_id (String | null),
// allocated_length_m (Float64), weight (Float64), total_length_m (Float64)
```

```ts
// Mode 2: "clipped" — emits clipped WKB geometries + parent columns (default preserveParentColumns: true)
using clipped = lines.allocateLineToPolygons(idx, {
  geomCol: "geom_wkb",
  mode: "clipped",
  boundaryMode: "split",
  preserveParentColumns: true,
  crsMode: "projected",
});
```

### Boundary overlap modes

| `boundaryMode` | Behavior when two polygons overlap or share a boundary |
|---|---|
| `"split"` (default) | Divides shared overlap length equally (`1/k`) across overlapping polygons so total weight sums to `1.0` |
| `"first"` | Assigns overlapping segments deterministically to the first matching polygon |
| `"allow_overlap"` | Credits each overlapping polygon with its full intersection length (weights may sum > `1.0`) |

> **CRS & planar clipping note:** `geo::BooleanOps` clipping executes in 2D planar coordinate space even when `crsMode: "geographic"` measures resulting segment lengths via Haversine. For high-latitude or wide-extent datasets where planar-vs-geodesic boundary curvature matters, project inputs to a local metric CRS and pass `crsMode: "projected"`.

---

## 4. Tile Bounding-Box Clipping & GPU Polygon Triangulation

### Clipping WKB geometries to a bounding box

```ts
const bounds = [174.7, -41.35, 174.85, -41.25] as const; // [minX, minY, maxX, maxY]
using tile = df.clipToBounds("geom_wkb", bounds, "clipped_wkb");
```

### Parallel `earcut` polygon triangulation

Produces flat WebGL / Deck.gl-ready buffers directly from a WKB `Polygon` / `MultiPolygon` column:

```ts
const { vertices, indices, featureOffsets } = polygons.triangulatePolygons("geom_wkb");
// vertices:       Float64Array [x0, y0, x1, y1, ...]
// indices:        Uint32Array  triangle vertex indices
// featureOffsets: Uint32Array  index offset per input feature (length = height + 1)
```

---

## Quick API Reference

| Class / Method | Purpose |
|---|---|
| `SpatialIndex.fromDataFrame(df, { idCol, geomCol })` | Build R-Tree + prepared polygons from WKB column |
| `SpatialIndex.fromParquetCached(path, { idCol, geomCol })` | Process-cached R-Tree keyed by file mtime |
| `SpatialIndex.clearCache()` | Dispose all cached `SpatialIndex` instances |
| `idx.matchPoints(df, xCol, yCol, targetCol)` | Parallel point-in-polygon matching |
| `idx.matchGeometries(df, geomCol, targetCol, strategy?)` | Match WKB geometries (`"point" \| "centroid" \| "midpoint"`) |
| `df.geometryLength(geomCol, targetCol, { crsMode? })` | Parallel Haversine or Euclidean line length |
| `df.allocateLineToPolygons(idx, opts)` | Non-destructive line-to-polygon allocation (`weights` / `clipped`) |
| `df.clipToBounds(geomCol, [minX, minY, maxX, maxY], targetCol?)` | Clip WKB geometries to bounding box |
| `df.triangulatePolygons(geomCol)` | Parallel `earcut` triangulation → `{ vertices, indices, featureOffsets }` |
