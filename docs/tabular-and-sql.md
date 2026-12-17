# Tabular Analytics, SQL & Zero-Row-Object Extraction

`@cosmkiwi/bun-polars` uses a **SQL-first `LazyFrame` + bulk columnar extraction** model. Instead of materializing millions of JS row objects (`toRecords()`), you push filtering, casting, aggregation, and sorting into Rust Polars SQL, then extract contiguous `TypedArray` / `StringView` / `BinaryView` buffers directly.

---

## 1. Memory Lifecycle (`using` & `dispose()`)

Every `LazyFrame`, `DataFrame`, `SpatialIndex`, and `NetworkGraph` wraps a generational Rust handle implementing `Disposable` (`[Symbol.dispose]()`). Always bind handles with `using` (or call `.dispose()` in a `finally` block) so native Arrow memory is released deterministically without waiting for garbage collection:

```ts
import { LazyFrame, DataFrame, liveHandleCount } from "@cosmkiwi/bun-polars";

{
  using lf = LazyFrame.scanParquet("data/*.parquet");
  using df = lf.sql("SELECT region, COUNT(*) AS n FROM self GROUP BY region").collect();
  console.log(df.rows()); // small summary table — rows() is fine here
}

console.log("Leaked handles:", liveHandleCount()); // 0
```

> **TypeScript config note:** Include `"ESNext.Disposable"` in `compilerOptions.lib` if `tsc` complains about `using`.

---

## 2. Scanning & Writing Files

### Parquet (single file, glob, or explicit file list)

```ts
import { LazyFrame, DataFrame } from "@cosmkiwi/bun-polars";

// Single file or glob
using lf = LazyFrame.scanParquet("data/part-*.parquet");

// Explicit list of Parquet paths
using multi = LazyFrame.scanParquet(["data/2025.parquet", "data/2026.parquet"]);

// Inspect schema without reading data rows
console.log(lf.columns); // string[]
console.log(lf.schema);  // Record<string, DType>

// Stream directly to Zstd Parquet without materializing the full table in JS
lf.sql("SELECT id, amount FROM self WHERE amount > 0 ORDER BY id")
  .sinkParquet("out/filtered.parquet", { compression: "zstd", compressionLevel: 3 });

// Eager read with column projection & row limit
using sample = DataFrame.readParquet("out/filtered.parquet", {
  columns: ["id", "amount"],
  nRows: 1000,
});
```

### CSV (including dirty/mixed-type files)

When a CSV has sparse alphanumeric columns (e.g. postal/unit codes that look numeric for the first 10,000 rows and then contain `"1A"`), pass `{ allStrings: true }` (alias for `inferSchemaLength: 0`) and cast explicitly in SQL with `TRY_CAST`:

```ts
using raw = LazyFrame.scanCsv("data/raw.csv", { allStrings: true });

// Check optional columns before building SQL (zero data scan)
const hasSuffix = raw.columns.includes("suffix");

using df = raw
  .sql(`
    SELECT
      TRIM(name) AS name,
      TRY_CAST(code AS UINTEGER) AS code,
      ${hasSuffix ? "suffix" : "'' AS suffix"}
    FROM self
    WHERE status = 'Active'
  `)
  .collect();
```

### In-memory construction & IPC / NDJSON

```ts
// Build directly from JS TypedArrays or arrays (no row objects)
using df = DataFrame.fromColumns({
  id: new Uint32Array([1, 2, 3]),
  score: new Float64Array([0.9, 0.5, 0.1]),
  label: ["alpha", "beta", null],
});

// NDJSON from bytes
using fromJson = DataFrame.readNdjson(new TextEncoder().encode('{"a":1}\n{"a":2}\n'));

// Arrow IPC round-trip
const ipcBytes: Uint8Array = df.writeIpc();
using restored = DataFrame.readIpc(ipcBytes);
```

---

## 3. SQL Execution, Bind Parameters & Restricted Policy

