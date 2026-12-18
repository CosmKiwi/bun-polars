import { ptr } from "bun:ffi";
import { DataFrame } from "./data-frame.js";
import { bufPtr, checkHandle, checkStatus, encodeJson, encodeUtf8, getNativeLib } from "./ffi.js";
import { NativeHandle } from "./handle.js";
import { ParquetIndexCache } from "./index-cache.js";
import { traceCall } from "./trace.js";
import type {
  LineIndexOptions,
  LineNearestResult,
  LineWithinToleranceResult,
  PointMatchNearestOptions,
  PointNearestOptions,
  PointWithinToleranceOptions,
} from "./types.js";

const parquetLineIndexCache = new ParquetIndexCache<LineIndex>();
const lenScratch = new BigUint64Array(1);
const lenScratchPtr = ptr(lenScratch);

function f64SlicePtr(arr: Float64Array): ReturnType<typeof bufPtr> {
  if (arr.byteLength === 0) return null;
  return bufPtr(new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength));
}

/**
 * R-Tree linear proximity & snapping index backed by `cosmkiwi-spatial-core`.
 *
 * Indexes individual line segments for tight AABB pruning on curved roads, pipes, and rivers,
 * returning exact snap coordinates `(snapXs, snapYs)`, linear-referencing `fractions` (`0.0..=1.0`
 * over total multipart length), and original `edgeIndices` (`row_idx`) for decoupled demand-to-edge
 * association with `NetworkGraph`.
 *
 * Implements `Disposable` for deterministic cleanup (`using idx = ...`).
 */
export class LineIndex extends NativeHandle {
  /** @internal */
  get rawHandle(): bigint {
    return this.handle;
  }

  /** Number of indexed line features. */
  get length(): number {
    const lib = getNativeLib();
    const status = lib.symbols.bp_line_index_len(this.handle, lenScratchPtr);
    checkStatus(status, "LineIndex.length");
    return Number(lenScratch[0]);
  }

  /** Builds a `LineIndex` from `(idCol, geomCol)` WKB `LineString`/`MultiLineString` columns. */
  static fromWkb(df: DataFrame, opts: LineIndexOptions): LineIndex {
    const lib = getNativeLib();
    const idBytes = encodeUtf8(opts.idCol);
    const geomBytes = encodeUtf8(opts.geomCol);
    const h = lib.symbols.bp_line_index_from_wkb_df(
      df.rawHandle,
      bufPtr(idBytes),
      idBytes.byteLength,
      bufPtr(geomBytes),
      geomBytes.byteLength,
    );
    return new LineIndex(checkHandle(h, "LineIndex.fromWkb"));
  }

  /**
   * Loads and caches a `LineIndex` from a Parquet file keyed by `(resolvedPath, idCol, geomCol, mtimeMs)`.
   * Cached instances are owned by the cache — call `LineIndex.clearCache()` to release them.
   */
  static fromParquetCached(filePath: string, opts: LineIndexOptions): LineIndex {
    return parquetLineIndexCache.getOrLoad(filePath, [opts.idCol, opts.geomCol], (absPath) => {
      using df = DataFrame.readParquet(absPath, { columns: [opts.idCol, opts.geomCol] });
      return LineIndex.fromWkb(df, opts);
    });
  }

  /** Disposes and removes all cached `LineIndex` instances created via `fromParquetCached`. */
  static clearCache(): void {
    parquetLineIndexCache.clear();
  }

  /**
   * Batch nearest-line snapping over flat `Float64Array` coordinate slices.
   * No-match rows return `null` in `lineIds[i]`, `0xFFFFFFFF` in `edgeIndices[i]`, and `NaN` in float arrays.
   */
  nearest(xs: Float64Array, ys: Float64Array, opts: PointNearestOptions = {}): LineNearestResult {
    return traceCall(
      "execution",
      "LineIndex.nearest",
      () => {
        if (xs.length !== ys.length) {
          throw new Error(`LineIndex.nearest: xs length (${xs.length}) != ys length (${ys.length})`);
        }
        const lib = getNativeLib();
        const optsBytes = encodeJson({
          maxDistanceMeters: opts.maxDistanceMeters,
          crsMode: opts.crsMode ?? "geographic",
        });
        const h = lib.symbols.bp_line_index_nearest_coords(
          this.handle,
          f64SlicePtr(xs),
          f64SlicePtr(ys),
          xs.length,
          bufPtr(optsBytes),
          optsBytes.byteLength,
        );
        using df = DataFrame.fromHandle(checkHandle(h, "LineIndex.nearest"));
        const idView = df.getStringView("line_id");
        const lineIds: (string | null)[] = new Array(idView.length);
        for (let i = 0; i < idView.length; i++) {
          lineIds[i] = idView.get(i);
        }
        return {
          lineIds,
          edgeIndices: df.getTypedArray("edge_idx").data as Uint32Array,
          distances: df.getTypedArray("distance_m").data as Float64Array,
          snapXs: df.getTypedArray("snap_x").data as Float64Array,
          snapYs: df.getTypedArray("snap_y").data as Float64Array,
          fractions: df.getTypedArray("fraction").data as Float64Array,
        };
      },
      { count: xs.length, crsMode: opts.crsMode ?? "geographic" },
    );
  }

