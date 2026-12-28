# Network Connectivity, Tracing, Flow & `.graph.bin` Export

`NetworkGraph` exposes `cosmkiwi-spatial-core`'s native cached-CSR connectivity engine for utility networks, road/transit graphs, and entity graphs — plus compact binary **Compressed Sparse Row (`.graph.bin`)** serialization for zero-overhead loading in `@cosmkiwi/edge-spatial-wasm`.

---

## 1. Building a `NetworkGraph`

### Option A: From explicit topology (`fromEdges`)

Use `fromEdges` when your dataset already has node IDs (`from_node`, `to_node`) and an edge weight/length column:

```ts
import { DataFrame, NetworkGraph } from "@cosmkiwi/bun-polars";

using edges = DataFrame.fromColumns({
  from_node: new Uint32Array([0, 1, 2, 1]),
  to_node: new Uint32Array([1, 2, 3, 4]),
  length_m: new Float64Array([120, 85, 60, 45]),
  is_open: [true, true, false, true], // optional valve/switch column
});

using graph = NetworkGraph.fromEdges(edges, {
  fromCol: "from_node",
  toCol: "to_node",
  lengthCol: "length_m",
  openCol: "is_open", // edges with false block traversal in trace()
  directed: true,     // default: true on fromEdges (false on fromWkb)
});
```

### Option B: By spatially snapping WKB `LineString` endpoints (`fromWkb`)

When working with raw GIS line layers without explicit node IDs, `fromWkb` snaps endpoints within `snapToleranceMeters` using an R-Tree and computes edge lengths automatically:

```ts
using pipes = DataFrame.readParquet("data/water_mains.parquet");

using graph = NetworkGraph.fromWkb(pipes, {
  geomCol: "geom_wkb",
  snapToleranceMeters: 0.5,
  crsMode: "projected", // "geographic" (EPSG:4326) | "projected" (metric)
  openCol: "valve_open",
  directed: false,
});
```

---

## 2. Connected Components

Assigns every edge a deterministic `component_id`, `component_size`, and `is_isolated` flag:

```ts
using comps = graph.connectedComponents();
// Columns: edge_idx (UInt32), component_id (UInt32), component_size (UInt32), is_isolated (Boolean)

// Join back to the original edge table via SQL or extract directly
const { component_id, component_size } = comps.toColumnar();
```

---

## 3. Switch-Aware Tracing (Upstream / Downstream / Both)

Traces reachability, hop count, and shortest network distance from one or more seed node IDs, respecting `openCol` valves/switches:

```ts
using trace = graph.trace({
  seeds: [0],
  direction: "downstream",   // "downstream" | "upstream" | "both"
  maxDistanceMeters: 5000,   // optional distance cap
  maxHops: 50,               // optional hop cap
});

// Columns:
// edge_idx (UInt32), is_reachable (Boolean),
// hop_count (Int32, -1 if unreachable), network_distance_m (Float64 | null)
```

---

## 4. Downstream Flow Accumulation

Propagates per-edge demand (e.g., customer load, runoff, traffic volume) downstream in topological order. Requires a **directed** graph (`directed: true`) and finite demand values:

```ts
using flow = graph.accumulateFlow(edges, {
  demandCol: "demand_lps",
  cycleHandling: "break", // "break" | "error"
});

// Columns:
// edge_idx (UInt32), cumulative_demand_lps (Float64, named `cumulative_<demandCol>`),
// upstream_edge_count (UInt32)
```

- **Flow-conservation invariant:** At any fan-out node with `k` outgoing DAG edges, incoming `node_demand` splits evenly (`node_demand / k`) across each outgoing edge before adding that edge's local demand — so total demand arriving at all sink nodes (`out_degree == 0`) equals the sum of all open-edge local demands.
- **SCC cycle breaking (`cycleHandling: "break"`):** Computes strongly connected components (iterative Tarjan SCC) and deterministically breaks intra-SCC back-edges (preferring entry nodes with external inflows, ascending `edge_idx`). Broken back-edges keep their own demand and pre-credit their target node so upstream demand entering a cycle flows cleanly into all downstream DAG branches.

---

## 5. Least-Cost Shortest Path (Dijkstra)

Routes between two node IDs using edge `length_m` by default, or any custom numeric `costCol` from a DataFrame:

```ts
// Default cost: edge length_m
const path = graph.shortestPath(0, 3);
if (path) {
  console.log(path.nodeIds, path.edgeIndices, path.totalCost);
}

// Custom cost column (e.g. travel time or hydraulic resistance)
const fastest = graph.shortestPath(0, 3, {
  df: edges,
  costCol: "travel_time_s",
});
```

---

## 6. Exporting `.graph.bin` (CSR) for Edge / Browser WASM

Serialize any `NetworkGraph` to a compact binary CSR artifact (`CKGR` header, ~16 bytes/edge + ~4 bytes/node) for instant loading in Cloudflare Workers or browsers via `@cosmkiwi/edge-spatial-wasm`:

```ts
// Offline build step (Bun)
const csrBytes: Uint8Array = graph.toCsr();
await Bun.write("dist/network.graph.bin", csrBytes);

// Reload natively in Bun if needed
using reloaded = NetworkGraph.fromCsr(csrBytes);
```

See [Edge & Browser WASM](./edge-wasm.md) for loading `network.graph.bin` in browsers and Cloudflare Workers.

---

## Quick API Reference

| Method | Purpose |
|---|---|
| `NetworkGraph.fromEdges(df, opts)` | Build graph from `fromCol` / `toCol` / `lengthCol` (+ optional `openCol`, `directed`) |
| `NetworkGraph.fromWkb(df, opts)` | Build graph by spatially snapping WKB `LineString` endpoints |
| `NetworkGraph.fromCsr(bytes)` | Deserialize binary CSR `.graph.bin` buffer |
| `graph.connectedComponents()` | Returns `DataFrame` (`edge_idx`, `component_id`, `component_size`, `is_isolated`) |
| `graph.trace(opts)` | Switch-aware upstream/downstream/both reachability & distance |
| `graph.accumulateFlow(df, opts)` | Topological downstream demand accumulation (`edge_idx`, `cumulative_<demandCol>`, `upstream_edge_count`; requires `directed: true`) |
| `graph.shortestPath(from, to, cost?)` | Dijkstra routing returning `{ nodeIds, edgeIndices, totalCost } \| null` |
| `graph.toCsr()` | Serialize to compact `.graph.bin` `Uint8Array` for edge WASM |