Both `LazyFrame.sql()` (returns a new `LazyFrame`) and `DataFrame.sql()` (returns an eager `DataFrame`) support:
- **`self`** referring to the receiver frame, plus any additional named tables in the second argument.
- **Standalone queries** via `LazyFrame.sql("SELECT ...", { a: dfA, b: dfB })`.
- **Portable type aliases** normalized via `sqlparser` AST (`UINT8`→`UTINYINT`, `UINT16`→`USMALLINT`, `UINT32`→`UINTEGER`, `UINT64`→`UBIGINT`, `STRING`/`TEXT`→`VARCHAR`).
- **Safe bind parameters** (`$1`, `$2` positional or `$name` / `:name` named) substituted at the AST literal level.
- **Fail-closed `policy: "restricted"`** blocking file-reading table functions (`read_parquet`, `read_csv`, `read_ndjson`, `read_ipc`), `COPY`, DDL/DML, and stacked queries while allowing read-only `SELECT`, CTEs (`WITH`), `JOIN`s, `PIVOT`, and `UNPIVOT`.

```ts
// Restricted SQL with named bind parameters & multi-table JOIN
using result = orders
  .sql(
    `
    WITH filtered AS (
      SELECT o.order_id, o.customer_id, o.total
      FROM self o
      WHERE o.total >= $min_total AND o.region = $region
    )
    SELECT f.order_id, c.tier, f.total
    FROM filtered f
    LEFT JOIN customers c ON f.customer_id = c.id
    ORDER BY f.order_id
    `,
    { customers },
    {
      policy: "restricted",
      params: { min_total: 100.0, region: "NZ" },
    },
  )
  .collect();
```

> **Security note:** `policy: "restricted"` is an AST-level guardrail. For genuinely untrusted or multi-tenant workloads, always pair it with OS/container-level isolation.

### Collect engine & ordering notes

- **Row order:** Under Polars 2.x's default streaming engine, `JOIN` and `GROUP BY` do not preserve input order. Always include an explicit `ORDER BY` when deterministic row order matters.
- **Tiny latency-sensitive queries:** `lf.collect({ engine: "in-memory" })` avoids streaming pipeline setup overhead for sub-millisecond queries on small frames.
- **Long-running queries in HTTP servers:** `bun:ffi` calls are synchronous. Offload multi-second `.collect()` or `.sinkParquet()` calls to a Bun `Worker` thread so the main event loop stays responsive.

---

## 4. Inspecting Results vs. Bulk Columnar Extraction

Choose the extraction method based on result size:

| Pattern | API | Use When |
| :--- | :--- | :--- |
| **Single scalar / 1-row aggregate** | `df.row(0)` / `col.get(i)` | `SELECT COUNT(*), SUM(...)` or spot-reading a single typed scalar (O(1) slice; supports `-1` for last row) |
| **REPL / terminal preview** | `df.show(limit?)` / `df.toString()` / `console.log(df)` | Aligned Polars-style ASCII table preview without materializing the full `DataFrame` |
| **Small summary / JSON / UI table** | `df.toRows({ offset?, limit?, jsonSafe? })` | MCP/HTTP JSON, `console.table()`, or headless tables (`jsonSafe: true` by default — safe `Int64` decimal strings, ISO dates, bounded binary previews) |
| **Millions of rows / binary packing** | `df.toColumnar(columns?)` / `df.getTypedArray()` / `df.getStringView()` | Bulk `TypedArray` / `StringView` / `BinaryView` extraction with zero JS row objects |
| **Interactive API discovery** | `help(topic?, { format: "json" })` / `df.help()` / `lf.help()` | Versioned JSON metadata for agents & tooling (works without loading the native binary) |

```ts
// 1. Single-row aggregate & uniform scalar access
using stats = lf.sql("SELECT COUNT(*) AS n, SUM(amount) AS total FROM self").collect();
const { n, total } = stats.row(0);
const lastAmount = stats.getColumn("total").get(-1);

// 2. REPL preview & JSON-safe small summary
using byRegion = lf.sql("SELECT region, COUNT(*) AS n FROM self GROUP BY region").collect();
byRegion.show(10);
const payload = JSON.stringify(byRegion.toRows({ limit: 20 })); // safe for Int64/Date/Datetime/Binary
```

