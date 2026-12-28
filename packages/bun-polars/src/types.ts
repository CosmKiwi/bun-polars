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

/** Opt-in GeoParquet 1.1.0 `geo` file-level metadata options for `writeParquet()` and `sinkParquet()`. */
export interface GeoParquetWriteOptions {
  /** Primary Binary WKB geometry column name (e.g. `"geom"` or `"geom_wkb"`). */
  column: string;
  /**
   * Optional PROJJSON CRS object, or `null` for an unknown/local CRS.
   * When omitted, `crs` is omitted from the GeoParquet 1.1.0 metadata (defaulting to OGC:CRS84).
   */
  crs?: Record<string, unknown> | null;
  /**
   * Optional explicit GeoParquet 1.1.0 `geometry_types` (e.g. `["Polygon", "MultiPolygon"]`).
   * On `df.writeParquet()`, automatically computed in parallel from the WKB column when omitted.
   * On streaming `lf.sinkParquet()`, defaults to `[]` (any geometry type per GeoParquet 1.1.0) when omitted.
   */
  geometryTypes?: string[];
  /**
   * Optional explicit `[minX, minY, maxX, maxY]` bounding box.
   * On `df.writeParquet()`, automatically computed in parallel from the WKB column when omitted.
   */
  bbox?: readonly [number, number, number, number];
  /** Optional edge interpretation (`"planar"` or `"spherical"`). */
  edges?: "planar" | "spherical";
}

/** Per-column metadata inside a GeoParquet 1.1.0 `geo` footer object. */
export interface GeoParquetColumnMeta {
  encoding: string;
  geometry_types: string[];
  bbox?: number[];
  crs?: Record<string, unknown> | null;
  edges?: "planar" | "spherical" | string;
  [key: string]: unknown;
}

/** Parsed GeoParquet 1.1.0 file-level `"geo"` metadata returned by `readGeoParquetMeta()`. */
export interface GeoParquetMetadata {
  version: string;
  primary_column: string;
  columns: Record<string, GeoParquetColumnMeta>;
  [key: string]: unknown;
}

export interface WriteParquetOptions {
  compression?: "zstd" | "snappy" | "gzip" | "uncompressed" | "lz4";
  compressionLevel?: number;
  /** Target rows per Parquet row group (e.g., `50_000`–`100_000` for edge HTTP 206 Range / `hyparquet` pruning). */
  rowGroupSize?: number;
  /** Target uncompressed data page size in bytes (Polars default: `1_048_576` = 1 MB). */
  dataPageSize?: number;
  /** Opt-in GeoParquet 1.1.0 `geo` file-level metadata (plain Parquet stays untouched when omitted). */
  geo?: GeoParquetWriteOptions;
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
  params?: SqlParams;
}

export type SqlParams = readonly SqlParamValue[] | Record<string, SqlParamValue>;

export interface Hash64Options {
  separator?: string;
  nullSentinel?: string;
}

export type UnixDateFormat =
  | "yyyymmdd"
  | "yyyymmdd_str"
  | "year_month"
  | "year_month_u16"
  | "year";

export type UnixDateUnit = "auto" | "s" | "ms";

export type UnixDateInputFormat = "auto" | "epoch" | "iso" | "yyyymmdd";

