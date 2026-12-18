import { ptr } from "bun:ffi";
import { Column } from "./column.js";
import {
  bufPtr,
  checkHandle,
  checkStatus,
  copyAndFreeBytes,
  encodeJson,
  encodeUtf8,
  getNativeLib,
  readOwnedBytes,
  readOwnedString,
  scalarU64Scratch,
  toOwnedArrayBuffer,
} from "./ffi.js";
import { formatDataFrameTable } from "./format.js";
import { NativeHandle } from "./handle.js";
import { help as helpLookup } from "./help.js";
import { LazyFrame, registerDataFrameFactory } from "./lazy-frame.js";
import {
  isTypedArrayDType,
  readRowCell,
  readSingleNativeScalar,
} from "./scalar.js";
import type { SpatialIndex } from "./spatial.js";
import { validateDataFrame } from "./validate.js";
import type {
  AllocateLineOptions,
  Bounds,
  CentroidsBuffers,
  ColumnInput,
  ColumnScalar,
  ConcatOptions,
  CsvOptions,
  DataContract,
  DataFrameProfile,
  DType,
  FormatTableOptions,
  GeometryBoundsBuffers,
  GeometryLengthOptions,
  Hash64Options,
  HelpOptions,
  HelpResult,
  NullableTypedArrayInput,
  NumericTypedArray,
  PackedBinaryColumnInput,
  PolygonCentroidsOptions,
  ProfileOptions,
  ReadParquetOptions,
  SchemaField,
  SimplifyOptions,
  SqlOptions,
  ToRowsOptions,
  ToTypedArrayOptions,
  TriangulationBuffers,
  TypedArrayResult,
  UnixDateFormat,
  UnixDateOptions,
  ValidationReport,
  WriteParquetOptions,
} from "./types.js";
import type { BinaryView, StringView } from "./views.js";

export type ColumnarValue = TypedArrayResult | StringView | BinaryView;

const DTYPE_U8 = 1;
const DTYPE_U16 = 2;
const DTYPE_U32 = 3;
const DTYPE_U64 = 4;
const DTYPE_I8 = 5;
const DTYPE_I16 = 6;
const DTYPE_I32 = 7;
const DTYPE_I64 = 8;
const DTYPE_F32 = 9;
const DTYPE_F64 = 10;
const DTYPE_BOOL = 11;

function typedArrayDtypeTag(arr: NumericTypedArray): number {
  if (arr instanceof Uint8Array) return DTYPE_U8;
  if (arr instanceof Uint16Array) return DTYPE_U16;
  if (arr instanceof Uint32Array) return DTYPE_U32;
  if (arr instanceof BigUint64Array) return DTYPE_U64;
  if (arr instanceof Int8Array) return DTYPE_I8;
  if (arr instanceof Int16Array) return DTYPE_I16;
  if (arr instanceof Int32Array) return DTYPE_I32;
  if (arr instanceof BigInt64Array) return DTYPE_I64;
  if (arr instanceof Float32Array) return DTYPE_F32;
  if (arr instanceof Float64Array) return DTYPE_F64;
  throw new Error("Unsupported TypedArray instance");
}

function isTypedArray(value: unknown): value is NumericTypedArray {
  return ArrayBuffer.isView(value) && !(value instanceof DataView);
}

function isPackedBinaryInput(value: unknown): value is PackedBinaryColumnInput {
  return (
    typeof value === "object" &&
    value !== null &&
    !Array.isArray(value) &&
    "offsets" in value &&
    "data" in value &&
    (value as PackedBinaryColumnInput).offsets instanceof Uint32Array &&
    (value as PackedBinaryColumnInput).data instanceof Uint8Array
  );
}

function isNullableTypedInput(value: unknown): value is NullableTypedArrayInput {
  return (
    typeof value === "object" &&
    value !== null &&
    !Array.isArray(value) &&
    !("offsets" in value) &&
    "data" in value &&
    isTypedArray((value as NullableTypedArrayInput).data)
  );
}

