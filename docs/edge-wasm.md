# Edge & Browser WASM (`@cosmkiwi/edge-spatial-wasm`)

`@cosmkiwi/edge-spatial-wasm` compiles the exact same `cosmkiwi-spatial-core` Rust crate to single-threaded `wasm32-unknown-unknown` (~820 KB raw `.wasm`, **zero `SharedArrayBuffer` / COOP-COEP requirements**).

Use `@cosmkiwi/bun-polars` offline in Bun to run Polars SQL and build compact binary artifacts (`.graph.bin` CSR graphs, packed WKB polygon buffers), then load those artifacts in **browsers or Cloudflare Workers** with `@cosmkiwi/edge-spatial-wasm` for sub-millisecond interactive queries.

```bash
bun add @cosmkiwi/edge-spatial-wasm
```

> **Subpath note (`bundler` vs `web`):** The default `"@cosmkiwi/edge-spatial-wasm"` entrypoint resolves to `./bundler/` (for Vite/esbuild/Cloudflare bundlers that instantiate `.wasm` automatically, without `initSync`). For **Bun tests**, **manual-init Web Workers**, or runtimes where you pass `ArrayBuffer`/`Uint8Array` bytes directly to `init()` / `initSync()`, import from **`"@cosmkiwi/edge-spatial-wasm/web"`**.

---

## 1. Interactive Network Tracing from `.graph.bin`

Load a `.graph.bin` artifact exported by `NetworkGraph.toCsr()` (e.g. from Cloudflare R2 or static assets) in `~1.4 ms` for 100k edges, and run live outage tracing (`~21 ms` full-graph 100k-edge Dijkstra trace; faster for bounded subgraphs), connected components, or Dijkstra shortest-path routing:

```ts
import init, { NetworkGraph } from "@cosmkiwi/edge-spatial-wasm";

// Call init() once per worker/page (in bundler setups with wasm support, init may be automatic)
await init();

const csrBytes = new Uint8Array(await (await fetch("/assets/network.graph.bin")).arrayBuffer());
const graph = NetworkGraph.fromBytes(csrBytes);

try {
  console.log(`Loaded ${graph.numNodes()} nodes, ${graph.numEdges()} edges`);

  // Upstream / downstream / both trace from seed node IDs
  const trace = JSON.parse(
    graph.traceJson(new Uint32Array([42]), "downstream", 2500, 100),
  ) as {
    isReachable: boolean[];
    hopCount: number[];
    networkDistanceM: (number | null)[];
  };

  // Connected components
  const components = JSON.parse(graph.connectedComponentsJson()) as {
    componentId: number[];
    componentSize: number[];
    isIsolated: boolean[];
  };

  // Least-cost Dijkstra shortest path
  const path = JSON.parse(graph.shortestPathJson(42, 99)) as {
    found: boolean;
    nodeIds: number[];
    edgeIndices: number[];
    totalCost: number | null;
  };
} finally {
  graph.free(); // release WASM linear memory
}
```

---

## 2. Point-in-Polygon Lookups (`SpatialIndex`)

Build an R-Tree in WASM from polygon IDs and packed WKB buffers (`offsets.length === ids.length + 1`, matching `col.toBinaryBuffers()`):

```ts
import init, { SpatialIndex } from "@cosmkiwi/edge-spatial-wasm";

await init();

const idx = SpatialIndex.fromWkb(polygonIds, wkbDataBytes, wkbOffsetsUint32);

try {
  // Single point lookup (returns string | undefined)
  const region = idx.lookupPoint(174.7762, -41.2865);

  // Batch lookup over flat Float64Arrays -> JSON (string | null)[]
  const matches = JSON.parse(
    idx.queryPointsJson(
      new Float64Array([174.7762, 174.7633]),
      new Float64Array([-41.2865, -36.8485]),
    ),
  ) as (string | null)[];

  // Nearest-polygon lookup with conservative geographic Haversine pruning
  const nearest = JSON.parse(
    idx.nearestJson(new Float64Array([174.78]), new Float64Array([-41.29]), 2500, "geographic"),
  ) as { ids: (string | null)[]; distances: (number | null)[] };
} finally {
  idx.free();
}
```

### Proximity Indexes in WASM (`PointIndex` & `LineIndex`)

```ts
import init, { PointIndex, LineIndex } from "@cosmkiwi/edge-spatial-wasm";

await init();

// PointIndex: nearest-neighbor & radius queries
const ptIdx = PointIndex.fromCoords(stopIds, stopLons, stopLats);
try {
  const near = JSON.parse(ptIdx.nearestJson(qLons, qLats, 1000, "geographic"));
  const within = JSON.parse(ptIdx.withinToleranceJson(qLons, qLats, 500, "geographic"));
} finally {
  ptIdx.free();
}

// LineIndex: per-segment R-Tree snapping with linear-referencing fraction
const lineIdx = LineIndex.fromWkb(lineIds, lineWkbData, lineWkbOffsets);
try {
  const snapped = JSON.parse(lineIdx.nearestJson(qLons, qLats, 100, "geographic"));
  // { lineIds, edgeIndices, distances, snapXs, snapYs, fractions }
} finally {
  lineIdx.free();
}
```

