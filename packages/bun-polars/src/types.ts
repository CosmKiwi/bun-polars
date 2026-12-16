export type DType =
  | "Boolean"
  | "UInt8"
  | "UInt16"
  | "UInt32"
  | "UInt64"
  | "Int8"
  | "Int16"
  | "Int32"
  | "Int64"
  | "Float32"
  | "Float64"
  | "String"
  | "Binary"
  | "Date"
  | "Null"
  | (string & {});

export interface SchemaField {
  name: string;
  dtype: DType;
}

export interface ReadParquetOptions {
  nRows?: number;
  columns?: string[];
}

export interface CsvOptions {
  separator?: string;
  hasHeader?: boolean;
  /** Convenience alias for `inferSchemaLength: 0` — reads every CSV column as UTF-8 `String`. */
  allStrings?: boolean;
  inferSchemaLength?: number;
  ignoreErrors?: boolean;
  nRows?: number;
}

export interface WriteParquetOptions {
  compression?: "zstd" | "snappy" | "gzip" | "uncompressed" | "lz4";
  compressionLevel?: number;
  /** Target rows per Parquet row group (e.g., `50_000`–`100_000` for edge HTTP 206 Range / `hyparquet` pruning). */
  rowGroupSize?: number;
  /** Target uncompressed data page size in bytes (Polars default: `1_048_576` = 1 MB). */
  dataPageSize?: number;
}

export type CollectEngine = "auto" | "streaming" | "in-memory";

export interface CollectOptions {
  /** Execution engine (`"auto"` defaults to streaming in Polars 2.0; use `"in-memory"` to opt out). */
  engine?: CollectEngine;
  /** Shorthand for `engine: "streaming"`. */
  streaming?: boolean;
}

export interface ConcatOptions {
  how?: "vertical" | "diagonal";
}

export type SqlPolicy = "trusted" | "restricted";

export type SqlParamValue = string | number | boolean | null;

export interface SqlOptions {
  /**
   * Execution policy (`"trusted"` by default).
   *
   * `"restricted"` enforces a fail-closed `sqlparser` AST policy that allows read-only
   * `SELECT` / CTEs / `JOIN`s / `PIVOT` / `UNPIVOT` over registered tables while blocking
   * file-reading table functions (`read_parquet`, `read_csv`, etc.), `COPY`, DDL/DML,
   * stacked queries, and unrecognized constructs. Note: AST restrictions complement, and
   * do not replace, OS/container isolation for untrusted workloads.
   */
  policy?: SqlPolicy;
  /**
   * Positional (`$1`, `$2`, ...) or named (`$name`, `:name`) bind parameters
   * substituted safely at the AST literal level.
   */
  params?: readonly SqlParamValue[] | Record<string, SqlParamValue>;
}

export interface Hash64Options {
  separator?: string;
  nullSentinel?: string;
}

export type UnixDateFormat = "yyyymmdd" | "year_month";

export type UnixDateUnit = "auto" | "s" | "ms";

export interface UnixDateOptions {
  /** Epoch unit override: `"auto"` (default), `"s"`, or `"ms"` (use `"ms"` for 1970–1973 ms timestamps). */
  unit?: UnixDateUnit;
}

export interface ToTypedArrayOptions {
  fillNull?: number;
}

export type NumericTypedArray =
  | Uint8Array
  | Uint16Array
  | Uint32Array
  | BigUint64Array
  | Int8Array
  | Int16Array
  | Int32Array
  | BigInt64Array
  | Float32Array
  | Float64Array;

export interface TypedArrayResult {
  dtype: string;
  data: NumericTypedArray;
  /** Dense validity mask (`1` = valid, `0` = null), omitted when no nulls or `fillNull` is set. */
  validity?: Uint8Array;
}

export interface BinaryBuffersResult {
  offsets: Uint32Array | BigUint64Array;
  data: Uint8Array;
  /** Dense validity mask (`1` = valid, `0` = null), omitted when no nulls. */
  validity?: Uint8Array;
  isUtf8: boolean;
}

export interface NullableTypedArrayInput {
  data: NumericTypedArray;
  validity?: Uint8Array;
}

export type ColumnInput =
  | NumericTypedArray
  | NullableTypedArrayInput
  | readonly (number | null | undefined)[]
  | readonly (bigint | null | undefined)[]
  | readonly (boolean | null | undefined)[]
  | readonly (string | null | undefined)[]
  | readonly (Uint8Array | null | undefined)[];

// ---------------------------------------------------------------------------
// Spatial & Network Types (Phase 2)
// ---------------------------------------------------------------------------

export type CrsMode = "geographic" | "projected";

export type MatchStrategy = "point" | "centroid" | "midpoint";

export interface SpatialIndexOptions {
  idCol: string;
  geomCol: string;
}

export interface GeometryLengthOptions {
  crsMode?: CrsMode;
}

export interface AllocateLineOptions {
  geomCol: string;
  mode?: "weights" | "clipped";
  boundaryMode?: "split" | "first" | "allow_overlap";
  includeUnallocated?: boolean;
  /** Preserve parent DataFrame columns on output rows (defaults to `true` for `"clipped"`, `false` for `"weights"`). */
  preserveParentColumns?: boolean;
  crsMode?: CrsMode;
}

export type Bounds = readonly [minX: number, minY: number, maxX: number, maxY: number];

export interface TriangulationBuffers {
  vertices: Float64Array;
  indices: Uint32Array;
  featureOffsets: Uint32Array;
}

export interface NetworkFromEdgesOptions {
  fromCol: string;
  toCol: string;
  lengthCol: string;
  openCol?: string;
  directed?: boolean;
}

export interface NetworkFromWkbOptions {
  geomCol: string;
  snapToleranceMeters: number;
  crsMode?: CrsMode;
  openCol?: string;
  directed?: boolean;
}

export interface NetworkTraceOptions {
  seeds: number[];
  direction?: "downstream" | "upstream" | "both";
  maxDistanceMeters?: number;
  maxHops?: number;
}

export interface AccumulateFlowOptions {
  demandCol: string;
  cycleHandling?: "break" | "error";
}

export interface ShortestPathResult {
  nodeIds: number[];
  edgeIndices: number[];
  totalCost: number;
}