function appendColumnInput(dfHandle: bigint, name: string, input: ColumnInput): void {
  const lib = getNativeLib();
  const nameBytes = encodeUtf8(name);

  if (isTypedArray(input)) {
    const tag = typedArrayDtypeTag(input);
    const bytes = new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
    const status = lib.symbols.bp_df_append_typed_col(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      tag,
      bufPtr(bytes),
      BigInt(bytes.byteLength),
      BigInt(input.length),
      null,
      0n,
    );
    checkStatus(status, `fromColumns("${name}")`);
    return;
  }

  if (isPackedBinaryInput(input)) {
    if (input.data.byteLength > 0xffff_ffff) {
      throw new RangeError(
        `fromColumns("${name}"): packed data buffer (${input.data.byteLength} bytes) exceeds Uint32Array offset limit (4,294,967,295 bytes)`,
      );
    }
    if (input.offsets.length === 0) {
      throw new RangeError(`fromColumns("${name}"): offsets must have length >= 1`);
    }
    const rowCount = input.offsets.length - 1;
    if (input.validity && input.validity.byteLength !== rowCount) {
      throw new RangeError(
        `fromColumns("${name}"): validity length (${input.validity.byteLength}) must equal rowCount (${rowCount})`,
      );
    }
    const status = lib.symbols.bp_df_append_binary_col(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      input.isUtf8 ? 1 : 0,
      bufPtr(input.offsets),
      BigInt(input.offsets.length),
      bufPtr(input.data),
      BigInt(input.data.byteLength),
      input.validity ? bufPtr(input.validity) : null,
      BigInt(input.validity?.byteLength ?? 0),
    );
    checkStatus(status, `fromColumns("${name}")`);
    return;
  }

  if (isNullableTypedInput(input)) {
    const tag = typedArrayDtypeTag(input.data);
    const bytes = new Uint8Array(
      input.data.buffer,
      input.data.byteOffset,
      input.data.byteLength,
    );
    const val = input.validity;
    const status = lib.symbols.bp_df_append_typed_col(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      tag,
      bufPtr(bytes),
      BigInt(bytes.byteLength),
      BigInt(input.data.length),
      bufPtr(val),
      BigInt(val?.byteLength ?? 0),
    );
    checkStatus(status, `fromColumns("${name}")`);
    return;
  }

  if (!Array.isArray(input)) {
    throw new Error(`Unsupported column input for "${name}"`);
  }

  const len = input.length;
  const firstNonNull = input.find((v) => v !== null && v !== undefined);

  if (firstNonNull === undefined || typeof firstNonNull === "number") {
    const data = new Float64Array(len);
    let hasNull = false;
    const validity = new Uint8Array(len);
    for (let i = 0; i < len; i++) {
      const v = input[i];
      if (v === null || v === undefined) {
        hasNull = true;
        validity[i] = 0;
      } else {
        data[i] = Number(v);
        validity[i] = 1;
      }
    }
    const bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    const status = lib.symbols.bp_df_append_typed_col(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      DTYPE_F64,
      bufPtr(bytes),
      BigInt(bytes.byteLength),
      BigInt(len),
      hasNull ? bufPtr(validity) : null,
      hasNull ? BigInt(len) : 0n,
    );
    checkStatus(status, `fromColumns("${name}")`);
    return;
  }

  if (typeof firstNonNull === "bigint") {
    const data = new BigInt64Array(len);
    let hasNull = false;
    const validity = new Uint8Array(len);
    for (let i = 0; i < len; i++) {
      const v = input[i];
      if (v === null || v === undefined) {
        hasNull = true;
        validity[i] = 0;
      } else {
        data[i] = BigInt(v as bigint);
        validity[i] = 1;
      }
    }
    const bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    const status = lib.symbols.bp_df_append_typed_col(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      DTYPE_I64,
      bufPtr(bytes),
      BigInt(bytes.byteLength),
      BigInt(len),
      hasNull ? bufPtr(validity) : null,
      hasNull ? BigInt(len) : 0n,
    );
    checkStatus(status, `fromColumns("${name}")`);
    return;
  }

  if (typeof firstNonNull === "boolean") {
    const data = new Uint8Array(len);
    let hasNull = false;
    const validity = new Uint8Array(len);
    for (let i = 0; i < len; i++) {
      const v = input[i];
      if (v === null || v === undefined) {
        hasNull = true;
        validity[i] = 0;
      } else {
        data[i] = v ? 1 : 0;
        validity[i] = 1;
      }
    }
    const status = lib.symbols.bp_df_append_typed_col(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      DTYPE_BOOL,
      bufPtr(data),
      BigInt(len),
      BigInt(len),
      hasNull ? bufPtr(validity) : null,
      hasNull ? BigInt(len) : 0n,
    );
    checkStatus(status, `fromColumns("${name}")`);
    return;
  }

  if (typeof firstNonNull === "string") {
    const offsets = new Uint32Array(len + 1);
    const validity = new Uint8Array(len);
    let hasNull = false;
    let totalBytes = 0;
    const encoder = new TextEncoder();
    let capacity = Math.max(64, len * 16);
    let packed = new Uint8Array(capacity);

    for (let i = 0; i < len; i++) {
      const v = input[i];
      if (v === null || v === undefined) {
        hasNull = true;
        validity[i] = 0;
      } else {
        validity[i] = 1;
        const s = v as string;
        const maxNeeded = s.length * 3;
        if (totalBytes + maxNeeded > capacity) {
          capacity = Math.max(capacity * 2, totalBytes + maxNeeded);
          const next = new Uint8Array(capacity);
          next.set(packed.subarray(0, totalBytes));
          packed = next;
        }
        const { written } = encoder.encodeInto(s, packed.subarray(totalBytes));
        totalBytes += written;
      }
      offsets[i + 1] = totalBytes;
    }

    const finalPacked = packed.subarray(0, totalBytes);
    const status = lib.symbols.bp_df_append_binary_col(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      1,
      bufPtr(offsets),
      BigInt(offsets.length),
      bufPtr(finalPacked),
      BigInt(finalPacked.byteLength),
      hasNull ? bufPtr(validity) : null,
      hasNull ? BigInt(len) : 0n,
    );
    checkStatus(status, `fromColumns("${name}")`);
    return;
  }

  if (firstNonNull instanceof Uint8Array) {
    const offsets = new Uint32Array(len + 1);
    const validity = new Uint8Array(len);
    let hasNull = false;
    let totalBytes = 0;

    for (let i = 0; i < len; i++) {
      const v = input[i];
      if (v === null || v === undefined) {
        hasNull = true;
        validity[i] = 0;
      } else {
        validity[i] = 1;
        totalBytes += (v as Uint8Array).byteLength;
      }
      offsets[i + 1] = totalBytes;
    }

    const packed = new Uint8Array(totalBytes);
    let cursor = 0;
    for (let i = 0; i < len; i++) {
      const v = input[i];
      if (v !== null && v !== undefined) {
        const chunk = v as Uint8Array;
        if (chunk.byteLength > 0) {
          packed.set(chunk, cursor);
          cursor += chunk.byteLength;
        }
      }
    }

    const status = lib.symbols.bp_df_append_binary_col(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      0,
      bufPtr(offsets),
      BigInt(offsets.length),
      bufPtr(packed),
      BigInt(packed.byteLength),
      hasNull ? bufPtr(validity) : null,
      hasNull ? BigInt(len) : 0n,
    );
    checkStatus(status, `fromColumns("${name}")`);
    return;
  }

  throw new Error(`Unsupported element type in column "${name}"`);
}

