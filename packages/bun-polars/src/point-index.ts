import { ptr } from "bun:ffi";
import { DataFrame } from "./data-frame.js";
import { bufPtr, checkHandle, checkStatus, encodeJson, encodeUtf8, getNativeLib } from "./ffi.js";
import { NativeHandle } from "./handle.js";
import { ParquetIndexCache } from "./index-cache.js";
import { traceCall } from "./trace.js";
import type {
  PointIndexCoordsOptions,
  PointIndexParquetOptions,
  PointIndexWkbOptions,
  PointMatchNearestOptions,
  PointNearestOptions,
  PointNearestResult,
  PointWithinToleranceOptions,
  PointWithinToleranceResult,
} from "./types.js";

const parquetPointIndexCache = new ParquetIndexCache<PointIndex>();
const lenScratch = new BigUint64Array(1);
const lenScratchPtr = ptr(lenScratch);

function f64SlicePtr(arr: Float64Array): ReturnType<typeof bufPtr> {
  if (arr.byteLength === 0) return null;
  return bufPtr(new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength));
}

function isWkbOptions(opts: PointIndexParquetOptions): opts is PointIndexWkbOptions {
  return "geomCol" in opts;
}

/**
 * R-Tree point proximity index backed by `cosmkiwi-spatial-core`.
 *
 * Supports exact `geographic` (Haversine meters with high-latitude and antimeridian-safe
 * conservative AABB pruning) and `projected` (Euclidean) nearest-neighbor and radius queries.
 * Implements `Disposable` for deterministic cleanup (`using idx = ...`).
 */
export class PointIndex extends NativeHandle {
  /** @internal */
  get rawHandle(): bigint {
    return this.handle;
  }

  /** Number of finite points stored in this index. */
  get length(): number {
    const lib = getNativeLib();
    const status = lib.symbols.bp_point_index_len(this.handle, lenScratchPtr);
    checkStatus(status, "PointIndex.length");
    return Number(lenScratch[0]);
  }

  /** Builds a `PointIndex` from `(idCol, xCol, yCol)` columns of a `DataFrame`. */
  static fromCoords(df: DataFrame, opts: PointIndexCoordsOptions): PointIndex {
    const lib = getNativeLib();
    const idBytes = encodeUtf8(opts.idCol);
    const xBytes = encodeUtf8(opts.xCol);
    const yBytes = encodeUtf8(opts.yCol);
    const h = lib.symbols.bp_point_index_from_coords_df(
      df.rawHandle,
      bufPtr(idBytes),
      idBytes.byteLength,
      bufPtr(xBytes),
      xBytes.byteLength,
      bufPtr(yBytes),
      yBytes.byteLength,
    );
    return new PointIndex(checkHandle(h, "PointIndex.fromCoords"));
  }

  /** Builds a `PointIndex` from `(idCol, geomCol)` WKB `Point`/`MultiPoint` columns of a `DataFrame`. */
  static fromWkb(df: DataFrame, opts: PointIndexWkbOptions): PointIndex {
    const lib = getNativeLib();
    const idBytes = encodeUtf8(opts.idCol);
    const geomBytes = encodeUtf8(opts.geomCol);
    const h = lib.symbols.bp_point_index_from_wkb_df(
      df.rawHandle,
      bufPtr(idBytes),
      idBytes.byteLength,
      bufPtr(geomBytes),
      geomBytes.byteLength,
    );
    return new PointIndex(checkHandle(h, "PointIndex.fromWkb"));
  }

  /**
   * Loads and caches a `PointIndex` from a Parquet file keyed by `(resolvedPath, columns, mtimeMs)`.
   * Cached instances are owned by the cache — call `PointIndex.clearCache()` to release them.
   */
  static fromParquetCached(filePath: string, opts: PointIndexParquetOptions): PointIndex {
    if (isWkbOptions(opts)) {
      return parquetPointIndexCache.getOrLoad(
        filePath,
        ["wkb", opts.idCol, opts.geomCol],
        (absPath) => {
          using df = DataFrame.readParquet(absPath, { columns: [opts.idCol, opts.geomCol] });
          return PointIndex.fromWkb(df, opts);
        },
      );
    }
    return parquetPointIndexCache.getOrLoad(
      filePath,
      ["coords", opts.idCol, opts.xCol, opts.yCol],
      (absPath) => {
        using df = DataFrame.readParquet(absPath, {
          columns: [opts.idCol, opts.xCol, opts.yCol],
        });
        return PointIndex.fromCoords(df, opts);
      },
    );
  }

