import { describe, expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import { DataFrame, NetworkGraph, liveHandleCount } from "../../src/index";
import { wkbLineString } from "./wkb-helper";

describe("Spatial engine: NetworkGraph connectivity, tracing, flow, A*, and CSR", () => {
  test("topological graph supports valve-aware trace, flow accumulation, shortestPath, and CSR round-trip", () => {
    const baseline = liveHandleCount();

    {
      // Directed tree: 0 -> 1 -> 2 -> 3, branch 4 -> 2; valve closed on edge 2 (2 -> 3)
      using edges = DataFrame.fromColumns({
        from_node: new Uint32Array([0, 1, 2, 4]),
        to_node: new Uint32Array([1, 2, 3, 2]),
        length_m: [10.0, 20.0, 30.0, 15.0],
        is_open: [true, true, false, true],
        demand: [1.0, 2.0, 3.0, 4.0],
      });

      using netClosed = NetworkGraph.fromEdges(edges, {
        fromCol: "from_node",
        toCol: "to_node",
        lengthCol: "length_m",
        openCol: "is_open",
        directed: true,
      });

      using tr = netClosed.trace({ seeds: [0], direction: "downstream" });
      expect(tr.rows().map((r) => r.is_reachable)).toEqual([true, true, false, false]);
      expect(tr.rows().map((r) => r.hop_count)).toEqual([1, 2, -1, -1]);

      // Open network for full flow accumulation + shortest path + CSR export
      using netOpen = NetworkGraph.fromEdges(edges, {
        fromCol: "from_node",
        toCol: "to_node",
        lengthCol: "length_m",
        directed: true,
      });

      using flow = netOpen.accumulateFlow(edges, {
        demandCol: "demand",
        cycleHandling: "error",
      });
      expect(flow.rows().map((r) => r.cumulative_demand)).toEqual([1, 3, 10, 4]);
      expect(flow.rows().map((r) => r.upstream_edge_count)).toEqual([0, 1, 3, 0]);

      const sp = netOpen.shortestPath(0, 3);
      expect(sp).not.toBeNull();
      expect(sp!.nodeIds).toEqual([0, 1, 2, 3]);
      expect(sp!.totalCost).toBeCloseTo(60.0, 6);

      // CSR binary export & restore
      const csrBytes = netOpen.toCsr();
      expect(new TextDecoder().decode(csrBytes.slice(0, 4))).toBe("CKGR");

      using restored = NetworkGraph.fromCsr(csrBytes);
      const spRestored = restored.shortestPath(0, 3);
      expect(spRestored).not.toBeNull();
      expect(spRestored!.totalCost).toBeCloseTo(60.0, 6);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("shortestPath supports custom costCol overriding edge length_m", () => {
    const baseline = liveHandleCount();

    {
      // Two routes from 0 -> 2:
      // Direct edge 0->2: short length (10m) but high custom cost (100)
      // Via node 1 (0->1->2): longer length (20m + 20m) but low custom cost (2 + 3 = 5)
      using edges = DataFrame.fromColumns({
        from_node: new Uint32Array([0, 0, 1]),
        to_node: new Uint32Array([2, 1, 2]),
        length_m: [10.0, 20.0, 20.0],
        impedance: [100.0, 2.0, 3.0],
      });

      using net = NetworkGraph.fromEdges(edges, {
        fromCol: "from_node",
        toCol: "to_node",
        lengthCol: "length_m",
        directed: true,
      });

      const byLen = net.shortestPath(0, 2);
      expect(byLen!.nodeIds).toEqual([0, 2]);
      expect(byLen!.totalCost).toBeCloseTo(10.0, 6);

      const byCost = net.shortestPath(0, 2, { df: edges, costCol: "impedance" });
      expect(byCost!.nodeIds).toEqual([0, 1, 2]);
      expect(byCost!.totalCost).toBeCloseTo(5.0, 6);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("spatial snapping clusters LineString endpoints into connected components", () => {
    const baseline = liveHandleCount();

    {
      using lines = DataFrame.fromColumns({
        geom: [
          wkbLineString([
            [0, 0],
            [10, 0],
          ]),
          // 0.2m gap -> snapped together with 0.5m tolerance
          wkbLineString([
            [10.2, 0],
            [20, 0],
          ]),
          // Far away isolated island
          wkbLineString([
            [100, 100],
            [110, 100],
          ]),
        ],
      });

      using net = NetworkGraph.fromWkb(lines, {
        geomCol: "geom",
        snapToleranceMeters: 0.5,
        crsMode: "projected",
        directed: false,
      });

      using comps = net.connectedComponents();
      const rows = comps.rows();
      expect(rows[0].component_id).toBe(rows[1].component_id);
      expect(rows[0].component_size).toBe(2);
      expect(rows[0].is_isolated).toBe(false);
      expect(rows[2].component_size).toBe(1);
      expect(rows[2].is_isolated).toBe(true);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("golden-v1.graph.bin fixture round-trips byte-identically and enforces strict CKGR v1", () => {
    const baseline = liveHandleCount();
    const fixturePath = path.resolve(import.meta.dir, "../fixtures/golden-v1.graph.bin");
    const golden = new Uint8Array(fs.readFileSync(fixturePath));

    {
      using net = NetworkGraph.fromCsr(golden);
      expect(net.toCsr()).toEqual(golden);

      using tr = net.trace({ seeds: [0], direction: "downstream" });
      expect(tr.rows().map((r) => r.is_reachable)).toEqual([false, true, true]);

      const sp = net.shortestPath(0, 2);
      expect(sp).not.toBeNull();
      expect(sp!.edgeIndices).toEqual([1, 2]);
      expect(sp!.totalCost).toBeCloseTo(30.0, 6);

      // Trailing byte rejected
      const withTrailing = new Uint8Array(golden.byteLength + 1);
      withTrailing.set(golden);
      expect(() => NetworkGraph.fromCsr(withTrailing)).toThrow(/expected exactly/);
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });
});
