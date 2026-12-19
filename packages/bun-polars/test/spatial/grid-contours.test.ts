import { describe, expect, test } from "bun:test";
import {
  contoursFromGrid,
  isolinesFromGrid,
  lerpGridFrames,
  liveHandleCount,
  sampleGridBilinear,
  SpatialIndex,
  type GridSpec,
} from "../../src/index.js";

describe("v0.3.0 Phase 1: Pure-Rust Regular-Grid Primitives (grid.rs)", () => {
  test("sampleGridBilinear() handles corners, interpolation, antimeridian wrap, and NaN masking", () => {
    const before = liveHandleCount();
    const spec: GridSpec = {
      width: 3,
      height: 2,
      lonMin: 150.0,
      latMin: -50.0,
      dx: 20.0,
      dy: 20.0,
    };
    const grid = new Float32Array([0, 10, 20, 100, 110, Number.NaN]);
    const out = sampleGridBilinear(
      grid,
      spec,
      new Float64Array([150, 160, 180, 140]),
      new Float64Array([-50, -40, -40, -40]),
    );
    expect(out[0]).toBeCloseTo(0, 5);
    expect(out[1]).toBeCloseTo(55, 5);
    expect(Number.isNaN(out[2])).toBe(true);
    expect(Number.isNaN(out[3])).toBe(true);

    // Antimeridian wrap: -175° == 185° on 150..190 grid
    const clean = new Float32Array([0, 10, 20, 0, 10, 20]);
    const wrapped = sampleGridBilinear(clean, spec, new Float64Array([-175]), new Float64Array([-40]));
    expect(wrapped[0]).toBeCloseTo(17.5, 4);
    expect(liveHandleCount()).toBe(before);
  });

  test("lerpGridFrames() interpolates smoothly and preserves NaN", () => {
    const before = liveHandleCount();
    const a = new Float32Array([10, 20, Number.NaN]);
    const b = new Float32Array([30, 40, 50]);
    const mid = lerpGridFrames(a, b, 0.25);
    expect(mid[0]).toBeCloseTo(15, 5);
    expect(mid[1]).toBeCloseTo(25, 5);
    expect(Number.isNaN(mid[2])).toBe(true);
    expect(liveHandleCount()).toBe(before);
  });

  test("isolinesFromGrid() and contoursFromGrid() emit valid WKB compatible with SpatialIndex and triangulatePolygons", () => {
    const before = liveHandleCount();
    {
      const spec: GridSpec = {
        width: 5,
        height: 5,
        lonMin: 0,
        latMin: 0,
        dx: 1,
        dy: 1,
      };
      const grid = new Float32Array(25);
      for (let r = 0; r < 5; r++) {
        for (let c = 0; c < 5; c++) {
          const d = Math.hypot(r - 2, c - 2);
          grid[r * 5 + c] = Math.max(0, 10 - 4 * d);
        }
      }

      // Stitched closed isoline at level 6.0
      using iso = isolinesFromGrid(grid, spec, [6.0]);
      expect(iso.height).toBe(1);
      expect(iso.schema.level).toBe("Float32");
      expect(iso.schema.geom_wkb).toBe("Binary");
      using withLen = iso.geometryLength("geom_wkb", "len", { crsMode: "projected" });
      expect((withLen.getTypedArray("len").data as Float64Array)[0]).toBeGreaterThan(4.0);

      // Filled contour bands: [3, 8) donut + [8, Infinity) peak cap
      using bands = contoursFromGrid(grid, spec, [3.0, 8.0, Number.POSITIVE_INFINITY]);
      expect(bands.height).toBe(2);

      // Verify WKB feeds directly into SpatialIndex (center (2,2) is in band 1, ring (1,2) is in band 0)
      using idx = SpatialIndex.fromDataFrame(bands, { idCol: "band_idx", geomCol: "geom_wkb" });
      const near = idx.nearest(new Float64Array([2, 1]), new Float64Array([2, 2]), {
        crsMode: "projected",
      });
      expect(near.ids).toEqual(["1", "0"]);
      expect(near.distances[0]).toBeCloseTo(0, 6);
      expect(near.distances[1]).toBeCloseTo(0, 6);

      // Verify WKB feeds directly into earcut triangulatePolygons
      const mesh = bands.triangulatePolygons("geom_wkb");
      expect(mesh.indices.length).toBeGreaterThan(0);
    }
    expect(liveHandleCount()).toBe(before);
  });
});