export interface UnixDateOptions {
  /** Epoch unit override: `"auto"` (default), `"s"`, or `"ms"` (use `"ms"` for 1970–1973 ms timestamps). */
  unit?: UnixDateUnit;
  /**
   * Explicit string input parsing policy:
   * - `"auto"` (default): blank → null, ISO `YYYY-MM-DD...` → calendar date, 8-digit `YYYYMMDD`
   *   (when `unit === "auto"`) → calendar date, otherwise numeric epoch string.
   * - `"epoch"`: always parse numeric strings as Unix epoch (`unit`).
   * - `"iso"`: only parse ISO-8601 `YYYY-MM-DD...` prefixes.
   * - `"yyyymmdd"`: only parse 8-digit `YYYYMMDD` calendar strings.
   */
  inputFormat?: UnixDateInputFormat;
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

export interface PackedBinaryColumnInput {
  /** Monotonic `u32` byte offsets of length `rowCount + 1`, starting at `0` (4 GB payload limit). */
  offsets: Uint32Array;
  /** Contiguous raw byte payload (`<= 4,294,967,295` bytes). */
  data: Uint8Array;
  /** Optional dense validity mask (`1` = valid, `0` = null) of length `rowCount`. */
  validity?: Uint8Array;
  /** When `true`, validates UTF-8 and ingests as `String`; otherwise ingests as `Binary` (default `false`). */
  isUtf8?: boolean;
}

export type ColumnInput =
  | NumericTypedArray
  | NullableTypedArrayInput
  | PackedBinaryColumnInput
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
  /**
   * - `"weights"` (default): 1:N allocation rows conserving total length.
   * - `"clipped"`: 1:N rows including clipped WKB geometry parts.
   * - `"dominant"`: 1:1 winning `poly_id` per input row (highest share, ties broken lexicographically).
   */
  mode?: "weights" | "clipped" | "dominant";
  boundaryMode?: "split" | "first" | "allow_overlap";
  includeUnallocated?: boolean;
  /** Preserve parent DataFrame columns on output rows (defaults to `true` for `"clipped"`, `false` for `"weights"` / `"dominant"`). */
  preserveParentColumns?: boolean;
  crsMode?: CrsMode;
}

export interface GeometryBoundsBuffers {
  minX: Float64Array;
  minY: Float64Array;
  maxX: Float64Array;
  maxY: Float64Array;
  /** Dense validity mask (`1` = valid finite bbox, `0` = null/empty geometry), omitted if all valid. */
  validity?: Uint8Array;
}

export interface SimplifyOptions {
  /** Target column name (defaults to overwriting `geomCol`). */
  targetCol?: string;
  /** Simplification algorithm: `"rdp"` (Ramer–Douglas–Peucker, default) or `"vw"` (Visvalingam–Whyatt). */
  algorithm?: "rdp" | "vw";
  /** When `true`, uses topology-preserving Visvalingam–Whyatt simplification (preserves polygon validity & holes). */
  preserveTopology?: boolean;
}

export interface PolygonCentroidsOptions {
  /** `"centroid"` (default, area-weighted for MultiPolygon) or `"interior_point"` (guaranteed inside polygon). */
  mode?: "centroid" | "interior_point";
}

