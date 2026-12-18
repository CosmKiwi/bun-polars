import { bufPtr, checkHandle, encodeJson, encodeUtf8, getNativeLib } from "./ffi.js";
import { NativeHandle } from "./handle.js";
import { ParquetIndexCache } from "./index-cache.js";
import { DataFrame } from "./data-frame.js";
import type {
  MatchStrategy,
  PointMatchNearestOptions,
  PointNearestOptions,
  PointNearestResult,
  SpatialIndexOptions,
} from "./types.js";

const parquetIndexCache = new ParquetIndexCache<SpatialIndex>();

function f64SlicePtr(arr: Float64Array): ReturnType<typeof bufPtr> {
  if (arr.byteLength === 0) return null;
  return bufPtr(new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength));
}

/**
 * R-Tree spatial index backed by `cosmkiwi-spatial-core`.
 * Implements `Disposable` for deterministic cleanup (`using idx = ...`).
 */
export class SpatialIndex extends NativeHandle {
  /** @internal */
  get rawHandle(): bigint {
    return this.handle;
  }

  /** Builds a `SpatialIndex` from a `DataFrame` containing polygon IDs and WKB geometries. */
  static fromDataFrame(df: DataFrame, opts: SpatialIndexOptions): SpatialIndex {
    const lib = getNativeLib();
    const idBytes = encodeUtf8(opts.idCol);
    const geomBytes = encodeUtf8(opts.geomCol);
    const h = lib.symbols.bp_spatial_index_from_df(
      df.rawHandle,
      bufPtr(idBytes),
      BigInt(idBytes.byteLength),
      bufPtr(geomBytes),
      BigInt(geomBytes.byteLength),
    );
    return new SpatialIndex(checkHandle(h, "SpatialIndex.fromDataFrame"));
  }

  /**
   * Loads and caches a `SpatialIndex` from a Parquet boundary layer keyed by
   * `(resolvedPath, idCol, geomCol, mtimeMs)` so reference layers are indexed once per run.
   *
   * Cached instances are owned by the cache — call `SpatialIndex.clearCache()` to release them
   * rather than disposing a cached instance individually.
   */
  static fromParquetCached(filePath: string, opts: SpatialIndexOptions): SpatialIndex {
    return parquetIndexCache.getOrLoad(filePath, [opts.idCol, opts.geomCol], (absPath) => {
      using df = DataFrame.readParquet(absPath, { columns: [opts.idCol, opts.geomCol] });
      return SpatialIndex.fromDataFrame(df, opts);
    });
  }

  /** Disposes and removes all cached `SpatialIndex` instances created via `fromParquetCached`. */
  static clearCache(): void {
    parquetIndexCache.clear();
  }

  /** Parallel point-in-polygon matching over `(xCol, yCol)` columns on `df`. */
  matchPoints(df: DataFrame, xCol: string, yCol: string, targetCol: string): DataFrame {
    const lib = getNativeLib();
    const xBytes = encodeUtf8(xCol);
    const yBytes = encodeUtf8(yCol);
    const targetBytes = encodeUtf8(targetCol);
    const h = lib.symbols.bp_spatial_index_query_points(
      this.handle,
      df.rawHandle,
      bufPtr(xBytes),
      BigInt(xBytes.byteLength),
      bufPtr(yBytes),
      BigInt(yBytes.byteLength),
      bufPtr(targetBytes),
      BigInt(targetBytes.byteLength),
    );
    return DataFrame.fromHandle(checkHandle(h, "SpatialIndex.matchPoints"));
  }

  /** Parallel polygon matching over a WKB geometry column using `point | centroid | midpoint`. */
  matchGeometries(
    df: DataFrame,
    geomCol: string,
    targetCol: string,
    strategy: MatchStrategy = "point",
  ): DataFrame {
    const lib = getNativeLib();
    const geomBytes = encodeUtf8(geomCol);
    const targetBytes = encodeUtf8(targetCol);
    const stratBytes = encodeUtf8(strategy);
    const h = lib.symbols.bp_spatial_index_query_wkb(
      this.handle,
      df.rawHandle,
      bufPtr(geomBytes),
      BigInt(geomBytes.byteLength),
      bufPtr(targetBytes),
      BigInt(targetBytes.byteLength),
      bufPtr(stratBytes),
      BigInt(stratBytes.byteLength),
    );
    return DataFrame.fromHandle(checkHandle(h, "SpatialIndex.matchGeometries"));
  }

  /**
   * Batch nearest-polygon lookup over flat `Float64Array` coordinate slices.
   * Points inside a polygon return distance `0`; points inside an interior hole return the
   * distance to the nearest hole edge (or another closer polygon). No-match rows return
   * `null` in `ids[i]` and `NaN` in `distances[i]`.
   */
  nearest(xs: Float64Array, ys: Float64Array, opts: PointNearestOptions = {}): PointNearestResult {
    if (xs.length !== ys.length) {
      throw new Error(
        `SpatialIndex.nearest: xs length (${xs.length}) != ys length (${ys.length})`,
      );
    }
    const lib = getNativeLib();
    const optsBytes = encodeJson({
      maxDistanceMeters: opts.maxDistanceMeters,
      crsMode: opts.crsMode ?? "geographic",
    });
    const h = lib.symbols.bp_spatial_index_nearest_coords(
      this.handle,
      f64SlicePtr(xs),
      f64SlicePtr(ys),
      xs.length,
      bufPtr(optsBytes),
      optsBytes.byteLength,
    );
    using df = DataFrame.fromHandle(checkHandle(h, "SpatialIndex.nearest"));
    const idView = df.getStringView("target_id");
    const ids: (string | null)[] = new Array(idView.length);
    for (let i = 0; i < idView.length; i++) {
      ids[i] = idView.get(i);
    }
    const distances = df.getTypedArray("distance_m").data as Float64Array;
    return { ids, distances };
  }

  /** Appends nearest-polygon ID and distance columns onto a `DataFrame`. */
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
    const h = lib.symbols.bp_spatial_index_match_nearest_df(
      this.handle,
      df.rawHandle,
      bufPtr(optsBytes),
      optsBytes.byteLength,
    );
    return DataFrame.fromHandle(checkHandle(h, "SpatialIndex.matchNearest"));
  }
}
