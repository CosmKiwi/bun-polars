import type { ColumnScalar, DType, TypedArrayResult } from "./types.js";
import type { BinaryView, StringView } from "./views.js";

const MS_PER_DAY = 86_400_000;

/** Returns `true` if `dtype` can be extracted via `Column.toTypedArray()`. */
export function isTypedArrayDType(dtype: DType): boolean {
  const lower = dtype.toLowerCase();
  return (
    dtype === "Boolean" ||
    lower === "date" ||
    lower.startsWith("datetime") ||
    dtype === "UInt8" ||
    dtype === "UInt16" ||
    dtype === "UInt32" ||
    dtype === "UInt64" ||
    dtype === "Int8" ||
    dtype === "Int16" ||
    dtype === "Int32" ||
    dtype === "Int64" ||
    dtype === "Float32" ||
    dtype === "Float64"
  );
}

/** Floor-divides a signed BigInt by a positive divisor (exact for pre-1970 negative timestamps). */
function divFloorBigInt(value: bigint, divisor: bigint): bigint {
  let q = value / divisor;
  const r = value % divisor;
  if (r < 0n) {
    q -= 1n;
  }
  return q;
}

/** Formats a Polars `Date` (days since 1970-01-01) as ISO `YYYY-MM-DD`. */
export function formatDateDays(days: number): string {
  const d = new Date(days * MS_PER_DAY);
  if (Number.isNaN(d.getTime())) {
    return String(days);
  }
  return d.toISOString().slice(0, 10);
}

/** Parses Polars `datetime[unit]` / `datetime[unit, tz]` time unit into ticks per millisecond. */
function datetimeScaleToMs(dtype: string): bigint {
  const match = dtype.match(/datetime\[\s*([^,\]]+)/i);
  const unit = match ? match[1].trim().toLowerCase() : "μs";
  if (unit === "ms") return 1n;
  if (unit === "ns") return 1_000_000n;
  // Default Polars unit: microseconds ("μs" or "us")
  return 1_000n;
}

/** Formats a Polars `Datetime` (`BigInt` ticks since epoch) as ISO-8601 UTC string. */
export function formatDatetimeTicks(ticks: bigint, dtype: DType): string {
  const scale = datetimeScaleToMs(dtype);
  const msBig = scale === 1n ? ticks : divFloorBigInt(ticks, scale);
  const ms = Number(msBig);
  if (!Number.isFinite(ms)) {
    return ticks.toString();
  }
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) {
    return ticks.toString();
  }
  return d.toISOString();
}

/** Reads a single scalar from an extracted `TypedArrayResult` at row `i`. */
export function readTypedArrayScalar(
  res: TypedArrayResult,
  dtype: DType,
  index: number,
): number | bigint | boolean | null {
  if (res.validity !== undefined && res.validity[index] === 0) {
    return null;
  }
  const raw = res.data[index];
  if (dtype === "Boolean") {
    return raw !== 0;
  }
  return raw;
}

/**
 * Converts a single extracted cell from a `TypedArrayResult`, `StringView`, or `BinaryView`
 * into its `toRows()` representation (`jsonSafe: true` vs `jsonSafe: false`).
 */
export function readRowCell(
  extracted: TypedArrayResult | StringView | BinaryView,
  dtype: DType,
  index: number,
  jsonSafe: boolean,
): unknown {
  if ("offsets" in extracted) {
    // StringView or BinaryView
    if (dtype === "String") {
      return (extracted as StringView).get(index);
    }
    const slice = (extracted as BinaryView).bytes(index);
    if (slice === null) return null;
    if (jsonSafe) {
      return `<Binary ${slice.byteLength} bytes>`;
    }
    return slice.slice();
  }

  const scalar = readTypedArrayScalar(extracted, dtype, index);
  if (scalar === null) return null;

  if (!jsonSafe) {
    return scalar;
  }

  const lower = dtype.toLowerCase();
  if (lower === "date") {
    return formatDateDays(scalar as number);
  }
  if (lower.startsWith("datetime")) {
    return formatDatetimeTicks(scalar as bigint, dtype);
  }
  if (typeof scalar === "bigint") {
    return scalar.toString();
  }
  if (typeof scalar === "number" && !Number.isFinite(scalar)) {
    return null;
  }
  return scalar;
}

/** Reads a native `ColumnScalar` from a 1-row extracted column buffer. */
export function readSingleNativeScalar(
  extracted: TypedArrayResult | StringView | BinaryView,
  dtype: DType,
): ColumnScalar {
  if ("offsets" in extracted) {
    if (dtype === "String") {
      return (extracted as StringView).get(0);
    }
    const slice = (extracted as BinaryView).bytes(0);
    return slice === null ? null : slice.slice();
  }
  return readTypedArrayScalar(extracted, dtype, 0);
}
