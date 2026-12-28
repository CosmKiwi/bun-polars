import { describe, expect, test } from "bun:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  DataFrame,
  LazyFrame,
  liveHandleCount,
  readGeoParquetMeta,
} from "../../src/index.js";

function wkbPoint(x: number, y: number): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 16);
  const v = new DataView(buf);
  v.setUint8(0, 1);
  v.setUint32(1, 1, true);
  v.setFloat64(5, x, true);
  v.setFloat64(13, y, true);
  return new Uint8Array(buf);
}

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

describe("v0.3.0 Phase 3: GeoParquet 1.1.0 `geo` Metadata Support", () => {
  test("writeParquet auto-computes bbox & geometry_types, preserves CRS/edges, and leaves plain Parquet untouched", () => {
    const baseline = liveHandleCount();
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "bp-geoparquet-"));
    try {
      const plainPath = path.join(tmpDir, "plain.parquet");
      const autoGeoPath = path.join(tmpDir, "auto-geo.parquet");
      const customCrsPath = path.join(tmpDir, "custom-crs.parquet");
      const nullCrsPath = path.join(tmpDir, "null-crs.parquet");

      {
        using df = DataFrame.fromColumns({
          id: new Int32Array([1, 2]),
          geom: [
            wkbPoint(174.7762, -41.2865),
            wkbPolygon([
              [172.0, -43.5],
              [173.0, -43.5],
              [173.0, -42.5],
              [172.0, -42.5],
              [172.0, -43.5],
            ]),
          ],
        });

        // 1. Plain Parquet has no "geo" footer metadata
        df.writeParquet(plainPath);
        expect(readGeoParquetMeta(plainPath)).toBeNull();

        // 2. Opt-in { geo: { column: "geom" } } auto-computes bbox & geometry_types
        df.writeParquet(autoGeoPath, { geo: { column: "geom" } });
        const meta = readGeoParquetMeta(autoGeoPath);
        expect(meta).not.toBeNull();
        expect(meta!.version).toBe("1.1.0");
        expect(meta!.primary_column).toBe("geom");
        expect(meta!.columns.geom.encoding).toBe("WKB");
        expect(meta!.columns.geom.geometry_types).toEqual(["Point", "Polygon"]);
        expect(meta!.columns.geom.bbox).toEqual([172.0, -43.5, 174.7762, -41.2865]);
        expect("crs" in meta!.columns.geom).toBe(false);

        // 3. Explicit PROJJSON CRS + spherical edges
        const projjson = {
          type: "ProjectedCRS",
          name: "NZGD2000 / New Zealand Transverse Mercator 2000",
          id: { authority: "EPSG", code: 2193 },
        };
        df.writeParquet(customCrsPath, {
          geo: { column: "geom", crs: projjson, edges: "spherical" },
        });
        const customMeta = readGeoParquetMeta(customCrsPath);
        expect(customMeta!.columns.geom.crs).toEqual(projjson);
        expect(customMeta!.columns.geom.edges).toBe("spherical");

        // 4. Explicit crs: null (unknown/local CRS per GeoParquet 1.1.0)
        df.writeParquet(nullCrsPath, {
          geo: { column: "geom", crs: null },
        });
        const nullMeta = readGeoParquetMeta(nullCrsPath);
        expect("crs" in nullMeta!.columns.geom).toBe(true);
        expect(nullMeta!.columns.geom.crs).toBeNull();

        // 5. All-null Binary WKB column must omit bbox (never emit [0,0,0,0] or [Infinity,...])
        const emptyGeomPath = path.join(tmpDir, "all-null-geom.parquet");
        using emptyGeomDf = DataFrame.fromColumns({
          id: new Int32Array([1, 2]),
          geom: {
            offsets: new Uint32Array([0, 0, 0]),
            data: new Uint8Array(0),
            validity: new Uint8Array([0, 0]),
            isUtf8: false,
          },
        });
        emptyGeomDf.writeParquet(emptyGeomPath, { geo: { column: "geom" } });
        const emptyMeta = readGeoParquetMeta(emptyGeomPath);
        expect(emptyMeta).not.toBeNull();
        expect("bbox" in emptyMeta!.columns.geom).toBe(false);
        expect(emptyMeta!.columns.geom.geometry_types).toEqual([]);

        // 6. Validation errors
        expect(() => df.writeParquet(plainPath, { geo: { column: "missing_col" } })).toThrow();
        expect(() => df.writeParquet(plainPath, { geo: { column: "id" } })).toThrow();
        expect(() =>
          df.writeParquet(plainPath, { geo: { column: "geom", bbox: [10, 0, 5, 1] } }),
        ).toThrow();
      }
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });

  test("LazyFrame.sinkParquet writes GeoParquet 1.1.0 footer metadata cleanly", () => {
    const baseline = liveHandleCount();
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "bp-sink-geoparquet-"));
    try {
      const sinkPath = path.join(tmpDir, "streamed.parquet");
      {
        using df = DataFrame.fromColumns({
          name: ["wlg"],
          geom: [wkbPoint(174.7762, -41.2865)],
        });
        using lf = df.lazy();
        lf.sinkParquet(sinkPath, {
          compression: "zstd",
          geo: {
            column: "geom",
            geometryTypes: ["Point"],
            bbox: [174.7762, -41.2865, 174.7762, -41.2865],
          },
        });

        const meta = readGeoParquetMeta(sinkPath);
        expect(meta).not.toBeNull();
        expect(meta!.version).toBe("1.1.0");
        expect(meta!.primary_column).toBe("geom");
        expect(meta!.columns.geom.encoding).toBe("WKB");
        expect(meta!.columns.geom.geometry_types).toEqual(["Point"]);
        expect(meta!.columns.geom.bbox).toEqual([174.7762, -41.2865, 174.7762, -41.2865]);

        using scanLf = LazyFrame.scanParquet(sinkPath);
        using readBack = scanLf.collect({ engine: "in-memory" });
        expect(readBack.height).toBe(1);
      }
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });
});
