import { describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DataFrame, SpatialIndex, liveHandleCount } from "../../src/index";
import { wkbLineString, wkbPoint, wkbPolygon } from "./wkb-helper";

describe("Spatial engine: SpatialIndex and geometryLength", () => {
  test("point-in-polygon and WKB midpoint matching respect interior holes", () => {
    const baseline = liveHandleCount();

    {
      const outer = [
        [0, 0],
        [10, 0],
        [10, 10],
        [0, 10],
        [0, 0],
      ] as const;
      const hole = [
        [3, 3],
        [7, 3],
        [7, 7],
        [3, 7],
        [3, 3],
      ] as const;

      using boundaries = DataFrame.fromColumns({
        zone_id: ["ZONE_A"],
        geom: [wkbPolygon([outer, hole])],
      });
      using index = SpatialIndex.fromDataFrame(boundaries, {
        idCol: "zone_id",
        geomCol: "geom",
      });

      using pts = DataFrame.fromColumns({
        lon: [1.0, 5.0, 15.0, null],
        lat: [1.0, 5.0, 5.0, 1.0],
      });
      using matchedPts = index.matchPoints(pts, "lon", "lat", "zone");
      expect(matchedPts.rows().map((r) => r.zone)).toEqual(["ZONE_A", null, null, null]);

      using geoms = DataFrame.fromColumns({
        geom: [
          wkbPoint(1, 9),
          wkbLineString([
            [1, 1],
            [2, 2],
          ]),
          null,
        ],
      });
      using matchedWkb = index.matchGeometries(geoms, "geom", "zone", "midpoint");
      expect(matchedWkb.rows().map((r) => r.zone)).toEqual(["ZONE_A", "ZONE_A", null]);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("geometryLength computes both Haversine (geographic) and Euclidean (projected) meters", () => {
    const baseline = liveHandleCount();

    {
      using lines = DataFrame.fromColumns({
        geom: [
          wkbLineString([
            [0, 0],
            [3, 4],
          ]),
          wkbLineString([
            [0, 0],
            [1, 0],
          ]),
          null,
        ],
      });

      using proj = lines.geometryLength("geom", "len_m", { crsMode: "projected" });
      const projVals = proj.getColumn("len_m").toTypedArray();
      expect((projVals.data as Float64Array)[0]).toBeCloseTo(5.0, 6);
      expect((projVals.data as Float64Array)[1]).toBeCloseTo(1.0, 6);
      expect(projVals.validity![2]).toBe(0);

      using geo = lines.geometryLength("geom", "len_m", { crsMode: "geographic" });
      const geoVals = geo.getColumn("len_m").toTypedArray();
      // 1 degree along equator ~ 111,195m
      expect((geoVals.data as Float64Array)[1]).toBeGreaterThan(111_000);
      expect((geoVals.data as Float64Array)[1]).toBeLessThan(111_400);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("geometryLength supports List(Float64) coordinate slices and reports List(Float64) schema", () => {
    const baseline = liveHandleCount();

    {
      const ndjson = [
        JSON.stringify({ id: 1, coords: [0.5, 0.0, 3.5, 4.0] }),
        JSON.stringify({ id: 2, coords: [0.0, 0.0, 1.5, 0.0] }),
        JSON.stringify({ id: 3, coords: null }),
      ].join("\n");

      using df = DataFrame.readNdjson(ndjson);
      expect(df.schema.coords).toBe("List(Float64)");

      using withLen = df.geometryLength("coords", "len_m", { crsMode: "projected" });
      const vals = withLen.getColumn("len_m").toTypedArray();
      expect((vals.data as Float64Array)[0]).toBeCloseTo(5.0, 6);
      expect((vals.data as Float64Array)[1]).toBeCloseTo(1.5, 6);
      expect(vals.validity![2]).toBe(0);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("SpatialIndex.fromParquetCached reuses index and releases cleanly on clearCache()", () => {
    const baseline = liveHandleCount();
    const dir = mkdtempSync(join(tmpdir(), "bun-polars-idx-"));
    const pqPath = join(dir, "zones.parquet");

    try {
      {
        using zones = DataFrame.fromColumns({
          zone_id: ["Z1"],
          geom: [
            wkbPolygon([
              [
                [0, 0],
                [10, 0],
                [10, 10],
                [0, 10],
                [0, 0],
              ],
            ]),
          ],
        });
        zones.writeParquet(pqPath);
      }

      const idx1 = SpatialIndex.fromParquetCached(pqPath, { idCol: "zone_id", geomCol: "geom" });
      const idx2 = SpatialIndex.fromParquetCached(pqPath, { idCol: "zone_id", geomCol: "geom" });
      expect(idx1).toBe(idx2);
      expect(liveHandleCount()).toBe(baseline + 1);

      SpatialIndex.clearCache();
      expect(liveHandleCount()).toBe(baseline);
    } finally {
      SpatialIndex.clearCache();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("SpatialIndex.nearest() and matchNearest() handle interior holes, cutoffs, and geographic Haversine", () => {
    const baseline = liveHandleCount();
    {
      using zones = DataFrame.fromColumns({
        zone_id: ["P1", "P2"],
        geom: [
          wkbPolygon([
            [
              [0, 0],
              [10, 0],
              [10, 10],
              [0, 10],
              [0, 0],
            ],
            [
              [3, 3],
              [7, 3],
              [7, 7],
              [3, 7],
              [3, 3],
            ],
          ]),
          wkbPolygon([
            [
              [30, 0],
              [40, 0],
              [40, 10],
              [30, 10],
              [30, 0],
            ],
          ]),
        ],
      });

      using idx = SpatialIndex.fromDataFrame(zones, { idCol: "zone_id", geomCol: "geom" });

      // (1,1) inside P1 -> 0; (5,5) center of hole -> 2.0; (25,5) -> 5.0 to P2; (100,100) beyond cutoff
      const res = idx.nearest(
        new Float64Array([1, 5, 25, 100]),
        new Float64Array([1, 5, 5, 100]),
        { crsMode: "projected", maxDistanceMeters: 10 },
      );
      expect(res.ids).toEqual(["P1", "P1", "P2", null]);
      expect(res.distances[0]).toBeCloseTo(0, 9);
      expect(res.distances[1]).toBeCloseTo(2, 9);
      expect(res.distances[2]).toBeCloseTo(5, 9);
      expect(Number.isNaN(res.distances[3])).toBe(true);

      using pts = DataFrame.fromColumns({
        x: new Float64Array([1, 25]),
        y: new Float64Array([1, 5]),
      });
      using matched = idx.matchNearest(pts, "x", "y", {
        targetCol: "near_zone",
        distanceCol: "dist",
        crsMode: "projected",
      });
      const rows = matched.toRows();
      expect(rows[0].near_zone).toBe("P1");
      expect(rows[0].dist).toBeCloseTo(0, 9);
      expect(rows[1].near_zone).toBe("P2");
      expect(rows[1].dist).toBeCloseTo(5, 9);

      // Geographic polygon around Wellington (~41°S)
      using wgtn = DataFrame.fromColumns({
        zone_id: ["WGTN"],
        geom: [
          wkbPolygon([
            [
              [174.7, -41.35],
              [174.8, -41.35],
              [174.8, -41.25],
              [174.7, -41.25],
              [174.7, -41.35],
            ],
          ]),
        ],
      });
      using gidx = SpatialIndex.fromDataFrame(wgtn, { idCol: "zone_id", geomCol: "geom" });
      const gres = gidx.nearest(
        new Float64Array([174.75, 174.81]),
        new Float64Array([-41.3, -41.3]),
        { crsMode: "geographic", maxDistanceMeters: 2_000 },
      );
      expect(gres.ids).toEqual(["WGTN", "WGTN"]);
      expect(gres.distances[0]).toBeCloseTo(0, 9);
      expect(gres.distances[1]).toBeGreaterThan(750);
      expect(gres.distances[1]).toBeLessThan(950);
    }
    expect(liveHandleCount()).toBe(baseline);
  });
});
