import { join } from "node:path";
import { DataFrame, LineIndex, NetworkGraph, SpatialIndex, liveHandleCount } from "../../packages/bun-polars/src/index";
import { DATA_DIR, timeBench, type BenchResult } from "./common";

const zonesPath = join(DATA_DIR, "zones.parquet");
const pointsPath = join(DATA_DIR, "points.parquet");
const linesPath = join(DATA_DIR, "lines.parquet");
const edgesPath = join(DATA_DIR, "network_edges.parquet");

interface JsPoly {
  id: string;
  minX: number;
  minY: number;
  maxX: number;
  maxY: number;
  ring: [number, number][];
}

function parseWkbPolygonJs(bytes: Uint8Array): [number, number][] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const nPts = view.getUint32(9, true);
  const ring: [number, number][] = new Array(nPts);
  let off = 13;
  for (let i = 0; i < nPts; i++) {
    ring[i] = [view.getFloat64(off, true), view.getFloat64(off + 8, true)];
    off += 16;
  }
  return ring;
}

function pointInRingJs(x: number, y: number, ring: [number, number][]): boolean {
  let inside = false;
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [xi, yi] = ring[i];
    const [xj, yj] = ring[j];
    const intersect = yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi;
    if (intersect) inside = !inside;
  }
  return inside;
}