  /** Disposes and removes all cached `PointIndex` instances created via `fromParquetCached`. */
  static clearCache(): void {
    parquetPointIndexCache.clear();
  }

  /**
   * Batch nearest-point lookup over flat `Float64Array` coordinate slices.
   * No-match rows return `null` in `ids[i]` and `NaN` in `distances[i]`.
   */
  nearest(xs: Float64Array, ys: Float64Array, opts: PointNearestOptions = {}): PointNearestResult {
    return traceCall(
      "execution",
      "PointIndex.nearest",
      () => {
        if (xs.length !== ys.length) {
          throw new Error(
            `PointIndex.nearest: xs length (${xs.length}) != ys length (${ys.length})`,
          );
        }
        const lib = getNativeLib();
        const optsBytes = encodeJson({
          maxDistanceMeters: opts.maxDistanceMeters,
          crsMode: opts.crsMode ?? "geographic",
        });
        const h = lib.symbols.bp_point_index_nearest_coords(
          this.handle,
          f64SlicePtr(xs),
          f64SlicePtr(ys),
          xs.length,
          bufPtr(optsBytes),
          optsBytes.byteLength,
        );
        using df = DataFrame.fromHandle(checkHandle(h, "PointIndex.nearest"));
        const idView = df.getStringView("target_id");
        const ids: (string | null)[] = new Array(idView.length);
        for (let i = 0; i < idView.length; i++) {
          ids[i] = idView.get(i);
        }
        const distances = df.getTypedArray("distance_m").data as Float64Array;
        return { ids, distances };
      },
      { count: xs.length, crsMode: opts.crsMode ?? "geographic" },
    );
  }

  /**
   * Batch radius lookup returning all indexed points within `radiusMeters` of each `(xs[i], ys[i])`.
   */
  withinTolerance(
    xs: Float64Array,
    ys: Float64Array,
    radiusMeters: number,
    opts: PointWithinToleranceOptions = {},
  ): PointWithinToleranceResult {
    if (xs.length !== ys.length) {
      throw new Error(
        `PointIndex.withinTolerance: xs length (${xs.length}) != ys length (${ys.length})`,
      );
    }
    const lib = getNativeLib();
    const optsBytes = encodeJson({
      radiusMeters,
      crsMode: opts.crsMode ?? "geographic",
    });
    const h = lib.symbols.bp_point_index_within_tolerance_coords(
      this.handle,
      f64SlicePtr(xs),
      f64SlicePtr(ys),
      xs.length,
      bufPtr(optsBytes),
      optsBytes.byteLength,
    );
    using df = DataFrame.fromHandle(checkHandle(h, "PointIndex.withinTolerance"));
    const queryIndices = df.getTypedArray("query_idx").data as Uint32Array;
    const idView = df.getStringView("target_id");
    const targetIds: string[] = new Array(idView.length);
    for (let i = 0; i < idView.length; i++) {
      targetIds[i] = idView.getOrEmpty(i);
    }
    const distances = df.getTypedArray("distance_m").data as Float64Array;
    return { queryIndices, targetIds, distances };
  }

  /** Appends nearest-point ID and distance columns onto a `DataFrame`. */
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
      targetCol: opts.targetCol ?? "nearest_id",
      distanceCol: opts.distanceCol ?? "distance_m",
      maxDistanceMeters: opts.maxDistanceMeters,
      crsMode: opts.crsMode ?? "geographic",
    });
    const h = lib.symbols.bp_point_index_match_nearest_df(
      this.handle,
      df.rawHandle,
      bufPtr(optsBytes),
      optsBytes.byteLength,
    );
    return DataFrame.fromHandle(checkHandle(h, "PointIndex.matchNearest"));
  }

  /**
   * Evaluates `withinTolerance` over `(xCol, yCol)` columns of a `DataFrame`,
   * returning a pair table `DataFrame` (`query_idx`, `target_id`, `distance_m`).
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
    const h = lib.symbols.bp_point_index_within_tolerance_df(
      this.handle,
      df.rawHandle,
      bufPtr(optsBytes),
      optsBytes.byteLength,
    );
    return DataFrame.fromHandle(checkHandle(h, "PointIndex.withinToleranceDf"));
  }
}