const triVertsPtr = new BigUint64Array(1);
const triVertsLen = new BigUint64Array(1);
const triIdxPtr = new BigUint64Array(1);
const triIdxLen = new BigUint64Array(1);
const triOffPtr = new BigUint64Array(1);
const triOffLen = new BigUint64Array(1);

export class DataFrame extends NativeHandle {
  #cachedHeight: number | null = null;
  #cachedSchemaFields: SchemaField[] | null = null;

  /** @internal */
  static fromHandle(handle: bigint): DataFrame {
    return new DataFrame(handle);
  }

  /** @internal */
  get rawHandle(): bigint {
    return this.handle;
  }

  static scanParquet(path: string | readonly string[]): LazyFrame {
    return LazyFrame.scanParquet(path);
  }

  static scanCsv(path: string, opts?: CsvOptions): LazyFrame {
    return LazyFrame.scanCsv(path, opts);
  }

  /**
   * Executes a standalone Polars SQL query (e.g. `SELECT * FROM read_parquet('...')`
   * or against named tables) and returns the materialized `DataFrame`.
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
  ): DataFrame {
    using lf = LazyFrame.sql(query, tables, opts);
    return lf.collect();
  }

  static readParquet(path: string, opts?: ReadParquetOptions): DataFrame {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const optsBytes = encodeJson(opts);
    const h = lib.symbols.bp_read_parquet(
      bufPtr(pathBytes),
      BigInt(pathBytes.byteLength),
      bufPtr(optsBytes),
      BigInt(optsBytes.byteLength),
    );
    return new DataFrame(checkHandle(h, `DataFrame.readParquet("${path}")`));
  }

  static readCsv(path: string, opts?: CsvOptions): DataFrame {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const normalizedOpts = opts?.allStrings
      ? { ...opts, inferSchemaLength: 0 }
      : opts;
    const optsBytes = encodeJson(normalizedOpts);
    const h = lib.symbols.bp_read_csv(
      bufPtr(pathBytes),
      BigInt(pathBytes.byteLength),
      bufPtr(optsBytes),
      BigInt(optsBytes.byteLength),
    );
    return new DataFrame(checkHandle(h, `DataFrame.readCsv("${path}")`));
  }

  static readNdjson(input: Uint8Array | string): DataFrame {
    const lib = getNativeLib();
    const bytes = typeof input === "string" ? encodeUtf8(input) : input;
    const h = lib.symbols.bp_read_ndjson(bufPtr(bytes), BigInt(bytes.byteLength));
    return new DataFrame(checkHandle(h, "DataFrame.readNdjson"));
  }

  static readIpc(bytes: Uint8Array): DataFrame {
    const lib = getNativeLib();
    const h = lib.symbols.bp_read_ipc(bufPtr(bytes), BigInt(bytes.byteLength));
    return new DataFrame(checkHandle(h, "DataFrame.readIpc"));
  }

  /**
   * Constructs a `DataFrame` from typed arrays, nullable typed array descriptors,
   * or JS arrays.
   *
   * Note: Plain JS `number[]` arrays are encoded as `Float64`. For integer ID columns
   * (especially when filtering with `IN` / `is_in` under Polars 2.0's strict numeric rules),
   * pass `Int32Array`, `Uint32Array`, `BigInt64Array`, or `bigint[]`.
   */
  static fromColumns(record: Record<string, ColumnInput>): DataFrame {
    const lib = getNativeLib();
    const h = checkHandle(lib.symbols.bp_df_empty(), "DataFrame.fromColumns");
    const df = new DataFrame(h);
    try {
      for (const [name, colInput] of Object.entries(record)) {
        appendColumnInput(df.handle, name, colInput);
      }
      return df;
    } catch (err) {
      df.dispose();
      throw err;
    }
  }

