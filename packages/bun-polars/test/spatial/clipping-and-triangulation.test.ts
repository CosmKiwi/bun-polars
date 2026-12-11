import { describe, expect, test } from "bun:test";
import { DataFrame, SpatialIndex, liveHandleCount } from "../../src/index";
import { wkbLineString, wkbPolygon } from "./wkb-helper";

describe("Spatial engine: line allocation, bounds clipping, and earcut triangulation", () => {
  test("allocateLineToPolygons supports fast-path containment, clipping, and unallocated remainders", () => {
    const baseline = liveHandleCount();

    {
      using polys = DataFrame.fromColumns({
        poly_id: ["A", "B"],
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
          wkbPolygon([
            [
              [10, 0],
              [20, 0],
              [20, 10],
              [10, 10],
              [10, 0],
            ],
          ]),
        ],
      });
      using idx = SpatialIndex.fromDataFrame(polys, { idCol: "poly_id", geomCol: "geom" });

      using lines = DataFrame.fromColumns({
        asset_id: ["PIPE_1", "PIPE_2"],
        geom: [
          // Wholly inside A (fast path)
          wkbLineString([
            [2, 5],
            [8, 5],
          ]),
          // 5m in A, 10m in B, 5m outside (total 20m)
          wkbLineString([
            [5, 5],
            [25, 5],
          ]),
        ],
      });

      using weights = lines.allocateLineToPolygons(idx, {
        geomCol: "geom",
        mode: "weights",
        boundaryMode: "split",
        includeUnallocated: true,
        crsMode: "projected",
      });
      expect(weights.columns).toEqual(["row_idx", "poly_id", "allocated_m", "share"]);
      const rows = weights.rows();
      expect(rows.length).toBe(4);

      const line1Rows = rows.filter((r) => r.row_idx === 1);
      const totalShare = line1Rows.reduce((acc, r) => acc + Number(r.share), 0);
      expect(totalShare).toBeCloseTo(1.0, 6);

      using clipped = lines.allocateLineToPolygons(idx, {
        geomCol: "geom",
        mode: "clipped",
        boundaryMode: "first",
        includeUnallocated: true,
        crsMode: "projected",
      });
      // Non-destructive clipped mode preserves untouched parent columns (`asset_id`, `geom`)
      expect(clipped.columns).toContain("asset_id");
      expect(clipped.columns).toContain("geom");
      expect(clipped.columns).toContain("clipped_geom");
      expect(clipped.schema.clipped_geom).toBe("Binary");
      expect(clipped.row(0).asset_id).toBe("PIPE_1");
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("clipToBounds and triangulatePolygons produce render-ready buffers", () => {
    const baseline = liveHandleCount();

    {
      using df = DataFrame.fromColumns({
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
        ],
      });

      const tri = df.triangulatePolygons("geom");
      expect(tri.vertices).toBeInstanceOf(Float64Array);
      expect(tri.indices).toBeInstanceOf(Uint32Array);
      expect(Array.from(tri.featureOffsets)).toEqual([0, 6, 30]);

      using clipped = df.clipToBounds("geom", [0, 0, 5, 5], "tile_geom");
      expect(clipped.schema.tile_geom).toBe("Binary");
      const bufs = clipped.getColumn("tile_geom").toBinaryBuffers();
      expect(bufs.offsets.length).toBe(3);
      expect(bufs.data.byteLength).toBeGreaterThan(0);
    }

    expect(liveHandleCount()).toBe(baseline);
  });
});
