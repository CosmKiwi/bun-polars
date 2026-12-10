import {
  bufPtr,
  checkHandle,
  checkStatus,
  encodeJson,
  encodeUtf8,
  getNativeLib,
} from "./ffi";
import { NativeHandle } from "./handle";
import type { DataFrame } from "./data-frame";
import type {
  CollectOptions,
  ConcatOptions,
  CsvOptions,
  WriteParquetOptions,
} from "./types";

let dataFrameCtor: ((handle: bigint) => DataFrame) | null = null;

/** Internal hook to break circular import between LazyFrame and DataFrame. */
export function registerDataFrameFactory(factory: (handle: bigint) => DataFrame): void {
  dataFrameCtor = factory;
}

export class LazyFrame extends NativeHandle {
  /** @internal */
  static fromHandle(handle: bigint): LazyFrame {
    return new LazyFrame(handle);
  }

  /** @internal */
  get rawHandle(): bigint {
    return this.handle;
  }

  static scanParquet(path: string): LazyFrame {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const h = lib.symbols.bp_scan_parquet(bufPtr(pathBytes), BigInt(pathBytes.byteLength));
    return new LazyFrame(checkHandle(h, `LazyFrame.scanParquet("${path}")`));
  }

  static scanCsv(path: string, opts?: CsvOptions): LazyFrame {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const optsBytes = encodeJson(opts);
    const h = lib.symbols.bp_scan_csv(
      bufPtr(pathBytes),
      BigInt(pathBytes.byteLength),
      bufPtr(optsBytes),
      BigInt(optsBytes.byteLength),
    );
    return new LazyFrame(checkHandle(h, `LazyFrame.scanCsv("${path}")`));
  }

  static concat(frames: readonly (LazyFrame | DataFrame)[], opts?: ConcatOptions): LazyFrame {
    if (frames.length === 0) {
      throw new Error("LazyFrame.concat requires at least one frame");
    }
    const lib = getNativeLib();
    const handles = new BigUint64Array(frames.length);
    for (let i = 0; i < frames.length; i++) {
      handles[i] = frames[i].rawHandle;
    }
    const howTag = opts?.how === "diagonal" ? 1 : 0;
    const h = lib.symbols.bp_lf_concat(bufPtr(handles), BigInt(handles.length), howTag);
    return new LazyFrame(checkHandle(h, "LazyFrame.concat"));
  }

  /**
   * Executes a Polars SQL query against `self` (plus any named tables) and returns
   * a new `LazyFrame` logical plan.
   */
  sql(query: string, tables?: Record<string, DataFrame | LazyFrame>): LazyFrame {
    const lib = getNativeLib();
    const queryBytes = encodeUtf8(query);
    const tableRefs = tables
      ? Object.entries(tables).map(([name, frame]) => ({
          name,
          handle: frame.rawHandle.toString(),
        }))
      : undefined;
    const tablesBytes = encodeJson(tableRefs);

    const h = lib.symbols.bp_sql_execute(
      this.handle,
      bufPtr(queryBytes),
      BigInt(queryBytes.byteLength),
      bufPtr(tablesBytes),
      BigInt(tablesBytes.byteLength),
    );
    return new LazyFrame(checkHandle(h, "LazyFrame.sql"));
  }

  /** Materializes this `LazyFrame` into an eager `DataFrame`. */
  collect(opts?: CollectOptions): DataFrame {
    if (!dataFrameCtor) {
      throw new Error("DataFrame factory not initialized");
    }
    const lib = getNativeLib();
    const streaming = opts?.streaming ? 1 : 0;
    const h = lib.symbols.bp_lf_collect(this.handle, streaming);
    return dataFrameCtor(checkHandle(h, "LazyFrame.collect"));
  }

  /** Streams this `LazyFrame` directly to a Parquet file on disk. */
  sinkParquet(path: string, opts?: WriteParquetOptions): void {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const optsBytes = encodeJson(opts);
    const status = lib.symbols.bp_sink_parquet(
      this.handle,
      bufPtr(pathBytes),
      BigInt(pathBytes.byteLength),
      bufPtr(optsBytes),
      BigInt(optsBytes.byteLength),
    );
    checkStatus(status, `LazyFrame.sinkParquet("${path}")`);
  }
}