  static concat(dfs: readonly DataFrame[], opts?: ConcatOptions): DataFrame {
    if (dfs.length === 0) {
      throw new Error("DataFrame.concat requires at least one DataFrame");
    }
    const lib = getNativeLib();
    const handles = new BigUint64Array(dfs.length);
    for (let i = 0; i < dfs.length; i++) {
      handles[i] = dfs[i].rawHandle;
    }
    const howTag = opts?.how === "diagonal" ? 1 : 0;
    const h = lib.symbols.bp_df_concat(bufPtr(handles), BigInt(handles.length), howTag);
    return new DataFrame(checkHandle(h, "DataFrame.concat"));
  }

  get height(): number {
    const h = this.handle;
    if (this.#cachedHeight !== null) {
      return this.#cachedHeight;
    }
    const lib = getNativeLib();
    const status = lib.symbols.bp_df_height(h, ptr(scalarU64Scratch));
    checkStatus(status, "DataFrame.height");
    this.#cachedHeight = Number(scalarU64Scratch[0]);
    return this.#cachedHeight;
  }

  get schemaFields(): SchemaField[] {
    const h = this.handle;
    if (this.#cachedSchemaFields !== null) {
      return this.#cachedSchemaFields;
    }
    const lib = getNativeLib();
    const json = readOwnedString((outPtr, outLen) =>
      lib.symbols.bp_df_schema_json(h, outPtr, outLen),
    );
    this.#cachedSchemaFields = JSON.parse(json) as SchemaField[];
    return this.#cachedSchemaFields;
  }

  get columns(): string[] {
    return this.schemaFields.map((f) => f.name);
  }

  get schema(): Record<string, DType> {
    const out: Record<string, DType> = {};
    for (const field of this.schemaFields) {
      out[field.name] = field.dtype;
    }
    return out;
  }

  /** Converts this `DataFrame` into a `LazyFrame` without disposing the original. */
  lazy(): LazyFrame {
    const lib = getNativeLib();
    const h = lib.symbols.bp_df_lazy(this.handle);
    return LazyFrame.fromHandle(checkHandle(h, "DataFrame.lazy"));
  }

  /**
   * Executes a Polars SQL query against `self` (plus any named lookup/join frames)
   * and returns the materialized `DataFrame`.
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
  ): DataFrame {
    const lib = getNativeLib();
    const queryBytes = encodeUtf8(query);
    const tableRefs = tables
      ? Object.entries(tables).map(([name, frame]) => ({
          name,
          handle: frame.rawHandle.toString(),
        }))
      : undefined;
    const tablesBytes = encodeJson(tableRefs);

    const rawHandle = opts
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

    const lfHandle = checkHandle(rawHandle, "DataFrame.sql");
    using lf = LazyFrame.fromHandle(lfHandle);
    return lf.collect();
  }

  /**
   * Computes an FNV-1a 64-bit hash across one or more columns directly on Arrow
   * buffers in Rust, returning a new `DataFrame` with `target` (`UInt64`).
   */
  withHash64(sources: string[], target: string, opts?: Hash64Options): DataFrame {
    const lib = getNativeLib();
    const payload = encodeJson({
      sources,
      target,
      separator: opts?.separator,
      nullSentinel: opts?.nullSentinel,
    });
    const h = lib.symbols.bp_df_with_hash64(
      this.handle,
      bufPtr(payload),
      BigInt(payload.byteLength),
    );
    return new DataFrame(checkHandle(h, "DataFrame.withHash64"));
  }

  /**
   * Converts an epoch timestamp, `Date`, `Datetime`, or ISO-8601 string column into `UInt32`
   * `YYYYMMDD` or `(year << 4) | month` bit-packed values.
   */
  withUnixDate(
    source: string,
    target: string,
    format: UnixDateFormat,
    opts?: UnixDateOptions,
  ): DataFrame {
    const lib = getNativeLib();
    const payload = encodeJson({
      source,
      target,
      format,
      unit: opts?.unit,
      inputFormat: opts?.inputFormat,
    });
    const h = lib.symbols.bp_df_with_unix_date(
      this.handle,
      bufPtr(payload),
      BigInt(payload.byteLength),
    );
    return new DataFrame(checkHandle(h, "DataFrame.withUnixDate"));
  }

