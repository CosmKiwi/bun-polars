import { describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DataFrame, liveHandleCount, PointIndex } from "../../src/index.js";

function wkbPoint(x: number, y: number): Uint8Array {
  const buf = new ArrayBuffer(21);
  const view = new DataView(buf);
  view.setUint8(0, 1); // little-endian
  view.setUint32(1, 1, true); // Point
  view.setFloat64(5, x, true);
  view.setFloat64(13, y, true);
  return new Uint8Array(buf);
}

describe("Phase 4 Milestone 2: PointIndex (nearest, withinTolerance, fromCoords/fromWkb/fromParquetCached)", () => {
  test("projected nearest() and withinTolerance() handle ties, duplicates, NaNs, and empty index", () => {
    const before = liveHandleCount();
    {
      using emptyDf = DataFrame.fromColumns({
        id: [] as string[],
        x: new Float64Array([]),
        y: new Float64Array([]),
      });
      using emptyIdx = PointIndex.fromCoords(emptyDf, { idCol: "id", xCol: "x", yCol: "y" });
      expect(emptyIdx.length).toBe(0);
      const emptyRes = emptyIdx.nearest(new Float64Array([0]), new Float64Array([0]), {
        crsMode: "projected",
      });
      expect(emptyRes.ids).toEqual([null]);
      expect(Number.isNaN(emptyRes.distances[0])).toBe(true);

      using ptsDf = DataFrame.fromColumns({
        id: ["B", "A", "C", "A_dup"],
        x: new Float64Array([3, -3, 100, -3]),
        y: new Float64Array([4, 4, 100, 4]),
      });
      using idx = PointIndex.fromCoords(ptsDf, { idCol: "id", xCol: "x", yCol: "y" });
      expect(idx.length).toBe(4);

      const res = idx.nearest(
        new Float64Array([0, Number.NaN, 99, 50]),
        new Float64Array([0, 0, 100, 50]),
        { crsMode: "projected", maxDistanceMeters: 10 },
      );
      expect(res.ids).toEqual(["A", null, "C", null]);
      expect(res.distances[0]).toBeCloseTo(5.0, 9);
      expect(Number.isNaN(res.distances[1])).toBe(true);
      expect(res.distances[2]).toBeCloseTo(1.0, 9);
      expect(Number.isNaN(res.distances[3])).toBe(true);

      const within = idx.withinTolerance(new Float64Array([0]), new Float64Array([0]), 6.0, {
        crsMode: "projected",
      });
      expect(Array.from(within.queryIndices)).toEqual([0, 0, 0]);
      expect(within.targetIds).toEqual(["A", "A_dup", "B"]);
      expect(within.distances[0]).toBeCloseTo(5.0, 9);
    }
    expect(liveHandleCount()).toBe(before);
  });

  test("geographic nearest(), withinTolerance(), and matchNearest() work at high latitudes and across ±180°", () => {
    const before = liveHandleCount();
    {
      using ptsDf = DataFrame.fromColumns({
        id: ["WEST_180", "EAST_180", "ARCTIC_A", "ARCTIC_B"],
        lon: new Float64Array([-179.95, 179.95, 15.0, 15.5]),
        lat: new Float64Array([-41.0, -41.0, 78.0, 78.0]),
      });
      using idx = PointIndex.fromCoords(ptsDf, { idCol: "id", xCol: "lon", yCol: "lat" });

      // Unbounded geographic nearest across the antimeridian
      const unbounded = idx.nearest(
        new Float64Array([179.98, -179.98]),
        new Float64Array([-41.0, -41.0]),
        { crsMode: "geographic" },
      );
      expect(unbounded.ids).toEqual(["EAST_180", "WEST_180"]);
      expect(unbounded.distances[0]).toBeGreaterThan(2000);
      expect(unbounded.distances[0]).toBeLessThan(3000);

      // Radius query crossing ±180° must catch both sides
      const cross = idx.withinTolerance(
        new Float64Array([179.98]),
        new Float64Array([-41.0]),
        10_000,
        { crsMode: "geographic" },
      );
      expect(cross.targetIds).toEqual(["EAST_180", "WEST_180"]);

      // High-latitude (78°N): 0.5° lon is ~11.5 km
      const arctic = idx.withinTolerance(
        new Float64Array([15.0]),
        new Float64Array([78.0]),
        15_000,
        { crsMode: "geographic" },
      );
      expect(arctic.targetIds).toEqual(["ARCTIC_A", "ARCTIC_B"]);

      // DataFrame-level matchNearest + withinToleranceDf
      using qDf = DataFrame.fromColumns({
        qid: ["Q1", "Q2"],
        lon: new Float64Array([179.98, 15.0]),
        lat: new Float64Array([-41.0, 78.0]),
      });
      using matched = idx.matchNearest(qDf, "lon", "lat", {
        targetCol: "stop_id",
        distanceCol: "dist_m",
        crsMode: "geographic",
      });
      const rows = matched.toRows();
      expect(rows[0].stop_id).toBe("EAST_180");
      expect(rows[1].stop_id).toBe("ARCTIC_A");
      expect(rows[1].dist_m).toBeCloseTo(0, 6);

      using pairs = idx.withinToleranceDf(qDf, "lon", "lat", 15_000, { crsMode: "geographic" });
      expect(pairs.height).toBe(4);
    }
    expect(liveHandleCount()).toBe(before);
  });

  test("PointIndex.fromWkb() and PointIndex.fromParquetCached() reuse and clear cleanly", () => {
    const before = liveHandleCount();
    const dir = mkdtempSync(join(tmpdir(), "bp-ptidx-"));
    try {
      const pqPath = join(dir, "points.parquet");
      {
        using df = DataFrame.fromColumns({
          id: ["P1", "P2", "P3"],
          geom: [wkbPoint(10, 20), null, wkbPoint(30, 40)],
        });
        df.writeParquet(pqPath);

        using idxWkb = PointIndex.fromWkb(df, { idCol: "id", geomCol: "geom" });
        expect(idxWkb.length).toBe(2);
        const r = idxWkb.nearest(new Float64Array([10, 31]), new Float64Array([21, 40]), {
          crsMode: "projected",
        });
        expect(r.ids).toEqual(["P1", "P3"]);
        expect(r.distances[0]).toBeCloseTo(1.0, 9);
      }

      const cached1 = PointIndex.fromParquetCached(pqPath, { idCol: "id", geomCol: "geom" });
      const cached2 = PointIndex.fromParquetCached(pqPath, { idCol: "id", geomCol: "geom" });
      expect(cached1).toBe(cached2);
      expect(cached1.length).toBe(2);
      PointIndex.clearCache();
      expect(cached1.disposed).toBe(true);
    } finally {
      PointIndex.clearCache();
      rmSync(dir, { recursive: true, force: true });
    }
    expect(liveHandleCount()).toBe(before);
  });
});