### Regular-Grid Contours & Interpolation in WASM (Zero-JSON, 60 FPS)

```ts
import init, {
  contourPolygonsFromGrid,
  isolinesFromGrid,
  lerpGridFrames,
  sampleGridBilinear,
} from "@cosmkiwi/edge-spatial-wasm";

await init();

// Interpolate two Float32Array frames smoothly in WASM linear memory
const mid = lerpGridFrames(frameA, frameB, 0.5);

// Bilinear point sample at a pinned coordinate (antimeridian-safe, NaN-masked)
const val = sampleGridBilinear(mid, 161, 97, 150.0, -52.0, 0.25, 0.25, 174.77, -41.29);

// Stitched marching-squares isolines (zero JSON; flat TypedArray getters)
const iso = isolinesFromGrid(mid, 161, 97, 150.0, -52.0, 0.25, 0.25, new Float32Array([1000, 1004, 1008]));
try {
  const vertices: Float32Array = iso.verticesF32; // or iso.vertices (Float64Array)
  const lineOffsets: Uint32Array = iso.lineOffsets;
  const levelValues: Float32Array = iso.levelValues;
} finally {
  iso.free();
}

// Watertight filled contour bands (zero JSON; flat ring buffers + optional earcut GPU mesh)
const bands = contourPolygonsFromGrid(mid, 161, 97, 150.0, -52.0, 0.25, 0.25, new Float32Array([0.5, 2, 5, 10, Infinity]));
try {
  const vertices: Float32Array = bands.verticesF32; // or bands.vertices (Float64Array)
  const ringOffsets: Uint32Array = bands.ringOffsets;
  const bandIndices: Uint32Array = bands.bandIndices;

  // Triangulate directly into a single GPU ARRAY_BUFFER + ELEMENT_ARRAY_BUFFER (preserving interior holes)
  const mesh = bands.triangulate();
  try {
    const meshVerts: Float32Array = mesh.verticesF32;
    const triIndices: Uint32Array = mesh.triangleIndices;
    const bandOffsets: Uint32Array = mesh.bandIndexOffsets; // drawElements slice per band
  } finally {
    mesh.free();
  }
} finally {
  bands.free();
}

// Sparse cell-to-polygon zonal weights from packed WKB polygons
const weights = gridPolygonWeights(161, 97, 150.0, -52.0, 0.25, 0.25, polyWkbData, polyWkbOffsets, "geographic");
try {
  const polyIndices: Uint32Array = weights.polygonIndices;
  const cellIndices: Uint32Array = weights.cellIndices;
  const areaWeights: Float64Array = weights.areaWeights;
} finally {
  weights.free();
}
```

---

## 3. Standalone WKB Clipping, Length & Triangulation

```ts
import init, {
  clipWkbToBounds,
  geometryLengthWkb,
  triangulatePolygonWkb,
} from "@cosmkiwi/edge-spatial-wasm";

await init();

// Clip a single WKB geometry to [minX, minY, maxX, maxY]
const clipped: Uint8Array | undefined = clipWkbToBounds(
  wkbBytes,
  174.7,
  -41.35,
  174.85,
  -41.25,
);

// Haversine ("geographic") or Euclidean ("projected") length in meters
const meters: number = geometryLengthWkb(lineWkbBytes, "geographic");

// On-the-fly earcut triangulation of a single WKB polygon
const tri = triangulatePolygonWkb(polyWkbBytes);
try {
  const vertices: Float64Array = tri.vertices;
  const indices: Uint32Array = tri.indices;
} finally {
  tri.free();
}
```

> **Tip:** For static polygon layers rendered in Deck.gl / WebGL, pre-triangulate offline in Bun via `df.triangulatePolygons()` so the browser spends 0 ms CPU. Reserve `triangulatePolygonWkb` for dynamic user-drawn or on-the-fly polygons.

---

## 4. End-to-End Edge Pattern: `bun-polars` → R2 → `hyparquet` → `@cosmkiwi/edge-spatial-wasm`

For 100 MB+ datasets on Cloudflare R2 where you want HTTP 206 Range pruning without bundling a SQL engine into a Worker:

### Step 1: Produce sorted, single-page row groups offline in Bun (`@cosmkiwi/bun-polars`)

```ts
import { LazyFrame } from "@cosmkiwi/bun-polars";

// Sort by your query/spatial keys and cap rowGroupSize <= 100_000 so numeric columns
// stay within Polars' 1 MB default data page (preserving zero-copy TypedArrays in hyparquet).
// Use "snappy" for R2 -> Cloudflare Worker CPU budgets (built into hyparquet, 0 extra deps),
// or "zstd" for direct browser downloads.
using raw = LazyFrame.scanParquet("data/zones.parquet");
raw
  .sql("SELECT zone_id, min_x, min_y, max_x, max_y, geom_wkb FROM self ORDER BY min_x, min_y, zone_id")
  .sinkParquet("dist/zones_snappy.parquet", {
    compression: "snappy",
    rowGroupSize: 50_000,
  });
```