  /**
   * Computes parallel Haversine (`geographic`, EPSG:4326) or Euclidean (`projected`)
   * lengths over a WKB `LineString`/`MultiLineString` column.
   */
  geometryLength(
    geomCol: string,
    targetCol: string,
    opts?: GeometryLengthOptions,
  ): DataFrame {
    const lib = getNativeLib();
    const geomBytes = encodeUtf8(geomCol);
    const targetBytes = encodeUtf8(targetCol);
    const crsBytes = encodeUtf8(opts?.crsMode ?? "geographic");
    const h = lib.symbols.bp_df_geometry_length(
      this.handle,
      bufPtr(geomBytes),
      BigInt(geomBytes.byteLength),
      bufPtr(targetBytes),
      BigInt(targetBytes.byteLength),
      bufPtr(crsBytes),
      BigInt(crsBytes.byteLength),
    );
    return new DataFrame(checkHandle(h, "DataFrame.geometryLength"));
  }

  /**
   * Non-destructively apportions linear assets across intersecting polygons in `index`,
   * returning either a compact allocation table (`mode: "weights"`) or clipped WKB parts (`mode: "clipped"`).
   */
  allocateLineToPolygons(index: SpatialIndex, opts: AllocateLineOptions): DataFrame {
    const lib = getNativeLib();
    const payload = encodeJson(opts);
    const h = lib.symbols.bp_df_allocate_lines(
      this.handle,
      index.rawHandle,
      bufPtr(payload),
      BigInt(payload.byteLength),
    );
    return new DataFrame(checkHandle(h, "DataFrame.allocateLineToPolygons"));
  }

  /** Clips WKB geometries against `[minX, minY, maxX, maxY]`, writing results to `targetCol`. */
  clipToBounds(geomCol: string, bounds: Bounds, targetCol = geomCol): DataFrame {
    const lib = getNativeLib();
    const geomBytes = encodeUtf8(geomCol);
    const targetBytes = encodeUtf8(targetCol);
    const [minX, minY, maxX, maxY] = bounds;
    const h = lib.symbols.bp_df_clip_to_bounds(
      this.handle,
      bufPtr(geomBytes),
      BigInt(geomBytes.byteLength),
      bufPtr(targetBytes),
      BigInt(targetBytes.byteLength),
      minX,
      minY,
      maxX,
      maxY,
    );
    return new DataFrame(checkHandle(h, "DataFrame.clipToBounds"));
  }

  /**
   * Parallel WKB pass computing contiguous `(minX, minY, maxX, maxY)` bounding boxes.
   * Ideal for vector tile prep and generating GeoParquet / `hyparquet` bbox pruning columns.
   */
  geometryBounds(geomCol: string): GeometryBoundsBuffers {
    const lib = getNativeLib();
    const geomBytes = encodeUtf8(geomCol);
    const h = lib.symbols.bp_df_geometry_bounds(
      this.handle,
      bufPtr(geomBytes),
      BigInt(geomBytes.byteLength),
    );
    using boundsDf = new DataFrame(checkHandle(h, "DataFrame.geometryBounds"));
    const minX = boundsDf.getTypedArray("min_x");
    const minY = boundsDf.getTypedArray("min_y");
    const maxX = boundsDf.getTypedArray("max_x");
    const maxY = boundsDf.getTypedArray("max_y");
    return {
      minX: minX.data as Float64Array,
      minY: minY.data as Float64Array,
      maxX: maxX.data as Float64Array,
      maxY: maxY.data as Float64Array,
      ...(minX.validity ? { validity: minX.validity } : {}),
    };
  }

  /**
   * Simplifies WKB geometries in parallel (`"rdp"` or `"vw"`, with optional `preserveTopology`),
   * returning a new `DataFrame` with simplified WKB written to `opts.targetCol ?? geomCol`.
   *
   * Note: `tolerance` is in the geometry's native coordinate units (degrees for EPSG:4326,
   * meters for projected CRS).
   */
  simplify(geomCol: string, tolerance: number, opts?: SimplifyOptions): DataFrame {
    const lib = getNativeLib();
    const payload = encodeJson({
      geomCol,
      targetCol: opts?.targetCol,
      tolerance,
      algorithm: opts?.algorithm,
      preserveTopology: opts?.preserveTopology,
    });
    const h = lib.symbols.bp_df_simplify(
      this.handle,
      bufPtr(payload),
      BigInt(payload.byteLength),
    );
    return new DataFrame(checkHandle(h, "DataFrame.simplify"));
  }

  /**
   * Parallel WKB pass extracting polygon centroids (`mode: "centroid"`, area-weighted for
   * MultiPolygons) or guaranteed interior points (`mode: "interior_point"`), returning
   * contiguous `{ x: Float64Array, y: Float64Array, validity? }`.
   */
  polygonCentroids(geomCol: string, opts?: PolygonCentroidsOptions): CentroidsBuffers {
    const lib = getNativeLib();
    const geomBytes = encodeUtf8(geomCol);
    const modeBytes = encodeUtf8(opts?.mode ?? "centroid");
    const h = lib.symbols.bp_df_polygon_centroids(
      this.handle,
      bufPtr(geomBytes),
      BigInt(geomBytes.byteLength),
      bufPtr(modeBytes),
      BigInt(modeBytes.byteLength),
    );
    using ptsDf = new DataFrame(checkHandle(h, "DataFrame.polygonCentroids"));
    const x = ptsDf.getTypedArray("x");
    const y = ptsDf.getTypedArray("y");
    return {
      x: x.data as Float64Array,
      y: y.data as Float64Array,
      ...(x.validity ? { validity: x.validity } : {}),
    };
  }

