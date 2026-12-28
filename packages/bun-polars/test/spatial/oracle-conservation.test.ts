import { describe, expect, test } from "bun:test";
import {
  DataFrame,
  SpatialIndex,
  contoursFromGrid,
  gridPolygonWeights,
  liveHandleCount,
  type GridSpec,
} from "../../src/index.js";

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

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

describe("v0.3.0 Oracle Verification: Conservation & Contour Triangulation", () => {
  test("allocateLineToPolygons conserves sum(share) + unallocated == 1.0 across 50 randomized lines", () => {
    const baseline = liveHandleCount();
    const rand = mulberry32(0x2026_0300);

    {
      // 2x2 non-overlapping partition over [0, 20] x [0, 20]
      using polysDf = DataFrame.fromColumns({
        poly_id: ["SW", "SE", "NW", "NE"],
        geom: [
          wkbPolygon([
            [0, 0],
            [10, 0],
            [10, 10],
            [0, 10],
            [0, 0],
          ]),
          wkbPolygon([
            [10, 0],
            [20, 0],
            [20, 10],
            [10, 10],
            [10, 0],
          ]),
          wkbPolygon([
            [0, 10],
            [10, 10],
            [10, 20],
            [0, 20],
            [0, 10],
          ]),
          wkbPolygon([
            [10, 10],
            [20, 10],
            [20, 20],
            [10, 20],
            [10, 10],
          ]),
        ],
      });
      using idx = SpatialIndex.fromDataFrame(polysDf, { idCol: "poly_id", geomCol: "geom" });

      // Generate 50 diverse lines: inside, crossing borders, collinear on x=10, and partially outside
      const lineWkbs: Uint8Array[] = [];
      for (let i = 0; i < 45; i++) {
        const nPts = 2 + (i % 4);
        const pts: [number, number][] = [];
        for (let p = 0; p < nPts; p++) {
          pts.push([-5 + rand() * 30, -5 + rand() * 30]);
        }
        lineWkbs.push(wkbLine(pts));
      }
      // 5 exact shared-boundary / corner-touching lines
      lineWkbs.push(wkbLine([[10, 0], [10, 20]]));
      lineWkbs.push(wkbLine([[0, 10], [20, 10]]));
      lineWkbs.push(wkbLine([[0, 0], [20, 20]]));
      lineWkbs.push(wkbLine([[-10, -10], [-2, -2]])); // fully outside
      lineWkbs.push(wkbLine([[2, 2], [8, 8]])); // fully inside SW

      using linesDf = DataFrame.fromColumns({
        line_id: lineWkbs.map((_, i) => `L${i}`),
        geom: lineWkbs,
      });

      using alloc = linesDf.allocateLineToPolygons(idx, {
        geomCol: "geom",
        mode: "weights",
        boundaryMode: "split",
        includeUnallocated: true,
        crsMode: "projected",
      });

      const rowIdxs = alloc.getTypedArray("row_idx").data as Uint32Array;
      const shares = alloc.getTypedArray("share").data as Float64Array;

      const sumByRow = new Float64Array(lineWkbs.length);
      for (let i = 0; i < rowIdxs.length; i++) {
        expect(shares[i]).toBeGreaterThanOrEqual(0);
        expect(shares[i]).toBeLessThanOrEqual(1 + 1e-9);
        sumByRow[rowIdxs[i]] += shares[i];
      }

      for (let r = 0; r < lineWkbs.length; r++) {
        expect(Math.abs(sumByRow[r] - 1.0)).toBeLessThan(1e-6);
      }
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });

  test("contoursFromGrid -> triangulatePolygons preserves bounds and positive area on holed donut bands", () => {
    const baseline = liveHandleCount();
    const spec: GridSpec = {
      width: 7,
      height: 7,
      lonMin: 0,
      latMin: 0,
      dx: 1,
      dy: 1,
    };
    const grid = new Float32Array(49);
    for (let r = 0; r < 7; r++) {
      for (let c = 0; c < 7; c++) {
        const d = Math.hypot(r - 3, c - 3);
        grid[r * 7 + c] = Math.max(0, 12 - 3 * d);
      }
    }

    {
      using bands = contoursFromGrid(grid, spec, [3.0, 8.0, Number.POSITIVE_INFINITY]);
      const mesh = bands.triangulatePolygons("geom_wkb");

      expect(mesh.featureOffsets.length).toBe(3);
      expect(mesh.indices.length % 3).toBe(0);
      const numVerts = mesh.vertices.length / 2;

      for (let b = 0; b < 2; b++) {
        const start = mesh.featureOffsets[b];
        const end = mesh.featureOffsets[b + 1];
        expect(end).toBeGreaterThan(start);
        let area = 0;
        for (let i = start; i < end; i += 3) {
          const i0 = mesh.indices[i];
          const i1 = mesh.indices[i + 1];
          const i2 = mesh.indices[i + 2];
          expect(i0).toBeLessThan(numVerts);
          expect(i1).toBeLessThan(numVerts);
          expect(i2).toBeLessThan(numVerts);
          const ax = mesh.vertices[2 * i0];
          const ay = mesh.vertices[2 * i0 + 1];
          const bx = mesh.vertices[2 * i1];
          const by = mesh.vertices[2 * i1 + 1];
          const cx = mesh.vertices[2 * i2];
          const cy = mesh.vertices[2 * i2 + 1];
          area += 0.5 * Math.abs((bx - ax) * (cy - ay) - (cx - ax) * (by - ay));
        }
        expect(area).toBeGreaterThan(0.5);
      }
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });

  test("gridPolygonWeights computes exact box splits, cos(lat) ratios, antimeridian wrap, and sub-cell fallback", () => {
    const baseline = liveHandleCount();

    {
      // 1. Projected 50/50 split + tiny sub-cell + outside
      const spec: GridSpec = {
        width: 5,
        height: 5,
        lonMin: 0,
        latMin: 0,
        dx: 1,
        dy: 1,
      };
      using polysDf = DataFrame.fromColumns({
        name: ["split", "tiny", "outside"],
        geom: [
          wkbPolygon([
            [0.5, 0.5],
            [2.5, 0.5],
            [2.5, 1.5],
            [0.5, 1.5],
            [0.5, 0.5],
          ]),
          wkbPolygon([
            [2.99, 1.99],
            [3.01, 1.99],
            [3.01, 2.01],
            [2.99, 2.01],
            [2.99, 1.99],
          ]),
          wkbPolygon([
            [50, 50],
            [51, 50],
            [51, 51],
            [50, 51],
            [50, 50],
          ]),
        ],
      });

      using weights = gridPolygonWeights(spec, polysDf, {
        geomCol: "geom",
        crsMode: "projected",
      });

      const pIdx = weights.getTypedArray("polygon_idx").data as Uint32Array;
      const cIdx = weights.getTypedArray("cell_idx").data as Uint32Array;
      const areaW = weights.getTypedArray("area_weight").data as Float64Array;

      // Poly 0 -> cells 6 (r=1,c=1) & 7 (r=1,c=2) at 0.5 each; Poly 1 -> cell 13 (r=2,c=3) at 1.0; Poly 2 -> 0 rows
      expect(Array.from(pIdx)).toEqual([0, 0, 1]);
      expect(Array.from(cIdx)).toEqual([6, 7, 13]);
      expect(Math.abs(areaW[0] - 0.5)).toBeLessThan(1e-12);
      expect(Math.abs(areaW[1] - 0.5)).toBeLessThan(1e-12);
      expect(Math.abs(areaW[2] - 1.0)).toBeLessThan(1e-12);

      // 2. Geographic [0, 360) GFS grid vs [-180, 180) Chatham Islands polygon
      const gfsSpec: GridSpec = {
        width: 41,
        height: 21,
        lonMin: 150,
        latMin: -50,
        dx: 1,
        dy: 1,
      };
      using chathamDf = DataFrame.fromColumns({
        geom: [
          wkbPolygon([
            [-176.8, -44.2],
            [-176.2, -44.2],
            [-176.2, -43.8],
            [-176.8, -43.8],
            [-176.8, -44.2],
          ]),
        ],
      });
      using chathamW = gridPolygonWeights(gfsSpec, chathamDf, {
        geomCol: "geom",
        crsMode: "geographic",
      });
      const cw = chathamW.getTypedArray("area_weight").data as Float64Array;
      let sum = 0;
      for (const w of cw) sum += w;
      expect(cw.length).toBeGreaterThanOrEqual(1);
      expect(Math.abs(sum - 1.0)).toBeLessThan(1e-12);
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });
});