export interface CentroidsBuffers {
  x: Float64Array;
  y: Float64Array;
  /** Dense validity mask (`1` = valid finite point, `0` = null/empty geometry), omitted if all valid. */
  validity?: Uint8Array;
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
  /** Optional physical edge length column (meters for GIS networks). Defaults to unit weight `1.0` if omitted alongside `weightCol`. */
  lengthCol?: string;
  /** Optional abstract edge cost/weight column (preferred over `lengthCol` for non-GIS/entity graphs). */
  weightCol?: string;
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

export interface PointIndexCoordsOptions {
  /** Column containing point identifiers (cast to `String`). */
  idCol: string;
  /** Column containing X / longitude coordinates (`Float64`). */
  xCol: string;
  /** Column containing Y / latitude coordinates (`Float64`). */
  yCol: string;
}

export interface PointIndexWkbOptions {
  /** Column containing point identifiers (cast to `String`). */
  idCol: string;
  /** Binary WKB column containing `Point` or `MultiPoint` geometries. */
  geomCol: string;
}

export type PointIndexParquetOptions = PointIndexCoordsOptions | PointIndexWkbOptions;

export interface PointNearestOptions {
  /** Optional maximum search distance in meters (or projected units). */
  maxDistanceMeters?: number;
  /** Distance metric: `"geographic"` (Haversine meters, default) or `"projected"` (Euclidean). */
  crsMode?: CrsMode;
}

export interface PointMatchNearestOptions extends PointNearestOptions {
  /** Output column name for the matched target point ID (default `"nearest_id"`). */
  targetCol?: string;
  /** Output column name for the exact distance (default `"distance_m"`). */
  distanceCol?: string;
}

export interface PointWithinToleranceOptions {
  /** Distance metric: `"geographic"` (Haversine meters, default) or `"projected"` (Euclidean). */
  crsMode?: CrsMode;
}

/** Batch nearest-neighbor result over `N` query points. */
export interface PointNearestResult {
  /** Matched target point ID per query (`null` when no match within `maxDistanceMeters` or invalid query). */
  ids: (string | null)[];
  /** Exact distance in meters (or projected units) per query (`NaN` sentinel on no-match). */
  distances: Float64Array;
}

/** Many-to-many radius lookup result (sorted deterministically by `(queryIdx, distance, targetId)`). */
export interface PointWithinToleranceResult {
  /** 0-based query row index for each matched pair. */
  queryIndices: Uint32Array;
  /** Matched target point ID for each pair. */
  targetIds: string[];
  /** Exact distance in meters (or projected units) for each pair. */
  distances: Float64Array;
}

export interface LineIndexOptions {
  /** Column containing line identifiers (cast to `String`). */
  idCol: string;
  /** Binary WKB column containing `LineString` / `MultiLineString` geometries. */
  geomCol: string;
}

/** Batch nearest-line snapping result over `N` query points (`0xFFFF_FFFF` / `NaN` / `null` on no-match). */
export interface LineNearestResult {
  /** Matched line ID per query (`null` on no-match). */
  lineIds: (string | null)[];
  /** Original 0-based source row index (`edge_idx`) of the matched line (`0xFFFFFFFF` on no-match). */
  edgeIndices: Uint32Array;
  /** Exact snap distance in meters (or projected units; `NaN` on no-match). */
  distances: Float64Array;
  /** X / longitude coordinate of the snapped point on the line (`NaN` on no-match). */
  snapXs: Float64Array;
  /** Y / latitude coordinate of the snapped point on the line (`NaN` on no-match). */
  snapYs: Float64Array;
  /** Normalized linear-referencing fraction (`0.0..=1.0`) along the total (multipart) line length (`NaN` on no-match). */
  fractions: Float64Array;
}

/** Many-to-many radius line snapping result (deduplicated to the closest segment per `(queryIdx, line)`). */
export interface LineWithinToleranceResult {
  /** 0-based query row index for each matched pair. */
  queryIndices: Uint32Array;
  /** Matched line ID. */
  lineIds: string[];
  /** Original 0-based source row index (`edge_idx`) of the matched line. */
  edgeIndices: Uint32Array;
  /** Exact snap distance in meters (or projected units). */
  distances: Float64Array;
  /** X / longitude coordinate of the snapped point on the line. */
  snapXs: Float64Array;
  /** Y / latitude coordinate of the snapped point on the line. */
  snapYs: Float64Array;
  /** Normalized linear-referencing fraction (`0.0..=1.0`) along the total (multipart) line length. */
  fractions: Float64Array;
}

/** Regular 2D grid specification (`grid[row * width + col]` at `(lonMin + col * dx, latMin + row * dy)`). */
export interface GridSpec {
  /** Number of grid columns (`>= 2`). */
  width: number;
  /** Number of grid rows (`>= 2`). */
  height: number;
  /** X / longitude coordinate of column `0`. */
  lonMin: number;
  /** Y / latitude coordinate of row `0`. */
  latMin: number;
  /** Column step size (non-zero). */
  dx: number;
  /** Row step size (non-zero; positive = south-to-north, negative = north-to-south). */
  dy: number;
}

/** Uniform scalar value returned by `Column.get(index)`. */
export type ColumnScalar =
  | number
  | bigint
  | boolean
  | string
  | Uint8Array
  | null;

export interface ToRowsOptions {
  /** Starting row index (default `0`). */
  offset?: number;
  /** Maximum number of rows to materialize (default: all remaining rows). */
  limit?: number;
  /**
   * When `true` (default), normalizes `Int64`/`UInt64` to decimal strings, `Date`/`Datetime`
   * to ISO-8601 strings, non-finite floats (`NaN`, `±Infinity`) to `null`, and `Binary` to
   * bounded previews so `JSON.stringify()` never throws or loses 64-bit precision.
   * Set to `false` to preserve native `bigint` / `Uint8Array` / raw float values.
   */
  jsonSafe?: boolean;
}

export interface FormatTableOptions {
  /** Maximum data rows to display before inserting a `…` ellipsis row (default `10`). */
  maxRows?: number;
  /** Maximum columns to display before inserting a `…` ellipsis column (default `12`). */
  maxCols?: number;
  /** Maximum character width per cell before UTF-8 truncation (default `32`). */
  maxColWidth?: number;
}

export interface HelpOptions {
  /** Output format: `"text"` (default, human-readable) or `"json"` (versioned `HelpResult` object). */
  format?: "text" | "json";
}

export interface HelpParameter {
  name: string;
  type?: string;
  optional?: boolean;
  description?: string;
}

export interface HelpItem {
  name: string;
  owner?: string;
  kind: "class" | "method" | "property" | "function";
  description: string;
  signature?: string;
  parameters?: HelpParameter[];
  returns?: string;
  examples?: string[];
  since?: string;
}

export interface HelpResult {
  version: string;
  topic?: string;
  items: HelpItem[];
}

export interface ProfileOptions {
  /** Optional subset of columns to profile (default: all columns). */
  columns?: readonly string[];
  /** Number of top frequent non-null values to return per column (default `5`, max `50`). */
  topK?: number;
  /**
   * Optional deterministic sample size. When `sampleRows < df.height`, profiles an
   * evenly-strided deterministic sample and sets `metadata.sampled = true`.
   */
  sampleRows?: number;
  /** When `true`, profiles `Binary` columns instead of skipping their values (default `false`). */
  includeBinary?: boolean;
  /**
   * Optional subset of columns for which to compute cardinality/entropy/topK.
   * Passing `[]` skips `value_counts()` / `n_unique()` hash tables completely.
   */
  cardinalityColumns?: readonly string[];
}

export interface ProfileMetadata {
  totalRows: number;
  profiledRows: number;
  columnCount: number;
  sampled: boolean;
  sampleRows?: number;
  method: "exact" | "sampled";
}

export interface TopKEntry {
  value: unknown;
  count: number;
  pct: number;
}

/** Deterministic measured column statistics returned by `df.profile()`. */
export interface ColumnStats {
  nullCount: number;
  nullPct: number;
  nonNullCount: number;
  skipped: boolean;
  uniqueCount?: number;
  uniquenessRatio?: number;
  min?: unknown;
  max?: unknown;
  mean?: number;
  std?: number;
  nanCount?: number;
  infCount?: number;
  emptyStringCount?: number;
  entropyBits?: number;
  entropyNorm?: number;
  topK?: TopKEntry[];
}

export type SuggestedColumnRole =
  | "identifier"
  | "category"
  | "measure"
  | "date"
  | "geometry"
  | "boolean"
  | "text"
  | "nested"
  | "empty"
  | "unknown";

/** Heuristic, explicitly non-authoritative recommendations derived from `stats`. */
export interface ColumnAdvisory {
  suggestedRole: SuggestedColumnRole;
  reasons: string[];
  edgeHints: string[];
}

export interface ColumnProfile {
  name: string;
  dtype: string;
  stats: ColumnStats;
  advisory: ColumnAdvisory;
}

export interface DataFrameProfile {
  schemaVersion: string;
  metadata: ProfileMetadata;
  columns: ColumnProfile[];
}

export interface CollectPreviewOptions {
  /** Maximum rows to collect (default `10`). */
  limit?: number;
  /** Execution engine for the bounded preview (default `"in-memory"`). */
  engine?: "auto" | "streaming" | "in-memory";
}

export interface SinkCsvOptions {
  /** Single-byte ASCII field delimiter (default `","`). */
  separator?: string;
  /** Whether to emit the CSV header row (default `true`). */
  includeHeader?: boolean;
}

export interface IterBatchesOptions {
  /** Target number of rows per yielded batch (optional; defaults to Polars streaming chunk size). */
  batchSize?: number;
  /** Preserve input batch order (default `true`). */
  maintainOrder?: boolean;
  /** Execution engine (default `"streaming"`). */
  engine?: "auto" | "streaming" | "in-memory";
}

export interface ColumnContractRule {
  /** Column name to validate. */
  column: string;
  /** Whether the column must exist in the `DataFrame` (default `true`). */
  required?: boolean;
  /** Expected Polars dtype (exact match or case-insensitive prefix, e.g. `"Int32"`, `"datetime"`). */
  dtype?: string | readonly string[];
  /** When `false`, fails if `nullCount > 0`. */
  nullable?: boolean;
  /** Maximum allowed null fraction (`0..1`). */
  maxNullPct?: number;
  /** When `true`, fails if non-null values contain duplicates (`uniqueCount < nonNullCount`). */
  unique?: boolean;
  /** Minimum allowed measured numeric value (`stats.min >= min`). */
  min?: number;
  /** Maximum allowed measured numeric value (`stats.max <= max`). */
  max?: number;
  /** Exact set of allowed non-null scalar values (validated via restricted SQL). */
  allowedValues?: readonly (string | number | boolean)[];
  /** When `true`, fails if `stats.nanCount > 0`. */
  noNaN?: boolean;
  /** When `true`, fails if `stats.infCount > 0`. */
  noInf?: boolean;
  /** When `true`, fails if `stats.emptyStringCount > 0`. */
  noEmptyStrings?: boolean;
}

export interface RowPredicateRule {
  /** Human-readable check name reported in `ValidationReport.checks`. */
  name: string;
  /**
   * Restricted boolean SQL expression evaluated per row (e.g. `"valid_to >= valid_from"`
   * or `"amount >= $min_amount"`). Rows where the expression evaluates to `FALSE` or `NULL`
   * are counted as failures.
   */
  expr: string;
  /** Optional AST bind parameters (`$1` or `$name`) for this predicate. */
  params?: SqlParams;
  /** Maximum offending sample rows to return when failures occur (default `5`, `0` to disable). */
  sampleLimit?: number;
}

export interface DataContract {
  /** Optional contract identifier echoed in `ValidationReport.contractName`. */
  name?: string;
  /** Minimum required row count. */
  minRows?: number;
  /** Maximum allowed row count. */
  maxRows?: number;
  /** Structural and statistical column rules. */
  columns?: readonly ColumnContractRule[];
  /** Row-level restricted SQL boolean predicates. */
  rowChecks?: readonly RowPredicateRule[];
  /** Optional options forwarded to `df.profile()`. */
  profileOpts?: ProfileOptions;
}

export type ValidationCheckKind = "structural" | "statistical" | "row";

export interface ValidationCheckResult {
  name: string;
  kind: ValidationCheckKind;
  column?: string;
  passed: boolean;
  failureCount: number;
  message?: string;
  sampleRows?: Record<string, unknown>[];
}

export interface ValidationReport {
  valid: boolean;
  contractName?: string;
  rowCount: number;
  checks: ValidationCheckResult[];
  profile: DataFrameProfile;
}

export interface ProfileDriftTolerances {
  /** Max allowed relative row-count change vs. baseline (e.g. `0.25` for ±25%). */
  maxRowCountDeltaPct?: number;
  /** Max allowed increase in `nullPct` vs. baseline (e.g. `0.05` for +5pp). */
  maxNullPctDelta?: number;
  /** Max allowed absolute change in `uniquenessRatio` vs. baseline (e.g. `0.15`). */
  maxUniquenessDelta?: number;
  /**
   * Configurable sentinel values to monitor for sentinel flooding (e.g. `["", "UNKNOWN", "N/A", -1]`).
   */
  sentinels?: readonly (string | number | boolean)[];
  /** Max allowed increase in a configured sentinel's frequency share (`0..1`, default `0.05`). */
  maxSentinelPctDelta?: number;
  /** Default severity for emitted drift findings (default `"warn"`). */
  severity?: "warn" | "error";
}

export type ProfileDriftKind =
  | "schema_missing_column"
  | "schema_added_column"
  | "dtype_changed"
  | "row_count_drift"
  | "null_rate_drift"
  | "uniqueness_drift"
  | "sentinel_flooding";

export interface ProfileDriftFinding {
  severity: "warn" | "error";
  kind: ProfileDriftKind;
  column?: string;
  message: string;
  baseline?: unknown;
  current?: unknown;
}

export interface ProfileDiffReport {
  drifted: boolean;
  severity: "warn" | "error";
  findings: ProfileDriftFinding[];
}
