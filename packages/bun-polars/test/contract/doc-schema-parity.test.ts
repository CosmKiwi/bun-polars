import { describe, expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import {
  DataFrame,
  NetworkGraph,
  SpatialIndex,
  contoursFromGrid,
  gridPolygonWeights,
  isolinesFromGrid,
  liveHandleCount,
  type GridSpec,
} from "../../src/index.js";

const REPO_ROOT = path.resolve(import.meta.dir, "../../../..");

function wkbPolygon(ring: readonly [number, number][]): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 4 + 4 + ring.length * 16);
  const v = new DataView(buf);
  v.setUint8(0, 1);
  v.setUint32(1, 3, true);
  v.setUint32(5, 1, true);
  v.setUint32(9, ring.length, true);
  for (let i = 0; i < ring.length; i++) {
    v.setFloat64(13 + i * 16, ring[i][0], true);
    v.setFloat64(21 + i * 16, ring[i][1], true);
  }
  return new Uint8Array(buf);
}

function wkbLine(coords: readonly [number, number][]): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 4 + coords.length * 16);
  const v = new DataView(buf);
  v.setUint8(0, 1);
  v.setUint32(1, 2, true);
  v.setUint32(5, coords.length, true);
  for (let i = 0; i < coords.length; i++) {
    v.setFloat64(9 + i * 16, coords[i][0], true);
    v.setFloat64(17 + i * 16, coords[i][1], true);
  }
  return new Uint8Array(buf);
}

describe("v0.3.1 Doc-Schema Parity Contract", () => {
  test("docs/spatial.md and docs/network-graphs.md match actual runtime output column names", () => {
    const baseline = liveHandleCount();
    const spatialDoc = fs.readFileSync(path.join(REPO_ROOT, "docs/spatial.md"), "utf8");
    const networkDoc = fs.readFileSync(path.join(REPO_ROOT, "docs/network-graphs.md"), "utf8");
    const wasmDoc = fs.readFileSync(path.join(REPO_ROOT, "docs/edge-wasm.md"), "utf8");

    // Stale A* claim must not regress into docs
    expect(networkDoc).not.toContain("A*");
    expect(wasmDoc).not.toContain("A*");

    {
      using polysDf = DataFrame.fromColumns({
        poly_id: ["p0"],
        geom: [
          wkbPolygon([
            [0, 0],
            [10, 0],
            [10, 10],
            [0, 10],
            [0, 0],
          ]),
        ],
      });
      using linesDf = DataFrame.fromColumns({
        line_id: ["l0"],
        geom: [wkbLine([[2, 2], [8, 2]])],
      });
      using idx = SpatialIndex.fromDataFrame(polysDf, { idCol: "poly_id", geomCol: "geom" });

      // 1. allocateLineToPolygons modes
      using wMode = linesDf.allocateLineToPolygons(idx, {
        geomCol: "geom",
        mode: "weights",
        crsMode: "projected",
      });
      expect(wMode.columns).toEqual(["row_idx", "poly_id", "allocated_m", "share"]);
      for (const col of wMode.columns) {
        expect(spatialDoc).toContain(col);
      }

      using cMode = linesDf.allocateLineToPolygons(idx, {
        geomCol: "geom",
        mode: "clipped",
        preserveParentColumns: false,
        crsMode: "projected",
      });
      expect(cMode.columns).toEqual([
        "row_idx",
        "poly_id",
        "clipped_length_m",
        "share",
        "clipped_geom",
      ]);
      for (const col of cMode.columns) {
        expect(spatialDoc).toContain(col);
      }

      using dMode = linesDf.allocateLineToPolygons(idx, {
        geomCol: "geom",
        mode: "dominant",
        crsMode: "projected",
      });
      expect(dMode.columns).toEqual(["row_idx", "poly_id", "allocated_m", "share"]);

      // 2. NetworkGraph output columns
      using edgesDf = DataFrame.fromColumns({
        from_node: new Uint32Array([0, 1]),
        to_node: new Uint32Array([1, 2]),
        length_m: new Float64Array([10, 20]),
        demand_lps: new Float64Array([5, 3]),
      });
      using graph = NetworkGraph.fromEdges(edgesDf, {
        fromCol: "from_node",
        toCol: "to_node",
        lengthCol: "length_m",
        directed: true,
      });

      using comps = graph.connectedComponents();
      expect(comps.columns).toEqual([
        "edge_idx",
        "component_id",
        "component_size",
        "is_isolated",
      ]);
      for (const col of comps.columns) {
        expect(networkDoc).toContain(col);
      }

      using tr = graph.trace({ seeds: [0], direction: "downstream" });
      expect(tr.columns).toEqual([
        "edge_idx",
        "is_reachable",
        "hop_count",
        "network_distance_m",
      ]);
      for (const col of tr.columns) {
        expect(networkDoc).toContain(col);
      }

      using flow = graph.accumulateFlow(edgesDf, { demandCol: "demand_lps" });
      expect(flow.columns).toEqual([
        "edge_idx",
        "cumulative_demand_lps",
        "upstream_edge_count",
      ]);
      for (const col of flow.columns) {
        expect(networkDoc).toContain(col);
      }

      // 3. Grid primitives output columns
      const spec: GridSpec = { width: 3, height: 3, lonMin: 0, latMin: 0, dx: 1, dy: 1 };
      const grid = new Float32Array([0, 1, 2, 1, 5, 1, 2, 1, 0]);
      using iso = isolinesFromGrid(grid, spec, [2.0]);
      expect(iso.columns).toEqual(["level", "geom_wkb"]);
      using bands = contoursFromGrid(grid, spec, [1.0, 4.0, Number.POSITIVE_INFINITY]);
      expect(bands.columns).toEqual(["band_idx", "min_value", "max_value", "geom_wkb"]);
      using gpw = gridPolygonWeights(spec, polysDf, { geomCol: "geom", crsMode: "projected" });
      expect(gpw.columns).toEqual(["polygon_idx", "cell_idx", "area_weight"]);
      for (const col of gpw.columns) {
        expect(spatialDoc).toContain(col);
      }
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });
});