  /**
   * Batch radius snapping returning all lines within `radiusMeters` of each `(xs[i], ys[i])`,
   * deduplicated to the closest segment per `(queryIdx, line)`.
   */
  withinTolerance(
    xs: Float64Array,
    ys: Float64Array,
    radiusMeters: number,
    opts: PointWithinToleranceOptions = {},
  ): LineWithinToleranceResult {
    if (xs.length !== ys.length) {
      throw new Error(
        `LineIndex.withinTolerance: xs length (${xs.length}) != ys length (${ys.length})`,
      );
    }
    const lib = getNativeLib();
    const optsBytes = encodeJson({
      radiusMeters,
      crsMode: opts.crsMode ?? "geographic",
    });
    const h = lib.symbols.bp_line_index_within_tolerance_coords(
      this.handle,
      f64SlicePtr(xs),
      f64SlicePtr(ys),
      xs.length,
      bufPtr(optsBytes),
      optsBytes.byteLength,
    );
    using df = DataFrame.fromHandle(checkHandle(h, "LineIndex.withinTolerance"));
    const idView = df.getStringView("line_id");
    const lineIds: string[] = new Array(idView.length);
    for (let i = 0; i < idView.length; i++) {
      lineIds[i] = idView.getOrEmpty(i);
    }
    return {
      queryIndices: df.getTypedArray("query_idx").data as Uint32Array,
      lineIds,
      edgeIndices: df.getTypedArray("edge_idx").data as Uint32Array,
      distances: df.getTypedArray("distance_m").data as Float64Array,
      snapXs: df.getTypedArray("snap_x").data as Float64Array,
      snapYs: df.getTypedArray("snap_y").data as Float64Array,
      fractions: df.getTypedArray("fraction").data as Float64Array,
    };
  }

  /**
   * Appends nearest-line snapping columns (`line_id`, `edge_idx`, `distance_m`, `snap_x`, `snap_y`, `fraction`)
   * onto a `DataFrame` (producing a decoupled demand-to-edge association table for `NetworkGraph`).
   */
  matchNearest(
    df: DataFrame,
    xCol: string,
    yCol: string,
    opts: PointMatchNearestOptions = {},
  ): DataFrame {
    const lib = getNativeLib();
    const optsBytes = encodeJson({
      xCol,
      yCol,
      targetCol: opts.targetCol ?? "line_id",
      distanceCol: opts.distanceCol ?? "distance_m",
      maxDistanceMeters: opts.maxDistanceMeters,
      crsMode: opts.crsMode ?? "geographic",
    });
    const h = lib.symbols.bp_line_index_match_nearest_df(
      this.handle,
      df.rawHandle,
      bufPtr(optsBytes),
      optsBytes.byteLength,
    );
    return DataFrame.fromHandle(checkHandle(h, "LineIndex.matchNearest"));
  }

  /**
   * Evaluates `withinTolerance` over `(xCol, yCol)` columns of a `DataFrame`, returning a pair table
   * `DataFrame` (`query_idx`, `line_id`, `edge_idx`, `distance_m`, `snap_x`, `snap_y`, `fraction`).
   */
  withinToleranceDf(
    df: DataFrame,
    xCol: string,
    yCol: string,
    radiusMeters: number,
    opts: PointWithinToleranceOptions = {},
  ): DataFrame {
    const lib = getNativeLib();
    const optsBytes = encodeJson({
      xCol,
      yCol,
      radiusMeters,
      crsMode: opts.crsMode ?? "geographic",
    });
    const h = lib.symbols.bp_line_index_within_tolerance_df(
      this.handle,
      df.rawHandle,
      bufPtr(optsBytes),
      optsBytes.byteLength,
    );
    return DataFrame.fromHandle(checkHandle(h, "LineIndex.withinToleranceDf"));
  }
}
