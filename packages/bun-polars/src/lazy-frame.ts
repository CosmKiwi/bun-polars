import { ptr } from "bun:ffi";
import {
  bufPtr,
  checkHandle,
  checkStatus,
  encodeJson,
  encodeUtf8,
  getNativeLib,
  readLastError,
  readOwnedString,
} from "./ffi.js";
import { NativeHandle } from "./handle.js";
import { help as helpLookup } from "./help.js";
import type { DataFrame } from "./data-frame.js";
import type {
  CollectOptions,
  CollectPreviewOptions,
  ConcatOptions,
  CsvOptions,
  DType,
  FormatTableOptions,
  HelpOptions,
  HelpResult,
  IterBatchesOptions,
  SchemaField,
  SinkCsvOptions,
  SqlOptions,
  WriteParquetOptions,
} from "./types.js";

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

  /**
   * Lazily scans a Parquet file, glob pattern, URL, or explicit list of Parquet paths.
   */
  static scanParquet(path: string | readonly string[]): LazyFrame {
    const lib = getNativeLib();
    if (Array.isArray(path)) {
      if (path.length === 0) {
        throw new Error("LazyFrame.scanParquet requires at least one path");
      }
      const pathsBytes = encodeJson(path);
      const h = lib.symbols.bp_scan_parquet_files(
        bufPtr(pathsBytes),
        BigInt(pathsBytes.byteLength),
      );
      return new LazyFrame(checkHandle(h, `LazyFrame.scanParquet([${path.length} paths])`));
    }
    const singlePath = path as string;
    const pathBytes = encodeUtf8(singlePath);
    const h = lib.symbols.bp_scan_parquet(bufPtr(pathBytes), BigInt(pathBytes.byteLength));
    return new LazyFrame(checkHandle(h, `LazyFrame.scanParquet("${singlePath}")`));
  }

  /** Lazily scans an NDJSON (newline-delimited JSON) file from disk. */
  static scanNdjson(path: string): LazyFrame {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const h = lib.symbols.bp_scan_ndjson(bufPtr(pathBytes), BigInt(pathBytes.byteLength));
    return new LazyFrame(checkHandle(h, `LazyFrame.scanNdjson("${path}")`));
  }

  static scanCsv(path: string, opts?: CsvOptions): LazyFrame {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const normalizedOpts = opts?.allStrings
      ? { ...opts, inferSchemaLength: 0 }
      : opts;
    const optsBytes = encodeJson(normalizedOpts);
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
   * Executes a standalone Polars SQL query (e.g. `SELECT * FROM read_parquet('...')`
   * or against named tables passed in `tables`) without requiring a `self` frame.
   *
   * Security: By default (`policy: "trusted"`), Polars `SQLContext` resolves file-reading
   * table functions (`read_parquet`, `read_csv`, `read_ndjson`, `read_ipc`) against local paths
   * and URLs. For user- or LLM-generated SQL, pass `{ policy: "restricted", params }` to enforce
   * the fail-closed `sqlparser` AST policy and safe `$1` / `$name` bind parameters, and pair
   * with OS/container isolation for untrusted workloads.
   */
  static sql(
    query: string,
    tables?: Record<string, DataFrame | LazyFrame>,
    opts?: SqlOptions,
  ): LazyFrame {
    const lib = getNativeLib();
    const queryBytes = encodeUtf8(query);
    const tableRefs = tables
      ? Object.entries(tables).map(([name, frame]) => ({
          name,
          handle: frame.rawHandle.toString(),
        }))
      : undefined;
    const tablesBytes = encodeJson(tableRefs);

    const h = opts
      ? (() => {
          const optsBytes = encodeJson(opts);
          return lib.symbols.bp_sql_execute_with_opts(
            0n,
            bufPtr(queryBytes),
            BigInt(queryBytes.byteLength),
            bufPtr(tablesBytes),
            BigInt(tablesBytes.byteLength),
            bufPtr(optsBytes),
            BigInt(optsBytes.byteLength),
          );
        })()
      : lib.symbols.bp_sql_execute(
          0n,
          bufPtr(queryBytes),
          BigInt(queryBytes.byteLength),
          bufPtr(tablesBytes),
          BigInt(tablesBytes.byteLength),
        );
    return new LazyFrame(checkHandle(h, "LazyFrame.sql"));
  }

  /**
   * Executes a Polars SQL query against `self` (plus any named tables) and returns
   * a new `LazyFrame` logical plan.
   *
   * Note: Under Polars 2.0's default streaming engine, `JOIN` and `GROUP BY` do not
   * guarantee input row order — add an explicit `ORDER BY` when deterministic ordering is required.
   *
   * Security: By default (`policy: "trusted"`), Polars `SQLContext` resolves file-reading
   * table functions (`read_parquet`, `read_csv`, `read_ndjson`, `read_ipc`) against local paths
   * and URLs. For user- or LLM-generated SQL, pass `{ policy: "restricted", params }` to enforce
   * the fail-closed `sqlparser` AST policy and safe `$1` / `$name` bind parameters, and pair
   * with OS/container isolation for untrusted workloads.
   */
  sql(
    query: string,
    tables?: Record<string, DataFrame | LazyFrame>,
    opts?: SqlOptions,
  ): LazyFrame {
    const lib = getNativeLib();
    const queryBytes = encodeUtf8(query);
    const tableRefs = tables
      ? Object.entries(tables).map(([name, frame]) => ({
          name,
          handle: frame.rawHandle.toString(),
        }))
      : undefined;
    const tablesBytes = encodeJson(tableRefs);

    const h = opts
      ? (() => {
          const optsBytes = encodeJson(opts);
          return lib.symbols.bp_sql_execute_with_opts(
            this.handle,
            bufPtr(queryBytes),
            BigInt(queryBytes.byteLength),
            bufPtr(tablesBytes),
            BigInt(tablesBytes.byteLength),
            bufPtr(optsBytes),
            BigInt(optsBytes.byteLength),
          );
        })()
      : lib.symbols.bp_sql_execute(
          this.handle,
          bufPtr(queryBytes),
          BigInt(queryBytes.byteLength),
          bufPtr(tablesBytes),
          BigInt(tablesBytes.byteLength),
        );
    return new LazyFrame(checkHandle(h, "LazyFrame.sql"));
  }

  /** Resolves the logical schema without materializing rows (inspects CSV headers / Parquet footers). */
  get schemaFields(): SchemaField[] {
    const lib = getNativeLib();
    const json = readOwnedString((outPtr, outLen) =>
      lib.symbols.bp_lf_schema_json(this.handle, outPtr, outLen),
    );
    return JSON.parse(json) as SchemaField[];
  }

  /** Column names resolved lazily without scanning data rows. */
  get columns(): string[] {
    return this.schemaFields.map((f) => f.name);
  }

  /** Column name → DType map resolved lazily without scanning data rows. */
  get schema(): Record<string, DType> {
    const out: Record<string, DType> = {};
    for (const f of this.schemaFields) {
      out[f.name] = f.dtype;
    }
    return out;
  }

  /** Returns the Polars logical query plan (optimized by default) for inspecting pushdowns. */
  explain(optimized = true): string {
    const lib = getNativeLib();
    return readOwnedString((outPtr, outLen) =>
      lib.symbols.bp_lf_explain(this.handle, optimized ? 1 : 0, outPtr, outLen),
    );
  }

  /** Materializes this `LazyFrame` into an eager `DataFrame`. */
  collect(opts?: CollectOptions): DataFrame {
    if (!dataFrameCtor) {
      throw new Error("DataFrame factory not initialized");
    }
    const lib = getNativeLib();
    let engineTag = 0;
    if (opts?.engine === "streaming") {
      engineTag = 1;
    } else if (opts?.engine === "in-memory") {
      engineTag = 2;
    } else if (opts?.engine === "auto") {
      engineTag = 0;
    } else if (opts?.streaming) {
      engineTag = 1;
    }
    const h = lib.symbols.bp_lf_collect(this.handle, engineTag);
    return dataFrameCtor(checkHandle(h, "LazyFrame.collect"));
  }

  /**
   * Returns a new `LazyFrame` limited to the first `n` rows (stays purely lazy — does not execute).
   */
  head(n = 10): LazyFrame {
    if (!Number.isInteger(n) || n < 0) {
      throw new RangeError(`LazyFrame.head(): n must be a non-negative integer, got ${n}`);
    }
    return this.sql(`SELECT * FROM self LIMIT ${n}`);
  }

  /**
   * Explicitly executes a bounded preview plan (default `limit: 10`, `engine: "in-memory"`)
   * and returns the materialized preview `DataFrame` (dispose with `using`).
   */
  collectPreview(opts?: CollectPreviewOptions): DataFrame {
    const limit = opts?.limit ?? 10;
    const engine = opts?.engine ?? "in-memory";
    using limited = this.head(limit);
    return limited.collect({ engine });
  }

  /**
   * Executes a bounded preview plan (`limit` rows), prints the formatted table preview,
   * immediately disposes the temporary preview `DataFrame`, and returns `this` (`LazyFrame`).
   * Note: unlike `lf.head(n)` (purely lazy), `lf.show()` triggers a bounded execution.
   */
  show(limit = 10, opts?: Omit<FormatTableOptions, "maxRows">): this {
    using preview = this.collectPreview({ limit });
    preview.show(limit, opts);
    return this;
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

  /** Streams this `LazyFrame` directly to a CSV file on disk. */
  sinkCsv(path: string, opts?: SinkCsvOptions): void {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const optsBytes = encodeJson(opts);
    const status = lib.symbols.bp_sink_csv(
      this.handle,
      bufPtr(pathBytes),
      BigInt(pathBytes.byteLength),
      bufPtr(optsBytes),
      BigInt(optsBytes.byteLength),
    );
    checkStatus(status, `LazyFrame.sinkCsv("${path}")`);
  }

  /** Streams this `LazyFrame` directly to an NDJSON file on disk. */
  sinkNdjson(path: string): void {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const status = lib.symbols.bp_sink_ndjson(
      this.handle,
      bufPtr(pathBytes),
      BigInt(pathBytes.byteLength),
    );
    checkStatus(status, `LazyFrame.sinkNdjson("${path}")`);
  }

  /**
   * Streams this `LazyFrame` out-of-core in bounded `DataFrame` batches backed by Polars
   * `sink_batches` with 1-batch channel backpressure.
   *
   * **Ownership & disposal contract:** Each yielded `DataFrame` is automatically disposed
   * before the next batch is pulled (or on normal completion, early `break`, or exception).
   * Breaking out of the loop or disposing the generator immediately cancels and joins the
   * native streaming worker, leaking zero handles.
   */
  *iterBatches(opts?: IterBatchesOptions): Generator<DataFrame, void, void> {
    if (!dataFrameCtor) {
      throw new Error("DataFrame factory not initialized");
    }
    const lib = getNativeLib();
    const optsBytes = encodeJson(opts);
    const streamHandle = checkHandle(
      lib.symbols.bp_lf_iter_batches_open(
        this.handle,
        bufPtr(optsBytes),
        BigInt(optsBytes.byteLength),
      ),
      "LazyFrame.iterBatches",
    );

    const outHandleBuf = new BigUint64Array(1);
    let currentBatch: DataFrame | null = null;
    try {
      while (true) {
        const code = lib.symbols.bp_batch_stream_next(streamHandle, ptr(outHandleBuf));
        if (code === 0) {
          break;
        }
        if (code < 0) {
          const err = readLastError();
          throw new Error(
            err ? `LazyFrame.iterBatches: ${err}` : "LazyFrame.iterBatches: native stream error",
          );
        }
        currentBatch = dataFrameCtor(outHandleBuf[0]);
        yield currentBatch;
        currentBatch.dispose();
        currentBatch = null;
      }
    } finally {
      if (currentBatch !== null) {
        currentBatch.dispose();
      }
      lib.symbols.bp_dispose_handle(streamHandle);
    }
  }

  /**
   * Returns interactive API help for `LazyFrame` (or a specific `LazyFrame` method).
   * Pass `{ format: "json" }` for a structured `HelpResult`.
   */
  help(method?: string, opts?: { format?: "text" }): string;
  help(method: string | undefined, opts: { format: "json" }): HelpResult;
  help(method?: string, opts?: HelpOptions): string | HelpResult;
  help(method?: string, opts?: HelpOptions): string | HelpResult {
    return helpLookup(method ? `LazyFrame.${method}` : "LazyFrame", opts);
  }
}
