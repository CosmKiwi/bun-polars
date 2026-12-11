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
});
