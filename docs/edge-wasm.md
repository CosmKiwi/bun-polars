# Edge & Browser WASM (`@cosmkiwi/edge-spatial-wasm`)

`@cosmkiwi/edge-spatial-wasm` compiles the exact same `cosmkiwi-spatial-core` Rust crate to single-threaded `wasm32-unknown-unknown` (~369 KB packaged, ~657 KB raw `.wasm`, **zero `SharedArrayBuffer` / COOP-COEP requirements**).

Use `@cosmkiwi/bun-polars` offline in Bun to run Polars SQL and build compact binary artifacts (`.graph.bin` CSR graphs, packed WKB polygon buffers), then load those artifacts in **browsers or Cloudflare Workers** with `@cosmkiwi/edge-spatial-wasm` for sub-millisecond interactive queries.

```bash
bun add @cosmkiwi/edge-spatial-wasm
```

---

## 1. Interactive Network Tracing from `.graph.bin`

Load a `.graph.bin` artifact exported by `NetworkGraph.toCsr()` (e.g. from Cloudflare R2 or static assets) and run live outage tracing, connected components, or A* routing in ~1 ms for 100k edges:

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

  // Least-cost A* shortest path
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
} finally {
  idx.free();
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

// On-the-fly earcutr triangulation of a single WKB polygon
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

## Quick API Reference

| Export | Purpose |
|---|---|
| `NetworkGraph.fromBytes(csrBytes)` | Deserialize `.graph.bin` CSR buffer |
| `graph.numNodes()` / `graph.numEdges()` | Graph dimensions |
| `graph.traceJson(seeds, dir, maxDist?, maxHops?)` | Reachability, hop count, network distance JSON |
| `graph.connectedComponentsJson()` | Component IDs, sizes, isolation flags JSON |
| `graph.shortestPathJson(fromNode, toNode)` | A* shortest path JSON |
| `SpatialIndex.fromWkb(ids, wkbData, offsets)` | Build R-Tree from packed WKB buffers |
| `idx.lookupPoint(x, y)` | Single point-in-polygon lookup |
| `idx.queryPointsJson(xs, ys)` | Batch point-in-polygon lookup JSON |
| `clipWkbToBounds(wkb, minX, minY, maxX, maxY)` | Clip single WKB geometry to bounding box |
| `geometryLengthWkb(wkb, crsMode)` | Haversine or Euclidean length in meters |
| `triangulatePolygonWkb(wkb)` | Triangulate single WKB polygon (`vertices`, `indices`) |
| `spatialCoreVersion()` / `isParallelEnabled()` | Build metadata (`isParallelEnabled()` is `false` on `wasm32`) |
