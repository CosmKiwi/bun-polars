import { describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DataFrame, LineIndex, liveHandleCount, NetworkGraph } from "../../src/index.js";

function wkbLineString(coords: [number, number][]): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 4 + coords.length * 16);
  const view = new DataView(buf);
  view.setUint8(0, 1); // little-endian
  view.setUint32(1, 2, true); // LineString
  view.setUint32(5, coords.length, true);
  let off = 9;
  for (const [x, y] of coords) {
    view.setFloat64(off, x, true);
    view.setFloat64(off + 8, y, true);
    off += 16;
  }
  return new Uint8Array(buf);
}

function wkbMultiLineString(parts: [number, number][][]): Uint8Array {
  const encodedParts = parts.map(wkbLineString);
  const totalBytes = 9 + encodedParts.reduce((s, p) => s + p.byteLength, 0);
  const out = new Uint8Array(totalBytes);
  const view = new DataView(out.buffer);
  view.setUint8(0, 1);
  view.setUint32(1, 5, true); // MultiLineString
  view.setUint32(5, parts.length, true);
  let off = 9;
  for (const p of encodedParts) {
    out.set(p, off);
    off += p.byteLength;
  }
  return out;
}

describe("Phase 4 Milestone 4: LineIndex (nearest, withinTolerance, multipart fraction, decoupled network snapping)", () => {
  test("projected nearest() handles multipart fraction, zero-length lines, row_idx preservation, and cutoffs", () => {
    const before = liveHandleCount();
    {
      using df = DataFrame.fromColumns({
        id: ["NULL_ROW", "L_MULTI", "L_ZERO"],
        geom: [
          null,
          wkbMultiLineString([
            [
              [0, 0],
              [10, 0],
            ],
            [
              [20, 0],
              [30, 0],
            ],
          ]),
          wkbLineString([
            [100, 100],
            [100, 100],
          ]),
        ],
      });

      using idx = LineIndex.fromWkb(df, { idCol: "id", geomCol: "geom" });
      expect(idx.length).toBe(2);

      // (25, 3) -> L_MULTI (edge_idx=1), dist=3, snap=(25,0), fraction=0.75
      // (103, 104) -> L_ZERO (edge_idx=2), dist=5, snap=(100,100), fraction=0.0
      // (500, 500) -> beyond 10m cutoff -> no-match sentinel
      const res = idx.nearest(
        new Float64Array([25, 103, 500]),
        new Float64Array([3, 104, 500]),
        { crsMode: "projected", maxDistanceMeters: 10 },
      );
      expect(res.lineIds).toEqual(["L_MULTI", "L_ZERO", null]);
      expect(res.edgeIndices[0]).toBe(1);
      expect(res.edgeIndices[1]).toBe(2);
      expect(res.edgeIndices[2]).toBe(0xffffffff);
      expect(res.distances[0]).toBeCloseTo(3.0, 9);
      expect(res.snapXs[0]).toBeCloseTo(25.0, 9);
      expect(res.snapYs[0]).toBeCloseTo(0.0, 9);
      expect(res.fractions[0]).toBeCloseTo(0.75, 9);
      expect(res.distances[1]).toBeCloseTo(5.0, 9);
      expect(res.fractions[1]).toBeCloseTo(0.0, 9);
      expect(Number.isNaN(res.distances[2])).toBe(true);
    }
    expect(liveHandleCount()).toBe(before);
  });

  test("geographic withinTolerance() deduplicates multi-segment lines and fromParquetCached() reuses cleanly", () => {
    const before = liveHandleCount();
    const dir = mkdtempSync(join(tmpdir(), "bp-lineidx-"));
    try {
      const pqPath = join(dir, "roads.parquet");
      {
        using roads = DataFrame.fromColumns({
          road_id: ["R1"],
          geom: [
            wkbLineString([
              [174.75, -41.3],
              [174.76, -41.3],
              [174.77, -41.3],
            ]),
          ],
        });
        roads.writeParquet(pqPath);
      }

      const idx1 = LineIndex.fromParquetCached(pqPath, { idCol: "road_id", geomCol: "geom" });
      const idx2 = LineIndex.fromParquetCached(pqPath, { idCol: "road_id", geomCol: "geom" });
      expect(idx1).toBe(idx2);

      const wt = idx1.withinTolerance(
        new Float64Array([174.76]),
        new Float64Array([-41.299]),
        500,
        { crsMode: "geographic" },
      );
      expect(wt.lineIds).toEqual(["R1"]);
      expect(wt.distances[0]).toBeGreaterThan(90);
      expect(wt.distances[0]).toBeLessThan(130);
      expect(wt.fractions[0]).toBeCloseTo(0.5, 2);

      LineIndex.clearCache();
      expect(idx1.disposed).toBe(true);
    } finally {
      LineIndex.clearCache();
      rmSync(dir, { recursive: true, force: true });
    }
    expect(liveHandleCount()).toBe(before);
  });

  test("decoupled demand-to-edge snapping feeds NetworkGraph.accumulateFlow() without mutating graph", () => {
    const before = liveHandleCount();
    {
      // Two connected pipes: P0 [(0,0)->(10,0)] feeding into P1 [(10,0)->(20,0)]
      using pipes = DataFrame.fromColumns({
        pipe_id: ["P0", "P1"],
        geom: [
          wkbLineString([
            [0, 0],
            [10, 0],
          ]),
          wkbLineString([
            [10, 0],
            [20, 0],
          ]),
        ],
      });
      using graph = NetworkGraph.fromWkb(pipes, {
        geomCol: "geom",
        snapToleranceMeters: 0.1,
        crsMode: "projected",
        directed: true,
      });
      using lineIdx = LineIndex.fromWkb(pipes, { idCol: "pipe_id", geomCol: "geom" });

      // Three demand meters snapped onto pipes via LineIndex.matchNearest()
      using meters = DataFrame.fromColumns({
        meter_id: ["M1", "M2", "M3"],
        x: new Float64Array([4, 6, 15]),
        y: new Float64Array([1, -1, 2]),
        demand: new Float64Array([10, 15, 20]),
      });
      using snapped = lineIdx.matchNearest(meters, "x", "y", {
        crsMode: "projected",
        maxDistanceMeters: 5,
      });

      // Aggregate snapped demands per edge_idx in SQL and accumulate upstream flow
      using edgeDemands = snapped.sql(
        `SELECT edge_idx, SUM(demand) AS total_demand FROM self GROUP BY edge_idx ORDER BY edge_idx`,
      );
      expect(edgeDemands.height).toBe(2);

      using flow = graph.accumulateFlow(edgeDemands, { demandCol: "total_demand" });
      const rows = flow.toRows();
      // Upstream P0 (edge 0) carries 25; downstream P1 (edge 1) accumulates 25 + 20 = 45
      expect(rows[0].cumulative_total_demand).toBeCloseTo(25, 9);
      expect(rows[1].cumulative_total_demand).toBeCloseTo(45, 9);
    }
    expect(liveHandleCount()).toBe(before);
  });
});
