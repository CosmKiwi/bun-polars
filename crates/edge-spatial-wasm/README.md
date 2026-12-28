# `@cosmkiwi/edge-spatial-wasm`

Single-threaded WebAssembly (`wasm32`) geospatial indexing, proximity snapping, geometry prep, GPU triangulation, regular-grid marching-squares contours, and native CSR network tracing (`.graph.bin`) for **Cloudflare Workers**, **browsers / Web Workers**, and **Bun**.

- **Zero `SharedArrayBuffer` / COOP-COEP requirement** (`parallel` disabled on `wasm32`)
- **Zero C/C++ runtime dependencies** (pure Rust `cosmkiwi-spatial-core`: `rstar`, `geo` / `earcut`, native CSR)
- **Dual ESM entrypoints:** default `@cosmkiwi/edge-spatial-wasm` (`bundler`) and `@cosmkiwi/edge-spatial-wasm/web` (`init()` / `initSync()` for Web Workers and Bun tests)

## Installation

```bash
bun add @cosmkiwi/edge-spatial-wasm
# or: npm install @cosmkiwi/edge-spatial-wasm
```

## Quick Start

### Bundlers (Vite, Wrangler, esbuild)

```ts
import {
  NetworkGraph,
  SpatialIndex,
  PointIndex,
  LineIndex,
  contourPolygonsFromGrid,
  isolinesFromGrid,
  sampleGridBilinear,
} from "@cosmkiwi/edge-spatial-wasm";

// 1. Deserialize a prebuilt CSR .graph.bin (~1.5 ms for 100k edges)
const net = NetworkGraph.fromBytes(csrBytes);
const reachableEdgeIds = net.traceReachableEdgeIds(new Uint32Array([0]), "downstream", null, null);
net.free();

// 2. Filled contour bands -> GPU-ready earcut triangles (single ARRAY_BUFFER + ELEMENT_ARRAY_BUFFER)
const contours = contourPolygonsFromGrid(gridF32, 161, 97, 150.0, -52.0, 0.25, 0.25, thresholds);
const mesh = contours.triangulate();
// mesh.verticesF32 (Float32Array), mesh.triangleIndices (Uint32Array), mesh.bandIndexOffsets (Uint32Array)
mesh.free();
contours.free();
```

### Browser Web Workers & Bun (`@cosmkiwi/edge-spatial-wasm/web`)

```ts
import init, { isolinesFromGrid, contourPolygonsFromGrid } from "@cosmkiwi/edge-spatial-wasm/web";

await init(); // or initSync({ module: wasmBytes }) in Bun / Node tests
const iso = isolinesFromGrid(gridF32, 161, 97, 150.0, -52.0, 0.25, 0.25, new Float32Array([996, 1000, 1004]));
const verts = iso.verticesF32; // Float32Array ready for Transferable handoff
iso.free();
```

## Documentation

- Full Edge & WASM guide: [docs/edge-wasm.md](https://github.com/CosmKiwi/bun-polars/blob/main/docs/edge-wasm.md)
- Repository & benchmarks: [CosmKiwi/bun-polars](https://github.com/CosmKiwi/bun-polars)

## License

MIT