### Step 2: Range-read in a Cloudflare Worker (`hyparquet`) and compute in WASM

```ts
import { parquetMetadataAsync, parquetScan, type AsyncBuffer, type FileMetaData } from "hyparquet";
import init, { SpatialIndex } from "@cosmkiwi/edge-spatial-wasm";

// Cache only parsed FileMetaData per immutable content-hashed R2 key (never cache raw row-group buffers at module scope).
const metaCache = new Map<string, FileMetaData>();

function packWkbColumn(wkbs: ArrayLike<Uint8Array | undefined>) {
  const offsets = new Uint32Array(wkbs.length + 1);
  let total = 0;
  for (let i = 0; i < wkbs.length; i++) {
    total += wkbs[i]?.byteLength ?? 0;
    offsets[i + 1] = total;
  }
  const data = new Uint8Array(total);
  for (let i = 0; i < wkbs.length; i++) {
    const w = wkbs[i];
    if (w && w.byteLength > 0) data.set(w, offsets[i]);
  }
  return { data, offsets };
}

export async function lookupZoneInWorker(bucket: R2Bucket, key: string, lon: number, lat: number) {
  await init();
  const head = await bucket.head(key);
  if (!head) return null;

  const file: AsyncBuffer = {
    byteLength: head.size,
    async slice(start, end = head.size) {
      const obj = await bucket.get(key, { range: { offset: start, length: end - start } });
      return obj ? obj.arrayBuffer() : new ArrayBuffer(0);
    },
  };

  let metadata = metaCache.get(key);
  if (!metadata) {
    metadata = await parquetMetadataAsync(file, { initialFetchSize: 1024 * 1024 });
    metaCache.set(key, metadata);
  }

  // Prune row groups via min/max stats without downloading min_x/max_x/min_y/max_y columns
  const scan = await parquetScan({
    file,
    metadata,
    columns: ["zone_id", "geom_wkb"],
    pruningFilter: {
      max_x: { $gte: lon },
      min_x: { $lte: lon },
      max_y: { $gte: lat },
      min_y: { $lte: lat },
    },
    parsers: { geometryFromBytes: (b) => b, geographyFromBytes: (b) => b },
    utf8: false, // keeps unannotated BYTE_ARRAY WKB as Uint8Array; String columns still decode as strings
  });

  for (const { rowStart, rowEnd } of scan.ranges) {
    const ids = (await scan.readColumn({ column: "zone_id", rowStart, rowEnd })) as string[];
    const wkbs = (await scan.readColumn({ column: "geom_wkb", rowStart, rowEnd })) as (Uint8Array | undefined)[];
    const { data, offsets } = packWkbColumn(wkbs);
    const idx = SpatialIndex.fromWkb(ids, data, offsets);
    try {
      const hit = idx.lookupPoint(lon, lat);
      if (hit !== undefined) return hit;
    } finally {
      idx.free();
    }
  }
  return null;
}
```

---

## Quick API Reference

| Export | Purpose |
|---|---|
| `NetworkGraph.fromBytes(csrBytes)` | Deserialize `.graph.bin` CSR buffer |
| `graph.numNodes()` / `graph.numEdges()` | Graph dimensions |
| `graph.traceReachableEdgeIds(seeds, dir, maxDist?, maxHops?)` | Zero-JSON `Uint32Array` of reachable edge indices |
| `graph.connectedComponentIds()` | Zero-JSON `Uint32Array` of per-edge component IDs |
| `graph.traceJson(seeds, dir, maxDist?, maxHops?)` | Reachability, hop count, network distance JSON |
| `graph.connectedComponentsJson()` | Component IDs, sizes, isolation flags JSON |
| `graph.shortestPathJson(fromNode, toNode)` | Shortest-path routing JSON |
| `SpatialIndex.fromWkb(ids, wkbData, offsets)` | Build R-Tree from packed WKB buffers |
| `idx.lookupPoint(x, y)` | Single point-in-polygon lookup |
| `idx.queryPointsJson(xs, ys)` | Batch point-in-polygon lookup JSON |
| `clipWkbToBounds(wkb, minX, minY, maxX, maxY)` | Clip single WKB geometry to bounding box |
| `geometryLengthWkb(wkb, crsMode)` | Haversine or Euclidean length in meters |
| `triangulatePolygonWkb(wkb)` | Triangulate single WKB polygon (`vertices`, `indices`) |
| `spatialCoreVersion()` / `isParallelEnabled()` | Build metadata (`isParallelEnabled()` is `false` on `wasm32`) |
