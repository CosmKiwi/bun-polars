import { describe, expect, test } from "bun:test";
import { DataFrame, NetworkGraph, SpatialIndex, liveHandleCount } from "../../src/index.js";

function wkbPoint(x: number, y: number): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 16);
  const v = new DataView(buf);
  v.setUint8(0, 1);
  v.setUint32(1, 1, true);
  v.setFloat64(5, x, true);
  v.setFloat64(13, y, true);
  return new Uint8Array(buf);
}

function wkbLine(coords: readonly [number, number][]): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 4 + coords.length * 16);
  const v = new DataView(buf);
  v.setUint8(0, 1);
  v.setUint32(1, 2, true);
  v.setUint32(5, coords.length, true);
  coords.forEach(([x, y], i) => {
    v.setFloat64(9 + i * 16, x, true);
    v.setFloat64(17 + i * 16, y, true);
  });
  return new Uint8Array(buf);
}

function wkbPolygon(ring: readonly [number, number][]): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 4 + 4 + ring.length * 16);
  const v = new DataView(buf);
  v.setUint8(0, 1);
  v.setUint32(1, 3, true);
  v.setUint32(5, 1, true);
  v.setUint32(9, ring.length, true);
  ring.forEach(([x, y], i) => {
    v.setFloat64(13 + i * 16, x, true);
    v.setFloat64(21 + i * 16, y, true);
  });
  return new Uint8Array(buf);
}

