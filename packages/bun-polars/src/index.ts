import { bufPtr, checkStatus, encodeUtf8, getNativeLib, readOwnedString } from "./ffi.js";
import { traceCall } from "./trace.js";
import type { GeoParquetMetadata } from "./types.js";

export { Column } from "./column.js";
export { DataFrame, type ColumnarValue } from "./data-frame.js";
export {
  contoursFromGrid,
  gridPolygonWeights,
  isolinesFromGrid,
  lerpGridFrames,
  sampleGridBilinear,
  type GridPolygonWeightsOptions,
} from "./grid.js";
export { NativeHandle } from "./handle.js";
export { help } from "./help.js";
export { LazyFrame } from "./lazy-frame.js";
export { LineIndex } from "./line-index.js";
export { NetworkGraph } from "./network.js";
export { PointIndex } from "./point-index.js";
export { SpatialIndex } from "./spatial.js";
export { diffProfile } from "./validate.js";
export { BinaryView, StringView } from "./views.js";
export type * from "./types.js";

/** Returns the native `bun-polars-ffi` crate version. */
export function nativeVersion(): string {
  const lib = getNativeLib();
  return readOwnedString((outPtr, outLen) => lib.symbols.bp_version(outPtr, outLen));
}

/** Returns the resolved Rust `polars` version compiled into the native library. */
export function polarsVersion(): string {
  const lib = getNativeLib();
  return readOwnedString((outPtr, outLen) => lib.symbols.bp_polars_version(outPtr, outLen));
}

/** Returns the number of currently live native handles in the Rust registry. */
export function liveHandleCount(): number {
  return Number(getNativeLib().symbols.bp_live_handle_count());
}

/** Runs the native FFI smoke check verifying Polars + spatial-core linkage. */
export function smokeTest(): void {
  const status = getNativeLib().symbols.bp_smoke_test();
  checkStatus(status, "bp_smoke_test");
}

/**
 * Reads only the Parquet file footer and returns parsed GeoParquet 1.1.0 `"geo"` metadata
 * (or `null` if the file is a plain Parquet without `"geo"` key-value metadata).
 * Performs zero row-group reads.
 */
export function readGeoParquetMeta(path: string): GeoParquetMetadata | null {
  return traceCall("execution", "readGeoParquetMeta", () => {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const raw = readOwnedString((outPtr, outLen) =>
      lib.symbols.bp_read_geoparquet_meta(
        bufPtr(pathBytes),
        pathBytes.byteLength,
        outPtr,
        outLen,
      ),
    );
    if (!raw) return null;
    return JSON.parse(raw) as GeoParquetMetadata;
  });
}
