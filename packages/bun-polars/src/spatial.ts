import { bufPtr, checkHandle, encodeUtf8, getNativeLib } from "./ffi.js";
import { NativeHandle } from "./handle.js";
import { ParquetIndexCache } from "./index-cache.js";
import { DataFrame } from "./data-frame.js";
import type { MatchStrategy, SpatialIndexOptions } from "./types.js";

const parquetIndexCache = new ParquetIndexCache<SpatialIndex>();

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
}