### `df.toColumnar()` — bulk extract and dispose immediately

`df.toColumnar(columns?)` extracts every selected column into **independently owned JS buffers** (`TypedArrayResult`, `StringView`, or `BinaryView`), allowing you to dispose the Rust `DataFrame` immediately:

```ts
import {
  LazyFrame,
  type StringView,
  type TypedArrayResult,
} from "@cosmkiwi/bun-polars";

const { n, name, amount } = (() => {
  using raw = LazyFrame.scanParquet("data/records.parquet");
  using df = raw
    .sql("SELECT name, amount FROM self ORDER BY name, amount")
    .collect();
  const cols = df.toColumnar(["name", "amount"]);
  return {
    n: df.height,
    name: cols.name as StringView,
    amount: (cols.amount as TypedArrayResult).data as Float64Array,
  };
})(); // Native Rust DataFrame is already freed here!
```

### Sorted-run packing with `StringView` (zero unnecessary string decoding)

After an `ORDER BY`, `StringView.equals(i, j)` compares raw UTF-8 bytes directly without allocating JS strings, and `StringView.byteAt(i)` reads a single ASCII byte without allocating a subarray:

```ts
let groups = 0;
for (let i = 0; i < n; i++) {
  if (i === 0 || !name.equals(i, i - 1)) {
    // Only decode the JS string once per unique group boundary!
    const groupLabel = name.getOrEmpty(i);
    groups++;
  }
  const value = amount[i];
}
```

### Streaming large tables in bounded batches

```ts
for (const batch of df.iterBatches(65_536)) {
  const cols = batch.toColumnar(["id", "payload"]);
  // pack batch into output stream — batch is auto-disposed on next iteration
}
```

---

## 5. Native Arrow Scalar Helpers

For hot ETL transforms that are awkward or slow in pure SQL:

```ts
// Deterministic FNV-1a 64-bit hash across columns -> UInt64
using hashed = df.withHash64(["region", "asset_id"], "asset_hash", {
  separator: ":",
  nullSentinel: "__NULL__",
});

// Fast epoch / Date / ISO-8601 string -> UInt32 YYYYMMDD or (year << 4) | month
using dated = hashed.withUnixDate("installed_at", "install_yyyymmdd", "yyyymmdd");
```

---

## Quick API Reference

| Class / Method | Purpose |
|---|---|
| `LazyFrame.scanParquet(path \| paths[])` | Lazy Parquet scan (file, glob, or path list) |
| `LazyFrame.scanCsv(path, { allStrings, ... })` | Lazy CSV scan |
| `LazyFrame.concat(frames, { how })` | Vertical or diagonal lazy concatenation |
| `lf.columns` / `lf.schema` / `lf.schemaFields` | Zero-scan schema inspection |
| `lf.sql(query, tables?, { policy, params })` | Polars SQL returning a `LazyFrame` |
| `lf.explain(optimized?)` | Inspect optimized logical plan |
| `lf.collect({ engine? })` | Materialize `DataFrame` (`"auto" \| "streaming" \| "in-memory"`) |
| `lf.sinkParquet(path, { compression? })` | Stream directly to Parquet on disk |
| `DataFrame.fromColumns(record)` | Construct from TypedArrays or JS arrays |
| `DataFrame.readParquet / readCsv / readNdjson / readIpc` | Eager readers |
| `df.toColumnar(columns?)` | Bulk extract owned `TypedArrayResult` / `StringView` / `BinaryView` |
| `df.getColumn(name)` | `Column` handle (`toTypedArray`, `toBinaryBuffers`, `toStringView`, `toBinaryView`) |
| `df.iterBatches(batchSize)` | Auto-disposing sliced batch iterator |
| `df.withHash64(...)` / `df.withUnixDate(...)` | Native Arrow FNV-1a hash & date integer packing |
| `StringView` / `BinaryView` | `get(i)`, `getOrEmpty(i)`, `bytes(i)`, `isNull(i)`, `equals(a, b)`, `byteAt(i, off?)` |