  /**
   * Triangulates WKB polygons in parallel via `geo` (`earcut`) in Rust, returning flat
   * `{ vertices: Float64Array, indices: Uint32Array, featureOffsets: Uint32Array }` buffers.
   */
  triangulatePolygons(geomCol: string): TriangulationBuffers {
    const lib = getNativeLib();
    const geomBytes = encodeUtf8(geomCol);

    const status = lib.symbols.bp_df_triangulate_polygons(
      this.handle,
      bufPtr(geomBytes),
      geomBytes.byteLength,
      ptr(triVertsPtr),
      ptr(triVertsLen),
      ptr(triIdxPtr),
      ptr(triIdxLen),
      ptr(triOffPtr),
      ptr(triOffLen),
    );
    checkStatus(status, "DataFrame.triangulatePolygons");

    const vertsBytes = copyAndFreeBytes(triVertsPtr, triVertsLen);
    const idxBytes = copyAndFreeBytes(triIdxPtr, triIdxLen);
    const offBytes = copyAndFreeBytes(triOffPtr, triOffLen);

    return {
      vertices: new Float64Array(toOwnedArrayBuffer(vertsBytes)),
      indices: new Uint32Array(toOwnedArrayBuffer(idxBytes)),
      featureOffsets: new Uint32Array(toOwnedArrayBuffer(offBytes)),
    };
  }

  writeParquet(path: string, opts?: WriteParquetOptions): void {
    const lib = getNativeLib();
    const pathBytes = encodeUtf8(path);
    const optsBytes = encodeJson(opts);
    const status = lib.symbols.bp_write_parquet(
      this.handle,
      bufPtr(pathBytes),
      BigInt(pathBytes.byteLength),
      bufPtr(optsBytes),
      BigInt(optsBytes.byteLength),
    );
    checkStatus(status, `DataFrame.writeParquet("${path}")`);
  }

  writeIpc(): Uint8Array {
    const lib = getNativeLib();
    return readOwnedBytes((outPtr, outLen) =>
      lib.symbols.bp_write_ipc(this.handle, outPtr, outLen),
    );
  }

  slice(offset: number, len: number): DataFrame {
    const lib = getNativeLib();
    const h = lib.symbols.bp_df_slice(this.handle, BigInt(offset), BigInt(len));
    return new DataFrame(checkHandle(h, "DataFrame.slice"));
  }

  rows(offset = 0, len?: number): Record<string, unknown>[] {
    const lib = getNativeLib();
    const count = len ?? this.height;
    const json = readOwnedString((outPtr, outLen) =>
      lib.symbols.bp_df_rows_json(this.handle, BigInt(offset), BigInt(count), outPtr, outLen),
    );
    return JSON.parse(json) as Record<string, unknown>[];
  }

  row(idx: number): Record<string, unknown> {
    const rows = this.rows(idx, 1);
    if (rows.length === 0) {
      throw new RangeError(`Row index ${idx} out of bounds (height=${this.height})`);
    }
    return rows[0];
  }

  /**
   * Materializes a small or sliced `DataFrame` into JS row objects (`Record<string, unknown>[]`).
   * Slices `offset` and `limit` in Rust before extracting columns so large DataFrames are never
   * fully materialized.
   *
   * Defaults to `jsonSafe: true` (`Int64`/`UInt64` → decimal strings, `Date`/`Datetime` → ISO-8601,
   * non-finite floats → `null`, `Binary` → `<Binary N bytes>` preview) so `JSON.stringify()` never
   * throws or loses 64-bit precision. Pass `{ jsonSafe: false }` for native `bigint` / `Uint8Array`
   * values. For multi-million-row extraction, use `df.toColumnar()` instead.
   */
  toRows(opts?: ToRowsOptions): Record<string, unknown>[] {
    const height = this.height;
    const offset = opts?.offset ?? 0;
    const limit = opts?.limit;
    const jsonSafe = opts?.jsonSafe ?? true;

    if (!Number.isInteger(offset) || offset < 0) {
      throw new RangeError(`DataFrame.toRows(): offset must be a non-negative integer, got ${offset}`);
    }
    if (limit !== undefined && (!Number.isInteger(limit) || limit < 0)) {
      throw new RangeError(`DataFrame.toRows(): limit must be a non-negative integer, got ${limit}`);
    }

    const remaining = Math.max(0, height - offset);
    const count = limit === undefined ? remaining : Math.min(remaining, limit);
    if (count === 0) return [];

    const fields = this.schemaFields;
    const allColumnar = fields.every(
      (f) => f.dtype === "String" || f.dtype === "Binary" || isTypedArrayDType(f.dtype),
    );

    if (!allColumnar) {
      // Fallback for nested/complex dtypes (List, Struct, Decimal, etc.): Rust JSON slice
      return this.rows(offset, count);
    }

    const extractFrom = (target: DataFrame): Record<string, unknown>[] => {
      const cols = target.toColumnar();
      const out: Record<string, unknown>[] = new Array(count);
      for (let i = 0; i < count; i++) {
        const rec: Record<string, unknown> = {};
        for (const f of fields) {
          rec[f.name] = readRowCell(cols[f.name], f.dtype, i, jsonSafe);
        }
        out[i] = rec;
      }
      return out;
    };

    if (offset === 0 && count === height) {
      return extractFrom(this);
    }
    using sliced = this.slice(offset, count);
    return extractFrom(sliced);
  }

