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
  mode: "weights",              // "weights" | "clipped" | "dominant"
  boundaryMode: "split",        // "split" | "first" | "allow_overlap"
  includeUnallocated: true,     // emit remainder outside all polygons as poly_id = null
  crsMode: "projected",         // "geographic" | "projected"
});

// Output columns ("weights" mode):
// row_idx (UInt32), poly_id (String | null),
// allocated_m (Float64), share (Float64)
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

// Appended columns ("clipped" mode):
// row_idx (UInt32), poly_id (String | null),
// clipped_length_m (Float64), share (Float64), clipped_geom (Binary | null)
```

```ts
// Mode 3: "dominant" — 1:1 winning polygon per input row (deterministic lexicographical tie-break)
using dominant = lines.allocateLineToPolygons(idx, {
  geomCol: "geom_wkb",
  mode: "dominant",
  crsMode: "projected",
});

// Output columns ("dominant" mode, 1:1 with input rows):
// row_idx (UInt32), poly_id (String | null), allocated_m (Float64), share (Float64)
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

## 5. Spatial Proximity Indexes (`PointIndex`, `SpatialIndex.nearest`, `LineIndex`)

All three proximity indexes use `rstar` R-Trees with CRS-aware distance kernels:
- **`projected`**: Exact Euclidean AABB lower bounds and planar distance.
- **`geographic`** (default): Mathematically conservative Haversine AABB lower bounds (`cos(max(|lat_min|, |lat_max|))` with antimeridian split-envelope wrapping across `±180°`) and exact spherical Haversine distance in meters.

### Nearest-point & radius lookups (`PointIndex`)

```ts
import { DataFrame, PointIndex } from "@cosmkiwi/bun-polars";

using stops = DataFrame.readParquet("stops.parquet");
using ptIdx = PointIndex.fromCoords(stops, { idCol: "stop_id", xCol: "lon", yCol: "lat" });
// Or from WKB: PointIndex.fromWkb(stops, { idCol: "stop_id", geomCol: "geom_wkb" })
// Or mtime-cached from Parquet: PointIndex.fromParquetCached("stops.parquet", { ... })

// Fast flat TypedArray batch query (null / NaN sentinels on no-match)
const { ids, distances } = ptIdx.nearest(xs, ys, {
  maxDistanceMeters: 1_000,
  crsMode: "geographic",
});

// Many-to-many radius search
const within = ptIdx.withinTolerance(xs, ys, 500, { crsMode: "geographic" });
// { queryIndices: Uint32Array, targetIds: string[], distances: Float64Array }

// Or append directly onto a DataFrame
using enriched = ptIdx.matchNearest(df, "lon", "lat", {
  targetCol: "nearest_stop",
  distanceCol: "stop_dist_m",
  maxDistanceMeters: 1_000,
});
```

### Nearest-polygon lookup (`SpatialIndex.nearest`)

Returns distance `0` for points inside a polygon, and exact distance to the nearest exterior or interior-hole edge otherwise:

```ts
const nearestZones = zoneIdx.nearest(xs, ys, {
  maxDistanceMeters: 2_500,
  crsMode: "geographic",
});
// Or DataFrame helper:
using withNearest = zoneIdx.matchNearest(df, "lon", "lat", {
  targetCol: "nearest_zone",
  distanceCol: "zone_dist_m",
});
```

### Linear snapping & decoupled network association (`LineIndex`)

Indexes individual line segments for tight AABB pruning on curved roads, pipes, and rivers, returning exact snapped coordinates `(snapXs, snapYs)`, multipart linear-referencing `fractions` (`0.0..=1.0`), and original `edgeIndices` (`row_idx`) so demand points can be snapped to `NetworkGraph` edges without mutating the graph:

```ts
import { LineIndex } from "@cosmkiwi/bun-polars";

using lineIdx = LineIndex.fromWkb(pipes, { idCol: "pipe_id", geomCol: "geom_wkb" });
using snapped = lineIdx.matchNearest(meters, "lon", "lat", {
  crsMode: "geographic",
  maxDistanceMeters: 50,
});

// Aggregate snapped demand per edge_idx and feed directly into NetworkGraph.accumulateFlow()
using edgeDemand = snapped.sql(
  `SELECT edge_idx, SUM(demand) AS total_demand FROM self GROUP BY edge_idx ORDER BY edge_idx`,
);
```

