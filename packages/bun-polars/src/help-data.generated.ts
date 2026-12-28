// GENERATED FILE — do not edit manually. Run `bun run docs:llms` to regenerate.
import type { HelpItem } from "./types.js";

export const HELP_SCHEMA_VERSION = "1.0";

export const HELP_ITEMS: readonly HelpItem[] = [
  {
    "name": "nativeVersion",
    "kind": "function",
    "description": "Returns the native `bun-polars-ffi` crate version.",
    "signature": "nativeVersion(): string",
    "returns": "string"
  },
  {
    "name": "polarsVersion",
    "kind": "function",
    "description": "Returns the resolved Rust `polars` version compiled into the native library.",
    "signature": "polarsVersion(): string",
    "returns": "string"
  },
  {
    "name": "liveHandleCount",
    "kind": "function",
    "description": "Returns the number of currently live native handles in the Rust registry.",
    "signature": "liveHandleCount(): number",
    "returns": "number"
  },
  {
    "name": "smokeTest",
    "kind": "function",
    "description": "Runs the native FFI smoke check verifying Polars + spatial-core linkage.",
    "signature": "smokeTest(): void",
    "returns": "void"
  },
  {
    "name": "readGeoParquetMeta",
    "kind": "function",
    "description": "Reads only the Parquet file footer and returns parsed GeoParquet 1.1.0 `\"geo\"` metadata (or `null` if the file is a plain Parquet without `\"geo\"` key-value metadata). Performs zero row-group reads.",
    "signature": "readGeoParquetMeta(path: string): GeoParquetMetadata | null",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      }
    ],
    "returns": "GeoParquetMetadata | null"
  },
  {
    "name": "LazyFrame",
    "kind": "class",
    "description": "Class LazyFrame.",
    "examples": [
      "using lf = LazyFrame.scanParquet(\"data.parquet\"); using df = lf.collect();"
    ]
  },
  {
    "name": "scanParquet",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Lazily scans a Parquet file, glob pattern, URL, or explicit list of Parquet paths.",
    "signature": "static scanParquet(path: string | readonly string[]): LazyFrame",
    "parameters": [
      {
        "name": "path",
        "type": "string | readonly string[]"
      }
    ],
    "returns": "LazyFrame"
  },
  {
    "name": "scanNdjson",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Lazily scans an NDJSON (newline-delimited JSON) file from disk.",
    "signature": "static scanNdjson(path: string): LazyFrame",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      }
    ],
    "returns": "LazyFrame"
  },
  {
    "name": "scanCsv",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "LazyFrame.scanCsv()",
    "signature": "static scanCsv(path: string, opts?: CsvOptions): LazyFrame",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "CsvOptions",
        "optional": true
      }
    ],
    "returns": "LazyFrame"
  },
  {
    "name": "concat",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "LazyFrame.concat()",
    "signature": "static concat(frames: readonly (LazyFrame | DataFrame)[], opts?: ConcatOptions): LazyFrame",
    "parameters": [
      {
        "name": "frames",
        "type": "readonly (LazyFrame | DataFrame)[]"
      },
      {
        "name": "opts",
        "type": "ConcatOptions",
        "optional": true
      }
    ],
    "returns": "LazyFrame"
  },
  {
    "name": "sql",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Executes a standalone Polars SQL query (e.g. `SELECT * FROM read_parquet('...')` or against named tables passed in `tables`) without requiring a `self` frame. Security: By default (`policy: \"trusted\"`), Polars `SQLContext` resolves file-reading table functions (`read_parquet`, `read_csv`, `read_ndjson`, `read_ipc`) against local paths and URLs. For user- or LLM-generated SQL, pass `{ policy: \"restricted\", params }` to enforce the fail-closed `sqlparser` AST policy and safe `$1` / `$name` bind parameters, and pair with OS/container isolation for untrusted workloads.",
    "signature": "static sql(query: string, tables?: Record<string, DataFrame | LazyFrame>, opts?: SqlOptions): LazyFrame",
    "parameters": [
      {
        "name": "query",
        "type": "string"
      },
      {
        "name": "tables",
        "type": "Record<string, DataFrame | LazyFrame>",
        "optional": true
      },
      {
        "name": "opts",
        "type": "SqlOptions",
        "optional": true
      }
    ],
    "returns": "LazyFrame",
    "examples": [
      "using out = LazyFrame.sql(\"SELECT a.id FROM a JOIN b ON a.id = b.id\", { a, b }, { policy: \"restricted\" }).collect();"
    ]
  },
  {
    "name": "schemaFields",
    "owner": "LazyFrame",
    "kind": "property",
    "description": "Resolves the logical schema without materializing rows (inspects CSV headers / Parquet footers).",
    "returns": "SchemaField[]"
  },
  {
    "name": "columns",
    "owner": "LazyFrame",
    "kind": "property",
    "description": "Column names resolved lazily without scanning data rows.",
    "returns": "string[]"
  },
  {
    "name": "schema",
    "owner": "LazyFrame",
    "kind": "property",
    "description": "Column name → DType map resolved lazily without scanning data rows.",
    "returns": "Record<string, DType>"
  },
  {
    "name": "explain",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Returns the Polars logical query plan (optimized by default) for inspecting pushdowns.",
    "signature": "explain(optimized?): string",
    "parameters": [
      {
        "name": "optimized",
        "optional": true
      }
    ],
    "returns": "string"
  },
  {
    "name": "collect",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Materializes this `LazyFrame` into an eager `DataFrame`.",
    "signature": "collect(opts?: CollectOptions): DataFrame",
    "parameters": [
      {
        "name": "opts",
        "type": "CollectOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame",
    "examples": [
      "using df = lf.collect({ engine: \"in-memory\" }); // fast path for tiny queries"
    ]
  },
  {
    "name": "head",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Returns a new `LazyFrame` limited to the first `n` rows (stays purely lazy — does not execute).",
    "signature": "head(n?): LazyFrame",
    "parameters": [
      {
        "name": "n",
        "optional": true
      }
    ],
    "returns": "LazyFrame"
  },
  {
    "name": "collectPreview",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Explicitly executes a bounded preview plan (default `limit: 10`, `engine: \"in-memory\"`) and returns the materialized preview `DataFrame` (dispose with `using`).",
    "signature": "collectPreview(opts?: CollectPreviewOptions): DataFrame",
    "parameters": [
      {
        "name": "opts",
        "type": "CollectPreviewOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "show",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Executes a bounded preview plan (`limit` rows), prints the formatted table preview, immediately disposes the temporary preview `DataFrame`, and returns `this` (`LazyFrame`). Note: unlike `lf.head(n)` (purely lazy), `lf.show()` triggers a bounded execution.",
    "signature": "show(limit?, opts?: Omit<FormatTableOptions, \"maxRows\">): this",
    "parameters": [
      {
        "name": "limit",
        "optional": true
      },
      {
        "name": "opts",
        "type": "Omit<FormatTableOptions, \"maxRows\">",
        "optional": true
      }
    ],
    "returns": "this"
  },
  {
    "name": "sinkParquet",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Streams this `LazyFrame` directly to a Parquet file on disk.",
    "signature": "sinkParquet(path: string, opts?: WriteParquetOptions): void",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "WriteParquetOptions",
        "optional": true
      }
    ],
    "returns": "void"
  },
  {
    "name": "sinkCsv",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Streams this `LazyFrame` directly to a CSV file on disk.",
    "signature": "sinkCsv(path: string, opts?: SinkCsvOptions): void",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "SinkCsvOptions",
        "optional": true
      }
    ],
    "returns": "void"
  },
  {
    "name": "sinkNdjson",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Streams this `LazyFrame` directly to an NDJSON file on disk.",
    "signature": "sinkNdjson(path: string): void",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      }
    ],
    "returns": "void"
  },
  {
    "name": "iterBatches",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Streams this `LazyFrame` out-of-core in bounded `DataFrame` batches backed by Polars `sink_batches` with 1-batch channel backpressure. **Ownership & disposal contract:** Each yielded `DataFrame` is automatically disposed before the next batch is pulled (or on normal completion, early `break`, or exception). Breaking out of the loop or disposing the generator immediately cancels and joins the native streaming worker, leaking zero handles.",
    "signature": "iterBatches(opts?: IterBatchesOptions): Generator<DataFrame, void, void>",
    "parameters": [
      {
        "name": "opts",
        "type": "IterBatchesOptions",
        "optional": true
      }
    ],
    "returns": "Generator<DataFrame, void, void>"
  },
  {
    "name": "help",
    "owner": "LazyFrame",
    "kind": "method",
    "description": "Returns interactive API help for `LazyFrame` (or a specific `LazyFrame` method). Pass `{ format: \"json\" }` for a structured `HelpResult`.",
    "signature": "help(method?: string, opts?: HelpOptions): string | HelpResult",
    "parameters": [
      {
        "name": "method",
        "type": "string",
        "optional": true
      },
      {
        "name": "opts",
        "type": "HelpOptions",
        "optional": true
      }
    ],
    "returns": "string | HelpResult"
  },
  {
    "name": "DataFrame",
    "kind": "class",
    "description": "Class DataFrame.",
    "examples": [
      "using df = DataFrame.readParquet(\"data.parquet\"); df.show(5);"
    ]
  },
  {
    "name": "scanParquet",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.scanParquet()",
    "signature": "static scanParquet(path: string | readonly string[]): LazyFrame",
    "parameters": [
      {
        "name": "path",
        "type": "string | readonly string[]"
      }
    ],
    "returns": "LazyFrame"
  },
  {
    "name": "scanCsv",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.scanCsv()",
    "signature": "static scanCsv(path: string, opts?: CsvOptions): LazyFrame",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "CsvOptions",
        "optional": true
      }
    ],
    "returns": "LazyFrame"
  },
  {
    "name": "sql",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Executes a standalone Polars SQL query (e.g. `SELECT * FROM read_parquet('...')` or against named tables) and returns the materialized `DataFrame`. Security: By default (`policy: \"trusted\"`), Polars `SQLContext` resolves file-reading table functions (`read_parquet`, `read_csv`, `read_ndjson`, `read_ipc`) against local paths and URLs. For user- or LLM-generated SQL, pass `{ policy: \"restricted\", params }` to enforce the fail-closed `sqlparser` AST policy and safe `$1` / `$name` bind parameters, and pair with OS/container isolation for untrusted workloads.",
    "signature": "static sql(query: string, tables?: Record<string, DataFrame | LazyFrame>, opts?: SqlOptions): DataFrame",
    "parameters": [
      {
        "name": "query",
        "type": "string"
      },
      {
        "name": "tables",
        "type": "Record<string, DataFrame | LazyFrame>",
        "optional": true
      },
      {
        "name": "opts",
        "type": "SqlOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame",
    "examples": [
      "using out = df.sql(\"SELECT * FROM self WHERE id >= $min\", undefined, { policy: \"restricted\", params: { min: 10 } });"
    ]
  },
  {
    "name": "readParquet",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.readParquet()",
    "signature": "static readParquet(path: string, opts?: ReadParquetOptions): DataFrame",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "ReadParquetOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "readCsv",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.readCsv()",
    "signature": "static readCsv(path: string, opts?: CsvOptions): DataFrame",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "CsvOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "readNdjson",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.readNdjson()",
    "signature": "static readNdjson(input: Uint8Array | string): DataFrame",
    "parameters": [
      {
        "name": "input",
        "type": "Uint8Array | string"
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "readIpc",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.readIpc()",
    "signature": "static readIpc(bytes: Uint8Array): DataFrame",
    "parameters": [
      {
        "name": "bytes",
        "type": "Uint8Array"
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "fromColumns",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Constructs a `DataFrame` from typed arrays, nullable typed array descriptors, or JS arrays. Note: Plain JS `number[]` arrays are encoded as `Float64`. For integer ID columns (especially when filtering with `IN` / `is_in` under Polars 2.0's strict numeric rules), pass `Int32Array`, `Uint32Array`, `BigInt64Array`, or `bigint[]`.",
    "signature": "static fromColumns(record: Record<string, ColumnInput>): DataFrame",
    "parameters": [
      {
        "name": "record",
        "type": "Record<string, ColumnInput>"
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "concat",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.concat()",
    "signature": "static concat(dfs: readonly DataFrame[], opts?: ConcatOptions): DataFrame",
    "parameters": [
      {
        "name": "dfs",
        "type": "readonly DataFrame[]"
      },
      {
        "name": "opts",
        "type": "ConcatOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "height",
    "owner": "DataFrame",
    "kind": "property",
    "description": "Property DataFrame.height.",
    "returns": "number"
  },
  {
    "name": "schemaFields",
    "owner": "DataFrame",
    "kind": "property",
    "description": "Property DataFrame.schemaFields.",
    "returns": "SchemaField[]"
  },
  {
    "name": "columns",
    "owner": "DataFrame",
    "kind": "property",
    "description": "Property DataFrame.columns.",
    "returns": "string[]"
  },
  {
    "name": "schema",
    "owner": "DataFrame",
    "kind": "property",
    "description": "Property DataFrame.schema.",
    "returns": "Record<string, DType>"
  },
  {
    "name": "lazy",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Converts this `DataFrame` into a `LazyFrame` without disposing the original.",
    "signature": "lazy(): LazyFrame",
    "returns": "LazyFrame"
  },
  {
    "name": "withHash64",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Computes an FNV-1a 64-bit hash across one or more columns directly on Arrow buffers in Rust, returning a new `DataFrame` with `target` (`UInt64`).",
    "signature": "withHash64(sources: string[], target: string, opts?: Hash64Options): DataFrame",
    "parameters": [
      {
        "name": "sources",
        "type": "string[]"
      },
      {
        "name": "target",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "Hash64Options",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "withUnixDate",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Converts an epoch timestamp, `Date`, `Datetime`, or ISO-8601 string column into `UInt32` `YYYYMMDD` or `(year << 4) | month` bit-packed values.",
    "signature": "withUnixDate(source: string, target: string, format: UnixDateFormat, opts?: UnixDateOptions): DataFrame",
    "parameters": [
      {
        "name": "source",
        "type": "string"
      },
      {
        "name": "target",
        "type": "string"
      },
      {
        "name": "format",
        "type": "UnixDateFormat"
      },
      {
        "name": "opts",
        "type": "UnixDateOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "geometryLength",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Computes parallel Haversine (`geographic`, EPSG:4326) or Euclidean (`projected`) lengths over a WKB `LineString`/`MultiLineString` column.",
    "signature": "geometryLength(geomCol: string, targetCol: string, opts?: GeometryLengthOptions): DataFrame",
    "parameters": [
      {
        "name": "geomCol",
        "type": "string"
      },
      {
        "name": "targetCol",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "GeometryLengthOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "allocateLineToPolygons",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Non-destructively apportions linear assets across intersecting polygons in `index`, returning either a compact allocation table (`mode: \"weights\"`) or clipped WKB parts (`mode: \"clipped\"`).",
    "signature": "allocateLineToPolygons(index: SpatialIndex, opts: AllocateLineOptions): DataFrame",
    "parameters": [
      {
        "name": "index",
        "type": "SpatialIndex"
      },
      {
        "name": "opts",
        "type": "AllocateLineOptions"
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "clipToBounds",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Clips WKB geometries against `[minX, minY, maxX, maxY]`, writing results to `targetCol`.",
    "signature": "clipToBounds(geomCol: string, bounds: Bounds, targetCol?): DataFrame",
    "parameters": [
      {
        "name": "geomCol",
        "type": "string"
      },
      {
        "name": "bounds",
        "type": "Bounds"
      },
      {
        "name": "targetCol",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "geometryBounds",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Parallel WKB pass computing contiguous `(minX, minY, maxX, maxY)` bounding boxes. Ideal for vector tile prep and generating GeoParquet / `hyparquet` bbox pruning columns.",
    "signature": "geometryBounds(geomCol: string): GeometryBoundsBuffers",
    "parameters": [
      {
        "name": "geomCol",
        "type": "string"
      }
    ],
    "returns": "GeometryBoundsBuffers"
  },
  {
    "name": "simplify",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Simplifies WKB geometries in parallel (`\"rdp\"` or `\"vw\"`, with optional `preserveTopology`), returning a new `DataFrame` with simplified WKB written to `opts.targetCol ?? geomCol`. Note: `tolerance` is in the geometry's native coordinate units (degrees for EPSG:4326, meters for projected CRS).",
    "signature": "simplify(geomCol: string, tolerance: number, opts?: SimplifyOptions): DataFrame",
    "parameters": [
      {
        "name": "geomCol",
        "type": "string"
      },
      {
        "name": "tolerance",
        "type": "number"
      },
      {
        "name": "opts",
        "type": "SimplifyOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "polygonCentroids",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Parallel WKB pass extracting polygon centroids (`mode: \"centroid\"`, area-weighted for MultiPolygons) or guaranteed interior points (`mode: \"interior_point\"`), returning contiguous `{ x: Float64Array, y: Float64Array, validity? }`.",
    "signature": "polygonCentroids(geomCol: string, opts?: PolygonCentroidsOptions): CentroidsBuffers",
    "parameters": [
      {
        "name": "geomCol",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "PolygonCentroidsOptions",
        "optional": true
      }
    ],
    "returns": "CentroidsBuffers"
  },
  {
    "name": "triangulatePolygons",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Triangulates WKB polygons in parallel via `geo` (`earcut`) in Rust, returning flat `{ vertices: Float64Array, indices: Uint32Array, featureOffsets: Uint32Array }` buffers.",
    "signature": "triangulatePolygons(geomCol: string): TriangulationBuffers",
    "parameters": [
      {
        "name": "geomCol",
        "type": "string"
      }
    ],
    "returns": "TriangulationBuffers"
  },
  {
    "name": "writeParquet",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.writeParquet()",
    "signature": "writeParquet(path: string, opts?: WriteParquetOptions): void",
    "parameters": [
      {
        "name": "path",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "WriteParquetOptions",
        "optional": true
      }
    ],
    "returns": "void"
  },
  {
    "name": "writeIpc",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.writeIpc()",
    "signature": "writeIpc(): Uint8Array",
    "returns": "Uint8Array"
  },
  {
    "name": "slice",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.slice()",
    "signature": "slice(offset: number, len: number): DataFrame",
    "parameters": [
      {
        "name": "offset",
        "type": "number"
      },
      {
        "name": "len",
        "type": "number"
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "rows",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.rows()",
    "signature": "rows(offset?, len?: number): Record<string, unknown>[]",
    "parameters": [
      {
        "name": "offset",
        "optional": true
      },
      {
        "name": "len",
        "type": "number",
        "optional": true
      }
    ],
    "returns": "Record<string, unknown>[]"
  },
  {
    "name": "row",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.row()",
    "signature": "row(idx: number): Record<string, unknown>",
    "parameters": [
      {
        "name": "idx",
        "type": "number"
      }
    ],
    "returns": "Record<string, unknown>"
  },
  {
    "name": "toRows",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Materializes a small or sliced `DataFrame` into JS row objects (`Record<string, unknown>[]`). Slices `offset` and `limit` in Rust before extracting columns so large DataFrames are never fully materialized. Defaults to `jsonSafe: true` (`Int64`/`UInt64` → decimal strings, `Date`/`Datetime` → ISO-8601, non-finite floats → `null`, `Binary` → `<Binary N bytes>` preview) so `JSON.stringify()` never throws or loses 64-bit precision. Pass `{ jsonSafe: false }` for native `bigint` / `Uint8Array` values. For multi-million-row extraction, use `df.toColumnar()` instead.",
    "signature": "toRows(opts?: ToRowsOptions): Record<string, unknown>[]",
    "parameters": [
      {
        "name": "opts",
        "type": "ToRowsOptions",
        "optional": true
      }
    ],
    "returns": "Record<string, unknown>[]",
    "examples": [
      "const rows = df.toRows({ offset: 0, limit: 20 }); // jsonSafe: true by default"
    ]
  },
  {
    "name": "toString",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Returns a Polars-style aligned ASCII/Unicode table preview of this `DataFrame` without materializing the full table. Pure (no side effects).",
    "signature": "toString(opts?: FormatTableOptions): string",
    "parameters": [
      {
        "name": "opts",
        "type": "FormatTableOptions",
        "optional": true
      }
    ],
    "returns": "string"
  },
  {
    "name": "show",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Prints a Polars-style aligned table preview to stdout and returns `this` for chaining.",
    "signature": "show(limit?, opts?: Omit<FormatTableOptions, \"maxRows\">): this",
    "parameters": [
      {
        "name": "limit",
        "optional": true
      },
      {
        "name": "opts",
        "type": "Omit<FormatTableOptions, \"maxRows\">",
        "optional": true
      }
    ],
    "returns": "this",
    "examples": [
      "df.show(10); // prints aligned ASCII table and returns df"
    ]
  },
  {
    "name": "profile",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Computes a deterministic native profile of this `DataFrame`, separating measured statistics (`stats`) from heuristic recommendations (`advisory`). Skips `Binary` (WKB) value scans by default; pass `{ sampleRows }` for large tables.",
    "signature": "profile(opts?: ProfileOptions): DataFrameProfile",
    "parameters": [
      {
        "name": "opts",
        "type": "ProfileOptions",
        "optional": true
      }
    ],
    "returns": "DataFrameProfile"
  },
  {
    "name": "describe",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Returns a human-readable summary `DataFrame` (column, dtype, role, non_null, null_pct, unique, min, max, mean) backed by `df.profile()`. Dispose the returned frame with `using`.",
    "signature": "describe(opts?: ProfileOptions): DataFrame",
    "parameters": [
      {
        "name": "opts",
        "type": "ProfileOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "validate",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Validates this `DataFrame` against a JSON-serializable `DataContract` (structural column rules, statistical bounds, and restricted-SQL row predicates), returning a typed `ValidationReport` with per-check failure counts and optional sample rows.",
    "signature": "validate(contract: DataContract): ValidationReport",
    "parameters": [
      {
        "name": "contract",
        "type": "DataContract"
      }
    ],
    "returns": "ValidationReport"
  },
  {
    "name": "help",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Returns interactive API help for `DataFrame` (or a specific `DataFrame` method). Pass `{ format: \"json\" }` for a structured `HelpResult`.",
    "signature": "help(method?: string, opts?: HelpOptions): string | HelpResult",
    "parameters": [
      {
        "name": "method",
        "type": "string",
        "optional": true
      },
      {
        "name": "opts",
        "type": "HelpOptions",
        "optional": true
      }
    ],
    "returns": "string | HelpResult"
  },
  {
    "name": "getColumn",
    "owner": "DataFrame",
    "kind": "method",
    "description": "DataFrame.getColumn()",
    "signature": "getColumn(name: string): Column",
    "parameters": [
      {
        "name": "name",
        "type": "string"
      }
    ],
    "returns": "Column"
  },
  {
    "name": "getStringView",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Shortcut for extracting a `String` column directly as a `StringView`. Throws `TypeError` if the column is not `String`.",
    "signature": "getStringView(name: string): StringView",
    "parameters": [
      {
        "name": "name",
        "type": "string"
      }
    ],
    "returns": "StringView"
  },
  {
    "name": "getBinaryView",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Shortcut for extracting a `Binary` column directly as a `BinaryView`. Throws `TypeError` if the column is not `Binary`.",
    "signature": "getBinaryView(name: string): BinaryView",
    "parameters": [
      {
        "name": "name",
        "type": "string"
      }
    ],
    "returns": "BinaryView"
  },
  {
    "name": "getTypedArray",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Shortcut for extracting a numeric, boolean, `Date`, or `Datetime` column directly as a `TypedArrayResult`. Throws `TypeError` if the column dtype cannot be extracted as a flat typed array.",
    "signature": "getTypedArray(name: string, opts?: ToTypedArrayOptions): TypedArrayResult",
    "parameters": [
      {
        "name": "name",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "ToTypedArrayOptions",
        "optional": true
      }
    ],
    "returns": "TypedArrayResult"
  },
  {
    "name": "toColumnar",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Bulk-extracts all (or selected) columns into a plain JS record of `TypedArrayResult` (numeric/boolean), `StringView` (`String`), or `BinaryView` (`Binary`) values so the native `DataFrame` handle can be disposed immediately afterward.",
    "signature": "toColumnar(columns?: readonly string[]): Record<string, ColumnarValue>",
    "parameters": [
      {
        "name": "columns",
        "type": "readonly string[]",
        "optional": true
      }
    ],
    "returns": "Record<string, ColumnarValue>",
    "examples": [
      "const cols = df.toColumnar([\"id\", \"name\"]); // dispose df right after"
    ]
  },
  {
    "name": "iterBatches",
    "owner": "DataFrame",
    "kind": "method",
    "description": "Yields sliced `DataFrame` batches of up to `batchSize` rows so binary packers can stream large tables with bounded memory. Each yielded batch is automatically disposed on the next iteration if not already disposed by the caller.",
    "signature": "iterBatches(batchSize: number): Generator<DataFrame, void, void>",
    "parameters": [
      {
        "name": "batchSize",
        "type": "number"
      }
    ],
    "returns": "Generator<DataFrame, void, void>"
  },
  {
    "name": "Column",
    "kind": "class",
    "description": "Column accessor bound to a live `DataFrame`. Does not hold an independent native handle; valid while its parent `DataFrame` is alive."
  },
  {
    "name": "get",
    "owner": "Column",
    "kind": "method",
    "description": "Returns the scalar value at row `index` (`number | bigint | boolean | string | Uint8Array | null`). Supports negative indexes (`-1` for the last row) and throws `RangeError` when out of bounds. Binary values return an independently owned `Uint8Array` copy. Note: O(1) slice in Rust — ideal for spot reads and small loops. For millions of rows, use `toTypedArray()`, `toStringView()`, `toBinaryView()`, or `df.toColumnar()`.",
    "signature": "get(index: number): ColumnScalar",
    "parameters": [
      {
        "name": "index",
        "type": "number"
      }
    ],
    "returns": "ColumnScalar",
    "examples": [
      "const first = df.getColumn(\"amount\").get(0); const last = df.getColumn(\"amount\").get(-1);"
    ]
  },
  {
    "name": "toTypedArray",
    "owner": "Column",
    "kind": "method",
    "description": "Rechunks the column in Rust and copies its numeric/boolean Arrow buffer into a contiguous JS `TypedArray` in a single `memcpy`.",
    "signature": "toTypedArray(opts?: ToTypedArrayOptions): TypedArrayResult",
    "parameters": [
      {
        "name": "opts",
        "type": "ToTypedArrayOptions",
        "optional": true
      }
    ],
    "returns": "TypedArrayResult"
  },
  {
    "name": "toBinaryBuffers",
    "owner": "Column",
    "kind": "method",
    "description": "Rechunks a `String` (`Utf8View`) or `Binary` (`BinaryView`) column into contiguous `{ offsets, data, validity? }` buffers without allocating per-row JS strings/Buffers.",
    "signature": "toBinaryBuffers(): BinaryBuffersResult",
    "returns": "BinaryBuffersResult"
  },
  {
    "name": "toBinaryView",
    "owner": "Column",
    "kind": "method",
    "description": "Returns a lightweight random-access `BinaryView` over `toBinaryBuffers()`.",
    "signature": "toBinaryView(): BinaryView",
    "returns": "BinaryView"
  },
  {
    "name": "toStringView",
    "owner": "Column",
    "kind": "method",
    "description": "Returns a lightweight random-access `StringView` (UTF-8) over `toBinaryBuffers()`.",
    "signature": "toStringView(): StringView",
    "returns": "StringView"
  },
  {
    "name": "BinaryView",
    "kind": "class",
    "description": "Lightweight random-access view over a packed `Binary` column returned by `col.toBinaryBuffers()`, avoiding per-row JS buffer allocations. Supports negative indexing (`-1` = last row) matching `Column.get(i)` and throws `RangeError` on out-of-bounds or non-integer indices."
  },
  {
    "name": "isNull",
    "owner": "BinaryView",
    "kind": "method",
    "description": "Returns `true` if row `index` is null. Supports negative indexing; throws `RangeError` out of bounds.",
    "signature": "isNull(index: number): boolean",
    "parameters": [
      {
        "name": "index",
        "type": "number"
      }
    ],
    "returns": "boolean"
  },
  {
    "name": "bytes",
    "owner": "BinaryView",
    "kind": "method",
    "description": "Returns a zero-copy `Uint8Array` subarray for row `index`, or `null` if null. Supports negative indexing; throws `RangeError` out of bounds.",
    "signature": "bytes(index: number): Uint8Array | null",
    "parameters": [
      {
        "name": "index",
        "type": "number"
      }
    ],
    "returns": "Uint8Array | null"
  },
  {
    "name": "equals",
    "owner": "BinaryView",
    "kind": "method",
    "description": "Compares the raw bytes of row `a` and row `b` without allocating strings or subarrays. Two null rows compare equal; a null and non-null row compare unequal. Supports negative indexing; throws `RangeError` out of bounds.",
    "signature": "equals(a: number, b: number): boolean",
    "parameters": [
      {
        "name": "a",
        "type": "number"
      },
      {
        "name": "b",
        "type": "number"
      }
    ],
    "returns": "boolean"
  },
  {
    "name": "byteAt",
    "owner": "BinaryView",
    "kind": "method",
    "description": "Returns the byte at `offset` within row `index`, or `-1` if null or `offset` is past row end. Supports negative row indexing; throws `RangeError` when row `index` is out of bounds.",
    "signature": "byteAt(index: number, offset?): number",
    "parameters": [
      {
        "name": "index",
        "type": "number"
      },
      {
        "name": "offset",
        "optional": true
      }
    ],
    "returns": "number"
  },
  {
    "name": "StringView",
    "kind": "class",
    "description": "Lightweight random-access UTF-8 view over a packed `String` column returned by `col.toBinaryBuffers()`. Uses a single shared `TextDecoder` on demand while also exposing `bytes(i)` for zero-string-allocation ASCII/WKT fast paths."
  },
  {
    "name": "get",
    "owner": "StringView",
    "kind": "method",
    "description": "Decodes row `index` as a JS string, or returns `null` if null. Supports negative indexing.",
    "signature": "get(index: number): string | null",
    "parameters": [
      {
        "name": "index",
        "type": "number"
      }
    ],
    "returns": "string | null"
  },
  {
    "name": "getOrEmpty",
    "owner": "StringView",
    "kind": "method",
    "description": "Decodes row `index` as a JS string, returning `\"\"` for nulls. Supports negative indexing.",
    "signature": "getOrEmpty(index: number): string",
    "parameters": [
      {
        "name": "index",
        "type": "number"
      }
    ],
    "returns": "string"
  },
  {
    "name": "SpatialIndex",
    "kind": "class",
    "description": "R-Tree spatial index backed by `cosmkiwi-spatial-core`. Implements `Disposable` for deterministic cleanup (`using idx = ...`)."
  },
  {
    "name": "fromDataFrame",
    "owner": "SpatialIndex",
    "kind": "method",
    "description": "Builds a `SpatialIndex` from a `DataFrame` containing polygon IDs and WKB geometries.",
    "signature": "static fromDataFrame(df: DataFrame, opts: SpatialIndexOptions): SpatialIndex",
    "parameters": [
      {
        "name": "df",
        "type": "DataFrame"
      },
      {
        "name": "opts",
        "type": "SpatialIndexOptions"
      }
    ],
    "returns": "SpatialIndex"
  },
  {
    "name": "fromParquetCached",
    "owner": "SpatialIndex",
    "kind": "method",
    "description": "Loads and caches a `SpatialIndex` from a Parquet boundary layer keyed by `(resolvedPath, idCol, geomCol, mtimeMs)` so reference layers are indexed once per run. Cached instances are owned by the cache — call `SpatialIndex.clearCache()` to release them rather than disposing a cached instance individually.",
    "signature": "static fromParquetCached(filePath: string, opts: SpatialIndexOptions): SpatialIndex",
    "parameters": [
      {
        "name": "filePath",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "SpatialIndexOptions"
      }
    ],
    "returns": "SpatialIndex"
  },
  {
    "name": "clearCache",
    "owner": "SpatialIndex",
    "kind": "method",
    "description": "Disposes and removes all cached `SpatialIndex` instances created via `fromParquetCached`.",
    "signature": "static clearCache(): void",
    "returns": "void"
  },
  {
    "name": "matchPoints",
    "owner": "SpatialIndex",
    "kind": "method",
    "description": "Parallel point-in-polygon matching over `(xCol, yCol)` columns on `df`.",
    "signature": "matchPoints(df: DataFrame, xCol: string, yCol: string, targetCol: string): DataFrame",
    "parameters": [
      {
        "name": "df",
        "type": "DataFrame"
      },
      {
        "name": "xCol",
        "type": "string"
      },
      {
        "name": "yCol",
        "type": "string"
      },
      {
        "name": "targetCol",
        "type": "string"
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "matchGeometries",
    "owner": "SpatialIndex",
    "kind": "method",
    "description": "Parallel polygon matching over a WKB geometry column using `point | centroid | midpoint`.",
    "signature": "matchGeometries(df: DataFrame, geomCol: string, targetCol: string, strategy?: MatchStrategy): DataFrame",
    "parameters": [
      {
        "name": "df",
        "type": "DataFrame"
      },
      {
        "name": "geomCol",
        "type": "string"
      },
      {
        "name": "targetCol",
        "type": "string"
      },
      {
        "name": "strategy",
        "type": "MatchStrategy",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "nearest",
    "owner": "SpatialIndex",
    "kind": "method",
    "description": "Batch nearest-polygon lookup over flat `Float64Array` coordinate slices. Points inside a polygon return distance `0`; points inside an interior hole return the distance to the nearest hole edge (or another closer polygon). No-match rows return `null` in `ids[i]` and `NaN` in `distances[i]`.",
    "signature": "nearest(xs: Float64Array, ys: Float64Array, opts?: PointNearestOptions): PointNearestResult",
    "parameters": [
      {
        "name": "xs",
        "type": "Float64Array"
      },
      {
        "name": "ys",
        "type": "Float64Array"
      },
      {
        "name": "opts",
        "type": "PointNearestOptions",
        "optional": true
      }
    ],
    "returns": "PointNearestResult"
  },
  {
    "name": "matchNearest",
    "owner": "SpatialIndex",
    "kind": "method",
    "description": "Appends nearest-polygon ID and distance columns onto a `DataFrame`.",
    "signature": "matchNearest(df: DataFrame, xCol: string, yCol: string, opts?: PointMatchNearestOptions): DataFrame",
    "parameters": [
      {
        "name": "df",
        "type": "DataFrame"
      },
      {
        "name": "xCol",
        "type": "string"
      },
      {
        "name": "yCol",
        "type": "string"
      },
      {
        "name": "opts",
        "type": "PointMatchNearestOptions",
        "optional": true
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "NetworkGraph",
    "kind": "class",
    "description": "Topological or spatially-snapped network graph backed by `cosmkiwi-spatial-core`. Supports connected components, switch-aware tracing, flow accumulation, Dijkstra routing, and compact binary CSR `.graph.bin` export for edge WASM runtimes."
  },
  {
    "name": "fromEdges",
    "owner": "NetworkGraph",
    "kind": "method",
    "description": "Builds a `NetworkGraph` from explicit `fromCol` / `toCol` / `lengthCol` columns.",
    "signature": "static fromEdges(df: DataFrame, opts: NetworkFromEdgesOptions): NetworkGraph",
    "parameters": [
      {
        "name": "df",
        "type": "DataFrame"
      },
      {
        "name": "opts",
        "type": "NetworkFromEdgesOptions"
      }
    ],
    "returns": "NetworkGraph"
  },
  {
    "name": "fromWkb",
    "owner": "NetworkGraph",
    "kind": "method",
    "description": "Builds a `NetworkGraph` by spatially snapping WKB `LineString` endpoints.",
    "signature": "static fromWkb(df: DataFrame, opts: NetworkFromWkbOptions): NetworkGraph",
    "parameters": [
      {
        "name": "df",
        "type": "DataFrame"
      },
      {
        "name": "opts",
        "type": "NetworkFromWkbOptions"
      }
    ],
    "returns": "NetworkGraph"
  },
  {
    "name": "fromCsr",
    "owner": "NetworkGraph",
    "kind": "method",
    "description": "Deserializes a compact binary CSR `.graph.bin` buffer into a `NetworkGraph`.",
    "signature": "static fromCsr(bytes: Uint8Array): NetworkGraph",
    "parameters": [
      {
        "name": "bytes",
        "type": "Uint8Array"
      }
    ],
    "returns": "NetworkGraph"
  },
  {
    "name": "connectedComponents",
    "owner": "NetworkGraph",
    "kind": "method",
    "description": "Computes connected components (`edge_idx, component_id, component_size, is_isolated`).",
    "signature": "connectedComponents(): DataFrame",
    "returns": "DataFrame"
  },
  {
    "name": "trace",
    "owner": "NetworkGraph",
    "kind": "method",
    "description": "Traces upstream/downstream/both reachability respecting open/closed edge status.",
    "signature": "trace(opts: NetworkTraceOptions): DataFrame",
    "parameters": [
      {
        "name": "opts",
        "type": "NetworkTraceOptions"
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "accumulateFlow",
    "owner": "NetworkGraph",
    "kind": "method",
    "description": "Accumulates per-edge demand downstream in topological order (requires `directed: true`). Returns `DataFrame` with columns `edge_idx`, `cumulative_<demandCol>`, `upstream_edge_count`.",
    "signature": "accumulateFlow(df: DataFrame, opts: AccumulateFlowOptions): DataFrame",
    "parameters": [
      {
        "name": "df",
        "type": "DataFrame"
      },
      {
        "name": "opts",
        "type": "AccumulateFlowOptions"
      }
    ],
    "returns": "DataFrame"
  },
  {
    "name": "shortestPath",
    "owner": "NetworkGraph",
    "kind": "method",
    "description": "Computes least-cost shortest path via Dijkstra, returning `null` if unreachable. Optionally routes using a custom numeric `costCol` from `df` instead of edge `length_m`.",
    "signature": "shortestPath(fromNode: number, toNode: number, cost?: { df: DataFrame; costCol: string }): ShortestPathResult | null",
    "parameters": [
      {
        "name": "fromNode",
        "type": "number"
      },
      {
        "name": "toNode",
        "type": "number"
      },
      {
        "name": "cost",
        "type": "{ df: DataFrame; costCol: string }",
        "optional": true
      }
    ],
    "returns": "ShortestPathResult | null"
  },
  {
    "name": "toCsr",
    "owner": "NetworkGraph",
    "kind": "method",
    "description": "Exports this graph to a compact binary CSR `.graph.bin` artifact for edge WASM.",
    "signature": "toCsr(): Uint8Array",
    "returns": "Uint8Array"
  },
  {
    "name": "diffProfile",
    "kind": "function",
    "description": "Pure-TypeScript drift comparator over two `DataFrameProfile` JSON snapshots. Defaults to `\"warn\"` severity and supports configurable sentinel lists for detecting sentinel flooding, schema changes, join fan-outs, and null/cardinality drift. Works deterministically without loading the native Rust FFI binary.",
    "signature": "diffProfile(baseline: DataFrameProfile, current: DataFrameProfile, tolerances?: ProfileDriftTolerances): ProfileDiffReport",
    "parameters": [
      {
        "name": "baseline",
        "type": "DataFrameProfile"
      },
      {
        "name": "current",
        "type": "DataFrameProfile"
      },
      {
        "name": "tolerances",
        "type": "ProfileDriftTolerances",
        "optional": true
      }
    ],
    "returns": "ProfileDiffReport"
  },
  {
    "name": "help",
    "kind": "function",
    "description": "Top-level function help.",
    "signature": "help(topic?: string, opts?: HelpOptions): string | HelpResult",
    "parameters": [
      {
        "name": "topic",
        "type": "string",
        "optional": true
      },
      {
        "name": "opts",
        "type": "HelpOptions",
        "optional": true
      }
    ],
    "returns": "string | HelpResult",
    "examples": [
      "help(\"toRows\", { format: \"json\" });"
    ]
  }
];