  /**
   * Returns a Polars-style aligned ASCII/Unicode table preview of this `DataFrame`
   * without materializing the full table. Pure (no side effects).
   */
  toString(opts?: FormatTableOptions): string {
    return formatDataFrameTable(this, opts);
  }

  /**
   * Prints a Polars-style aligned table preview to stdout and returns `this` for chaining.
   */
  show(limit = 10, opts?: Omit<FormatTableOptions, "maxRows">): this {
    console.log(this.toString({ ...opts, maxRows: limit }));
    return this;
  }

  /** Custom Bun/Node REPL (`Bun.inspect` / `console.log(df)`) inspector delegating to the shared table formatter. */
  [Symbol.for("nodejs.util.inspect.custom")](): string {
    return formatDataFrameTable(this);
  }

  /**
   * Computes a deterministic native profile of this `DataFrame`, separating measured
   * statistics (`stats`) from heuristic recommendations (`advisory`).
   * Skips `Binary` (WKB) value scans by default; pass `{ sampleRows }` for large tables.
   */
  profile(opts?: ProfileOptions): DataFrameProfile {
    const lib = getNativeLib();
    const optsBytes = encodeJson(opts);
    const json = readOwnedString((outPtr, outLen) =>
      lib.symbols.bp_df_profile_json(
        this.handle,
        bufPtr(optsBytes),
        optsBytes.byteLength,
        outPtr,
        outLen,
      ),
    );
    return JSON.parse(json) as DataFrameProfile;
  }

  /**
   * Returns a human-readable summary `DataFrame` (column, dtype, role, non_null, null_pct,
   * unique, min, max, mean) backed by `df.profile()`. Dispose the returned frame with `using`.
   */
  describe(opts?: ProfileOptions): DataFrame {
    const p = this.profile(opts);
    const fmtBound = (v: unknown): string | null =>
      v === undefined || v === null ? null : typeof v === "string" ? v : String(v);
    const meanVals = new Float64Array(p.columns.length);
    const meanValid = new Uint8Array(p.columns.length);
    const uniqueVals = new Float64Array(p.columns.length);
    const uniqueValid = new Uint8Array(p.columns.length);
    const nullPctVals = new Float64Array(p.columns.length);
    const nonNullVals = new Float64Array(p.columns.length);

    for (let i = 0; i < p.columns.length; i++) {
      const s = p.columns[i].stats;
      nonNullVals[i] = s.nonNullCount;
      nullPctVals[i] = Math.round(s.nullPct * 10000) / 100;
      if (s.uniqueCount !== undefined) {
        uniqueVals[i] = s.uniqueCount;
        uniqueValid[i] = 1;
      }
      if (s.mean !== undefined) {
        meanVals[i] = s.mean;
        meanValid[i] = 1;
      }
    }

    return DataFrame.fromColumns({
      column: p.columns.map((c) => c.name),
      dtype: p.columns.map((c) => c.dtype),
      role: p.columns.map((c) => c.advisory.suggestedRole),
      non_null: nonNullVals,
      null_pct: nullPctVals,
      unique: { data: uniqueVals, validity: uniqueValid },
      min: p.columns.map((c) => fmtBound(c.stats.min)),
      max: p.columns.map((c) => fmtBound(c.stats.max)),
      mean: { data: meanVals, validity: meanValid },
    });
  }

  /**
   * Validates this `DataFrame` against a JSON-serializable `DataContract` (structural
   * column rules, statistical bounds, and restricted-SQL row predicates), returning a
   * typed `ValidationReport` with per-check failure counts and optional sample rows.
   */
  validate(contract: DataContract): ValidationReport {
    return validateDataFrame(this, contract);
  }

  /**
   * Returns interactive API help for `DataFrame` (or a specific `DataFrame` method).
   * Pass `{ format: "json" }` for a structured `HelpResult`.
   */
  help(method?: string, opts?: { format?: "text" }): string;
  help(method: string | undefined, opts: { format: "json" }): HelpResult;
  help(method?: string, opts?: HelpOptions): string | HelpResult;
  help(method?: string, opts?: HelpOptions): string | HelpResult {
    return helpLookup(method ? `DataFrame.${method}` : "DataFrame", opts);
  }