export function runSpatialGraphSuite(): BenchResult[] {
  const results: BenchResult[] = [];
  const baselineHandles = liveHandleCount();

  // S1: Point-in-Polygon (250k points x 100 zones) — Rust rstar vs JS loop
  results.push(
    timeBench("spatial", "S1: Point-in-Polygon (250k x 100)", "bun-polars (Rust rstar)", () => {
      using zones = DataFrame.readParquet(zonesPath);
      using pts = DataFrame.readParquet(pointsPath, { columns: ["lon", "lat"] });
      using idx = SpatialIndex.fromDataFrame(zones, { idCol: "zone_id", geomCol: "geom" });
      using matched = idx.matchPoints(pts, "lon", "lat", "zone");
      const bufs = matched.getColumn("zone").toBinaryBuffers();
      let matchedCount = 0;
      if (!bufs.validity) {
        matchedCount = pts.height;
      } else {
        for (let i = 0; i < bufs.validity.length; i++) {
          if (bufs.validity[i] !== 0) matchedCount++;
        }
      }
      return { rows: matchedCount, checksum: matchedCount };
    }),
  );

  results.push(
    timeBench("spatial", "S1: Point-in-Polygon (250k x 100)", "JS baseline (ray-cast)", () => {
      using zones = DataFrame.readParquet(zonesPath);
      using pts = DataFrame.readParquet(pointsPath, { columns: ["lon", "lat"] });
      const zIds = zones.rows().map((r) => String(r.zone_id));
      const zBufs = zones.getColumn("geom").toBinaryBuffers();
      const offsets = zBufs.offsets as Uint32Array;
      const polys: JsPoly[] = [];
      for (let i = 0; i < zIds.length; i++) {
        const ring = parseWkbPolygonJs(zBufs.data.subarray(offsets[i], offsets[i + 1]));
        let minX = Infinity,
          minY = Infinity,
          maxX = -Infinity,
          maxY = -Infinity;
        for (const [x, y] of ring) {
          if (x < minX) minX = x;
          if (y < minY) minY = y;
          if (x > maxX) maxX = x;
          if (y > maxY) maxY = y;
        }
        polys.push({ id: zIds[i], minX, minY, maxX, maxY, ring });
      }
      const lons = pts.getColumn("lon").toTypedArray().data as Float64Array;
      const lats = pts.getColumn("lat").toTypedArray().data as Float64Array;
      let matchedCount = 0;
      for (let i = 0; i < lons.length; i++) {
        const x = lons[i];
        const y = lats[i];
        for (let p = 0; p < polys.length; p++) {
          const poly = polys[p];
          if (x >= poly.minX && x <= poly.maxX && y >= poly.minY && y <= poly.maxY) {
            if (pointInRingJs(x, y, poly.ring)) {
              matchedCount++;
              break;
            }
          }
        }
      }
      return { rows: matchedCount, checksum: matchedCount };
    }),
  );

  // S2: Line-to-Polygon Allocation & Clipping (50k lines x 100 zones)
  results.push(
    timeBench("spatial", "S2: Line-to-Polygon Clip (50k x 100)", "bun-polars (Rust geo)", () => {
      using zones = DataFrame.readParquet(zonesPath);
      using lines = DataFrame.readParquet(linesPath, { columns: ["geom"] });
      using idx = SpatialIndex.fromDataFrame(zones, { idCol: "zone_id", geomCol: "geom" });
      using alloc = lines.allocateLineToPolygons(idx, {
        geomCol: "geom",
        mode: "weights",
        boundaryMode: "split",
        includeUnallocated: true,
        crsMode: "geographic",
      });
      const shares = alloc.getColumn("share").toTypedArray().data as Float64Array;
      let sumShare = 0;
      for (let i = 0; i < shares.length; i++) sumShare += shares[i];
      return { rows: alloc.height, checksum: sumShare };
    }),
  );

  // S3: NetworkGraph (100k edges): build + valve-aware trace + flow accumulation + CSR roundtrip
  results.push(
    timeBench("spatial", "S3: Network Trace + Flow + CSR (100k)", "bun-polars (Rust CSR)", () => {
      using edges = DataFrame.readParquet(edgesPath);
      using net = NetworkGraph.fromEdges(edges, {
        fromCol: "from_node",
        toCol: "to_node",
        lengthCol: "length_m",
        openCol: "is_open",
        directed: true,
      });
      using tr = net.trace({ seeds: [0], direction: "downstream" });
      using flow = net.accumulateFlow(edges, { demandCol: "demand", cycleHandling: "break" });
      const csr = net.toCsr();
      using restored = NetworkGraph.fromCsr(csr);
      const reach = tr.getColumn("is_reachable").toTypedArray().data as Uint8Array;
      let reachCount = 0;
      for (let i = 0; i < reach.length; i++) reachCount += reach[i];
      const cum = flow.getColumn("cumulative_demand").toTypedArray().data as Float64Array;
      return { rows: reachCount, checksum: cum[0] + restored.toCsr().byteLength };
    }),
  );

  results.push(
    timeBench("spatial", "S3: Network Trace + Flow + CSR (100k)", "JS baseline (BFS)", () => {
      using edges = DataFrame.readParquet(edgesPath);
      const from = edges.getColumn("from_node").toTypedArray().data as Uint32Array;
      const to = edges.getColumn("to_node").toTypedArray().data as Uint32Array;
      const open = edges.getColumn("is_open").toTypedArray().data as Uint8Array;
      const n = from.length;
      const adj: [number, number][][] = Array.from({ length: n + 1 }, () => []);
      for (let i = 0; i < n; i++) {
        if (open[i]) adj[from[i]].push([to[i], i]);
      }
      const visited = new Uint8Array(n + 1);
      const edgeReach = new Uint8Array(n);
      const queue: number[] = [0];
      visited[0] = 1;
      let head = 0;
      let reachCount = 0;
      while (head < queue.length) {
        const u = queue[head++];
        for (const [v, ei] of adj[u]) {
          if (!edgeReach[ei]) {
            edgeReach[ei] = 1;
            reachCount++;
          }
          if (!visited[v]) {
            visited[v] = 1;
            queue.push(v);
          }
        }
      }
      return { rows: reachCount, checksum: reachCount };
    }),
  );

  // S4: LineIndex Snap (50k points x 50k lines, geographic Haversine with 5 km cutoff)
  results.push(
    timeBench("spatial", "S4: LineIndex Snap (50k x 50k lines)", "bun-polars (Rust rstar)", () => {
      using lines = DataFrame.readParquet(linesPath, { columns: ["id", "geom"] });
      using pts = DataFrame.readParquet(pointsPath, { columns: ["lon", "lat"], nRows: 50_000 });
      using lineIdx = LineIndex.fromWkb(lines, { idCol: "id", geomCol: "geom" });
      const xs = pts.getTypedArray("lon").data as Float64Array;
      const ys = pts.getTypedArray("lat").data as Float64Array;
      const snapped = lineIdx.nearest(xs, ys, { maxDistanceMeters: 5_000, crsMode: "geographic" });
      let matchedCount = 0;
      for (let i = 0; i < snapped.lineIds.length; i++) {
        if (snapped.lineIds[i] !== null) matchedCount++;
      }
      return { rows: matchedCount, checksum: matchedCount };
    }),
  );

  if (liveHandleCount() !== baselineHandles) {
    throw new Error(`Handle leak in 03-spatial-graph: expected ${baselineHandles}, got ${liveHandleCount()}`);
  }

  return results;
}

if (import.meta.main) {
  console.log(JSON.stringify(runSpatialGraphSuite(), null, 2));
}