---

## 6. Regular-Grid Raster Contours & Interpolation (`grid`)

Pure-Rust marching squares and grid interpolation over flat row-major `Float32Array` grids (zero GDAL, identical math in native `bun:ffi` and `@cosmkiwi/edge-spatial-wasm`):

```ts
import {
  contoursFromGrid,
  isolinesFromGrid,
  lerpGridFrames,
  sampleGridBilinear,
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

// Bilinear sampling (antimeridian-aware, NaN-masked) & linear frame interpolation
const values = sampleGridBilinear(gridA, spec, new Float64Array([174.77]), new Float64Array([-41.29]));
const midFrame = lerpGridFrames(gridA, gridB, 0.5);

// Stitched isolines -> DataFrame (level: Float32, geom_wkb: Binary)
using iso = isolinesFromGrid(midFrame, spec, [996, 1000, 1004, 1008, 1012]);

// Watertight filled contour bands -> DataFrame (band_idx, min_value, max_value, geom_wkb)
// Compatible directly with SpatialIndex, df.simplify(), and df.triangulatePolygons()
using bands = contoursFromGrid(midFrame, spec, [0.5, 2, 5, 10, 20, 50, Number.POSITIVE_INFINITY]);

// Exact cell-to-polygon area weights (cos(lat) geographic weighting, ±360° antimeridian wrap, sub-cell fallback)
using weights = gridPolygonWeights(spec, catchmentsDf, {
  geomCol: "geom",
  crsMode: "geographic",
});
// Output columns: polygon_idx (UInt32), cell_idx (UInt32), area_weight (Float64, sums to 1.0 per polygon)
```

---

## 7. GeoParquet 1.1.0 `geo` Metadata

Opt-in GeoParquet 1.1.0 footer metadata on `df.writeParquet()` and `lf.sinkParquet()`, plus footer-only inspection via `readGeoParquetMeta()` (zero row-group reads):

```ts
import { DataFrame, readGeoParquetMeta } from "@cosmkiwi/bun-polars";

// Auto-computes bbox and geometry_types in parallel over the WKB column when omitted
df.writeParquet("catchments.geoparquet", {
  compression: "zstd",
  geo: { column: "geom" }, // omit crs for OGC:CRS84 default, pass PROJJSON object, or null for unknown CRS
});

const meta = readGeoParquetMeta("catchments.geoparquet");
// { version: "1.1.0", primary_column: "geom", columns: { geom: { encoding: "WKB", geometry_types: [...], bbox: [...] } } }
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
| `idx.nearest(xs, ys, opts?)` / `idx.matchNearest(df, xCol, yCol, opts?)` | Nearest-polygon lookup with exact hole/edge distance |
| `PointIndex.fromCoords` / `fromWkb` / `fromParquetCached` | R-Tree point proximity index (`nearest`, `withinTolerance`, `matchNearest`) |
| `LineIndex.fromWkb` / `fromParquetCached` | Per-segment R-Tree line snapping (`nearest`, `withinTolerance`, `matchNearest` → `edge_idx`, `snap_x`, `snap_y`, `fraction`) |
| `sampleGridBilinear` / `lerpGridFrames` | Antimeridian-safe bilinear grid sampling and frame interpolation (`Float32Array`) |
| `isolinesFromGrid` / `contoursFromGrid` | Pure-Rust marching squares stitched isolines & watertight filled contour polygons (WKB `DataFrame`) |
| `df.geometryBounds(geomCol)` | Parallel WKB bounding boxes → `{ minX, minY, maxX, maxY }` |
| `df.simplify(geomCol, tol, opts?)` | Parallel RDP / Visvalingam-Whyatt WKB simplification |
| `df.polygonCentroids(geomCol, opts?)` | Parallel area-weighted centroids or guaranteed interior points |
| `df.geometryLength(geomCol, targetCol, { crsMode? })` | Parallel Haversine or Euclidean line length |
| `df.allocateLineToPolygons(idx, opts)` | Non-destructive line-to-polygon allocation (`weights` / `clipped` / `dominant`) |
| `df.clipToBounds(geomCol, [minX, minY, maxX, maxY], targetCol?)` | Clip WKB geometries to bounding box |
| `df.triangulatePolygons(geomCol)` | Parallel `earcut` triangulation → `{ vertices, indices, featureOffsets }` |