describe("Phase 3 (0.2.5): Geometry prep, dominant allocation, entity-graph weights, and fast validate()", () => {
  test("allocateLineToPolygons mode: 'dominant' picks deterministic winner, handles ties, mixed Points, and nulls 1:1", () => {
    const before = liveHandleCount();
    const polyA = wkbPolygon([[0, 0], [10, 0], [10, 10], [0, 10], [0, 0]]);
    const polyB = wkbPolygon([[10, 0], [20, 0], [20, 10], [10, 10], [10, 0]]);

    using zones = DataFrame.fromColumns({
      zone_id: ["B", "A"], // intentionally B before A to verify lexicographical tie-breaking
      geom: [polyB, polyA],
    });
    using idx = SpatialIndex.fromDataFrame(zones, { idCol: "zone_id", geomCol: "geom" });

    using assets = DataFrame.fromColumns({
      geom: [
        wkbLine([[2, 5], [14, 5]]), // 8m in A, 4m in B -> A wins (share 8/12)
        wkbLine([[5, 5], [15, 5]]), // exact 50/50 tie -> "A" wins lexicographically over "B"
        wkbPoint(15, 5), // mixed Point inside B -> B wins (share 1.0)
        wkbLine([[30, 5], [40, 5]]), // outside all polygons -> null (share 0.0)
        null, // null geometry -> null (share 0.0)
      ],
    });

    using dom = assets.allocateLineToPolygons(idx, {
      geomCol: "geom",
      mode: "dominant",
      crsMode: "projected",
    });

    expect(dom.height).toBe(5);
    const rows = dom.toRows();
    expect(rows[0].poly_id).toBe("A");
    expect(rows[0].share as number).toBeCloseTo(8 / 12, 6);
    expect(rows[1].poly_id).toBe("A"); // deterministic tie-break
    expect(rows[1].share as number).toBeCloseTo(0.5, 6);
    expect(rows[2].poly_id).toBe("B"); // Point match
    expect(rows[2].share).toBe(1);
    expect(rows[3].poly_id).toBeNull();
    expect(rows[3].share).toBe(0);
    expect(rows[4].poly_id).toBeNull();

    dom.dispose();
    assets.dispose();
    idx.dispose();
    zones.dispose();
    expect(liveHandleCount()).toBe(before);
  });

  test("df.geometryBounds(), df.simplify(), and df.polygonCentroids() work in parallel with nulls", () => {
    const before = liveHandleCount();
    // C-shaped concave polygon whose geometric centroid lies outside the polygon
    const cShape = wkbPolygon([
      [0, 0],
      [10, 0],
      [10, 2],
      [2, 2],
      [2, 8],
      [10, 8],
      [10, 10],
      [0, 10],
      [0, 0],
    ]);
    const noisyLine = wkbLine([
      [0, 0],
      [5, 0.01],
      [10, 0],
      [15, -0.01],
      [20, 0],
    ]);

    using df = DataFrame.fromColumns({
      geom: [cShape, null, noisyLine],
    });

    // 1. geometryBounds()
    const bounds = df.geometryBounds("geom");
    expect(bounds.minX.length).toBe(3);
    expect(bounds.validity).toBeDefined();
    expect(Array.from(bounds.validity!)).toEqual([1, 0, 1]);
    expect(bounds.minX[0]).toBe(0);
    expect(bounds.maxX[0]).toBe(10);
    expect(bounds.maxY[0]).toBe(10);
    expect(bounds.maxX[2]).toBe(20);

    // 2. simplify() (RDP & VW preserveTopology)
    using simpRdp = df.simplify("geom", 0.5, { targetCol: "geom_s", algorithm: "rdp" });
    const origBytes = df.getBinaryView("geom").bytes(2)!.byteLength;
    const simpBytes = simpRdp.getBinaryView("geom_s").bytes(2)!.byteLength;
    expect(simpBytes).toBeLessThan(origBytes);
    expect(simpRdp.getBinaryView("geom_s").bytes(1)).toBeNull();

    using simpVw = df.simplify("geom", 0.5, { algorithm: "vw", preserveTopology: true });
    expect(simpVw.getBinaryView("geom").bytes(2)!.byteLength).toBeLessThan(origBytes);

    // 3. polygonCentroids() (centroid vs interior_point on concave C-shape)
    const cent = df.polygonCentroids("geom", { mode: "centroid" });
    const interior = df.polygonCentroids("geom", { mode: "interior_point" });
    expect(Array.from(cent.validity!)).toEqual([1, 0, 1]);
    // Geometric centroid of C-shape sits in the hollow bay (x > 2, 2 < y < 8),
    // whereas interior_point is guaranteed inside the C-shape!
    expect(cent.x[0]).toBeGreaterThan(2);
    expect(cent.y[0]).toBeCloseTo(5, 3);
    const insideC =
      (interior.x[0] >= 0 && interior.x[0] <= 2 && interior.y[0] >= 0 && interior.y[0] <= 10) ||
      (interior.x[0] >= 0 && interior.x[0] <= 10 && (interior.y[0] <= 2 || interior.y[0] >= 8));
    expect(insideC).toBe(true);

    simpVw.dispose();
    simpRdp.dispose();
    df.dispose();
    expect(liveHandleCount()).toBe(before);
  });

  test("NetworkGraph.fromEdges() supports hop-only unit weights and weightCol", () => {
    using edges = DataFrame.fromColumns({
      src: new Uint32Array([0, 1, 0]),
      dst: new Uint32Array([1, 2, 2]),
      cost: new Float64Array([2.5, 2.5, 10.0]),
    });

    // Hop-only (neither lengthCol nor weightCol provided -> defaults to unit weight 1.0)
    using hopNet = NetworkGraph.fromEdges(edges, { fromCol: "src", toCol: "dst", directed: true });
    const hopPath = hopNet.shortestPath(0, 2);
    expect(hopPath).not.toBeNull();
    expect(hopPath!.totalCost).toBe(1.0); // direct 0 -> 2 is 1 hop
    expect(hopPath!.nodeIds).toEqual([0, 2]);

    // Weighted via weightCol (0 -> 1 -> 2 costs 5.0 < direct 10.0)
    using weightedNet = NetworkGraph.fromEdges(edges, {
      fromCol: "src",
      toCol: "dst",
      weightCol: "cost",
      directed: true,
    });
    const wPath = weightedNet.shortestPath(0, 2);
    expect(wPath).not.toBeNull();
    expect(wPath!.totalCost).toBeCloseTo(5.0, 6);
    expect(wPath!.nodeIds).toEqual([0, 1, 2]);
  });

  test("df.profile({ topK: 0, cardinalityColumns }) skips value_counts on non-requested columns", () => {
    using df = DataFrame.fromColumns({
      id: new Int32Array([1, 2, 3, 4]),
      lon: new Float64Array([174.1, 174.2, 174.3, 174.4]),
    });

    const p = df.profile({ topK: 0, cardinalityColumns: ["id"] });
    const cId = p.columns.find((c) => c.name === "id")!;
    const cLon = p.columns.find((c) => c.name === "lon")!;
    expect(cId.stats.uniqueCount).toBe(4);
    expect(cId.stats.topK).toBeUndefined();
    expect(cLon.stats.uniqueCount).toBeUndefined();
    expect(cLon.stats.min).toBe(174.1);
    expect(cLon.stats.max).toBe(174.4);
  });
});