  getColumn(name: string): Column {
    const field = this.schemaFields.find((f) => f.name === name);
    if (!field) {
      throw new Error(`Column "${name}" not found in DataFrame`);
    }
    return new Column(field.name, field.dtype, () => this.handle, (index: number): ColumnScalar => {
      const h = this.height;
      if (!Number.isInteger(index)) {
        throw new RangeError(`Column("${field.name}").get(): index must be an integer, got ${index}`);
      }
      const norm = index < 0 ? h + index : index;
      if (norm < 0 || norm >= h) {
        throw new RangeError(
          `Column("${field.name}").get(${index}) out of bounds (height=${h})`,
        );
      }
      if (field.dtype !== "String" && field.dtype !== "Binary" && !isTypedArrayDType(field.dtype)) {
        return this.row(norm)[field.name] as ColumnScalar;
      }
      using one = this.slice(norm, 1);
      const col = new Column(field.name, field.dtype, () => one.rawHandle);
      const extracted: ColumnarValue =
        field.dtype === "String"
          ? col.toStringView()
          : field.dtype === "Binary"
            ? col.toBinaryView()
            : col.toTypedArray();
      return readSingleNativeScalar(extracted, field.dtype);
    });
  }

  /**
   * Shortcut for extracting a `String` column directly as a `StringView`.
   * Throws `TypeError` if the column is not `String`.
   */
  getStringView(name: string): StringView {
    const col = this.getColumn(name);
    if (col.dtype !== "String") {
      throw new TypeError(
        `DataFrame.getStringView("${name}"): expected dtype "String", got "${col.dtype}"`,
      );
    }
    return col.toStringView();
  }

  /**
   * Shortcut for extracting a `Binary` column directly as a `BinaryView`.
   * Throws `TypeError` if the column is not `Binary`.
   */
  getBinaryView(name: string): BinaryView {
    const col = this.getColumn(name);
    if (col.dtype !== "Binary") {
      throw new TypeError(
        `DataFrame.getBinaryView("${name}"): expected dtype "Binary", got "${col.dtype}"`,
      );
    }
    return col.toBinaryView();
  }

  /**
   * Shortcut for extracting a numeric, boolean, `Date`, or `Datetime` column directly as a `TypedArrayResult`.
   * Throws `TypeError` if the column dtype cannot be extracted as a flat typed array.
   */
  getTypedArray(name: string, opts?: ToTypedArrayOptions): TypedArrayResult {
    const col = this.getColumn(name);
    if (!isTypedArrayDType(col.dtype)) {
      throw new TypeError(
        `DataFrame.getTypedArray("${name}"): dtype "${col.dtype}" cannot be extracted as a TypedArray`,
      );
    }
    return col.toTypedArray(opts);
  }

  /**
   * Bulk-extracts all (or selected) columns into a plain JS record of `TypedArrayResult`
   * (numeric/boolean), `StringView` (`String`), or `BinaryView` (`Binary`) values so the
   * native `DataFrame` handle can be disposed immediately afterward.
   */
  toColumnar(columns?: readonly string[]): Record<string, ColumnarValue> {
    const fields = this.schemaFields;
    const targets = columns
      ? columns.map((name) => {
          const found = fields.find((f) => f.name === name);
          if (!found) {
            throw new Error(`Column "${name}" not found in DataFrame`);
          }
          return found;
        })
      : fields;

    const out: Record<string, ColumnarValue> = {};
    for (const f of targets) {
      const col = new Column(f.name, f.dtype, () => this.handle);
      if (f.dtype === "String") {
        out[f.name] = col.toStringView();
      } else if (f.dtype === "Binary") {
        out[f.name] = col.toBinaryView();
      } else if (isTypedArrayDType(f.dtype)) {
        out[f.name] = col.toTypedArray();
      } else {
        throw new Error(
          `DataFrame.toColumnar(): column "${f.name}" has dtype "${f.dtype}" which cannot be extracted as a flat columnar buffer; pass an explicit column subset to df.toColumnar([...])`,
        );
      }
    }
    return out;
  }

  /**
   * Yields sliced `DataFrame` batches of up to `batchSize` rows so binary packers
   * can stream large tables with bounded memory. Each yielded batch is automatically
   * disposed on the next iteration if not already disposed by the caller.
   */
  *iterBatches(batchSize: number): Generator<DataFrame, void, void> {
    if (!Number.isInteger(batchSize) || batchSize <= 0) {
      throw new RangeError(`batchSize must be a positive integer, got ${batchSize}`);
    }
    const total = this.height;
    for (let offset = 0; offset < total; offset += batchSize) {
      const len = Math.min(batchSize, total - offset);
      const batch = this.slice(offset, len);
      try {
        yield batch;
      } finally {
        batch.dispose();
      }
    }
  }
}

registerDataFrameFactory((handle) => DataFrame.fromHandle(handle));
