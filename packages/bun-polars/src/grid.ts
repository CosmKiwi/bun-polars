import { DataFrame } from "./data-frame.js";
import { bufPtr, checkHandle, encodeJson, getNativeLib } from "./ffi.js";
import { traceCall } from "./trace.js";
import type { CrsMode, GridSpec } from "./types.js";

function f32SlicePtr(arr: Float32Array): ReturnType<typeof bufPtr> {
  if (arr.byteLength === 0) return null;
  return bufPtr(new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength));
}

function f64SlicePtr(arr: Float64Array): ReturnType<typeof bufPtr> {
  if (arr.byteLength === 0) return null;
  return bufPtr(new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength));
}

/**
 * Batch bilinear point sampling over a flat row-major `Float32Array` grid.
 * Normalizes antimeridian longitudes automatically and returns `NaN` for out-of-bounds
 * points or cells touching `NaN`.
 */
export function sampleGridBilinear(
  grid: Float32Array,
  spec: GridSpec,
  xs: Float64Array,
  ys: Float64Array,
): Float32Array {
  if (xs.length !== ys.length) {
    throw new Error(`sampleGridBilinear: xs length (${xs.length}) != ys length (${ys.length})`);
  }
  const lib = getNativeLib();
  const specBytes = encodeJson(spec);
  const h = lib.symbols.bp_grid_sample_bilinear(
    f32SlicePtr(grid),
    grid.length,
    bufPtr(specBytes),
    specBytes.byteLength,
    f64SlicePtr(xs),
    f64SlicePtr(ys),
    xs.length,
  );
  using df = DataFrame.fromHandle(checkHandle(h, "sampleGridBilinear"));
  return df.getTypedArray("value").data as Float32Array;
}

/**
 * Linearly interpolates two equal-length `Float32Array` grid frames (`frameA + (frameB - frameA) * t`).
 */
export function lerpGridFrames(
  frameA: Float32Array,
  frameB: Float32Array,
  t: number,
): Float32Array {
  if (frameA.length !== frameB.length) {
    throw new Error(
      `lerpGridFrames: frameA length (${frameA.length}) != frameB length (${frameB.length})`,
    );
  }
  const lib = getNativeLib();
  const h = lib.symbols.bp_grid_lerp_frames(
    f32SlicePtr(frameA),
    f32SlicePtr(frameB),
    frameA.length,
    t,
  );
  using df = DataFrame.fromHandle(checkHandle(h, "lerpGridFrames"));
  return df.getTypedArray("value").data as Float32Array;
}

/**
 * Extracts stitched marching-squares isoline polylines for `levels` as a `DataFrame`
 * with columns `level` (`Float32`) and `geom_wkb` (`Binary` ISO WKB `LineString`).
 */
export function isolinesFromGrid(
  grid: Float32Array,
  spec: GridSpec,
  levels: Float32Array | readonly number[],
): DataFrame {
  const levelsArr = levels instanceof Float32Array ? levels : Float32Array.from(levels);
  const lib = getNativeLib();
  const specBytes = encodeJson(spec);
  const h = lib.symbols.bp_grid_isolines(
    f32SlicePtr(grid),
    grid.length,
    bufPtr(specBytes),
    specBytes.byteLength,
    f32SlicePtr(levelsArr),
    levelsArr.length,
  );
  return DataFrame.fromHandle(checkHandle(h, "isolinesFromGrid"));
}

/**
 * Extracts watertight filled contour-band polygons between consecutive `thresholds`
 * (`[t0, t1)`, `[t1, t2)`, ..., supporting `Infinity` / `-Infinity`) as a `DataFrame`
 * with columns `band_idx` (`UInt32`), `min_value` (`Float32`), `max_value` (`Float32`),
 * and `geom_wkb` (`Binary` ISO WKB `MultiPolygon`, nullable when a band is empty).
 *
 * Output `geom_wkb` feeds directly into `SpatialIndex`, `df.simplify()`, and `df.triangulatePolygons()`.
 */
export function contoursFromGrid(
  grid: Float32Array,
  spec: GridSpec,
  thresholds: Float32Array | readonly number[],
): DataFrame {
  const threshArr = thresholds instanceof Float32Array ? thresholds : Float32Array.from(thresholds);
  const lib = getNativeLib();
  const specBytes = encodeJson(spec);
  const h = lib.symbols.bp_grid_contours(
    f32SlicePtr(grid),
    grid.length,
    bufPtr(specBytes),
    specBytes.byteLength,
    f32SlicePtr(threshArr),
    threshArr.length,
  );
  return DataFrame.fromHandle(checkHandle(h, "contoursFromGrid"));
}

/** Options for `gridPolygonWeights()`. */
export interface GridPolygonWeightsOptions {
  /** Binary WKB polygon column name on `polygonsDf`. */
  geomCol: string;
  /**
   * Coordinate mode: `"geographic"` (default, `cos(lat)` cell-area weighting + `±360°`
   * antimeridian normalization) or `"projected"` (planar area).
   */
  crsMode?: CrsMode;
}

/**
 * Computes exact normalized cell-to-polygon area weights for a WKB polygon `DataFrame`
 * against a regular `GridSpec` (cell-center convention matching `sampleGridBilinear()`).
 *
 * Returns a sparse `DataFrame` with columns:
 * - `polygon_idx` (`UInt32`): 0-based row index in `polygonsDf`
 * - `cell_idx` (`UInt32`): flattened row-major grid cell index (`row * width + col`)
 * - `area_weight` (`Float64`): normalized overlap weight summing to `1.0` per matched polygon
 *
 * Tiny sub-cell polygons fall back to their interior point / centroid containing cell (`weight = 1.0`).
 */
export function gridPolygonWeights(
  spec: GridSpec,
  polygonsDf: DataFrame,
  opts: GridPolygonWeightsOptions,
): DataFrame {
  return traceCall("execution", "gridPolygonWeights", () => {
    const lib = getNativeLib();
    const payload = encodeJson({
      spec,
      geomCol: opts.geomCol,
      crsMode: opts.crsMode ?? "geographic",
    });
    const h = lib.symbols.bp_grid_polygon_weights(
      polygonsDf.rawHandle,
      bufPtr(payload),
      payload.byteLength,
    );
    return DataFrame.fromHandle(checkHandle(h, "gridPolygonWeights"));
  });
}
