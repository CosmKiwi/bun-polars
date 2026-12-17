import { ptr } from "bun:ffi";
import {
  bufPtr,
  checkStatus,
  copyAndFreeBytes,
  copyAndFreeString,
  encodeJson,
  encodeUtf8,
  getNativeLib,
  toOwnedArrayBuffer,
} from "./ffi.js";
import type {
  BinaryBuffersResult,
  ColumnScalar,
  DType,
  NumericTypedArray,
  ToTypedArrayOptions,
  TypedArrayResult,
} from "./types.js";
import { BinaryView, StringView } from "./views.js";

interface TypedArrayMetaJson {
  dtype: string;
  len: number;
  hasValidity: boolean;
}

interface BinaryBuffersMetaJson {
  len: number;
  offsetWidth: 4 | 8;
  hasValidity: boolean;
  isUtf8: boolean;
}

function wrapTypedBytes(dtype: string, bytes: Uint8Array): NumericTypedArray {
  const buf = toOwnedArrayBuffer(bytes);
  switch (dtype) {
    case "u8":
    case "bool":
      return new Uint8Array(buf);
    case "u16":
      return new Uint16Array(buf);
    case "u32":
      return new Uint32Array(buf);
    case "u64":
      return new BigUint64Array(buf);
    case "i8":
      return new Int8Array(buf);
    case "i16":
      return new Int16Array(buf);
    case "i32":
      return new Int32Array(buf);
    case "i64":
      return new BigInt64Array(buf);
    case "f32":
      return new Float32Array(buf);
    case "f64":
      return new Float64Array(buf);
    default:
      throw new Error(`Unsupported typed array dtype returned from FFI: ${dtype}`);
  }
}

// Reusable scratch out-slots for synchronous column extraction FFI calls.
const colMetaPtr = new BigUint64Array(1);
const colMetaLen = new BigUint64Array(1);
const colOffsetsPtr = new BigUint64Array(1);
const colOffsetsLen = new BigUint64Array(1);
const colDataPtr = new BigUint64Array(1);
const colDataLen = new BigUint64Array(1);
const colValPtr = new BigUint64Array(1);
const colValLen = new BigUint64Array(1);

/**
 * Column accessor bound to a live `DataFrame`.
 * Does not hold an independent native handle; valid while its parent `DataFrame` is alive.
 */
export class Column {
  readonly name: string;
  readonly dtype: DType;
  readonly #getHandle: () => bigint;
  readonly #getCell: ((index: number) => ColumnScalar) | undefined;

  constructor(
    name: string,
    dtype: DType,
    getHandle: () => bigint,
    getCell?: (index: number) => ColumnScalar,
  ) {
    this.name = name;
    this.dtype = dtype;
    this.#getHandle = getHandle;
    this.#getCell = getCell;
  }

  /**
   * Returns the scalar value at row `index` (`number | bigint | boolean | string | Uint8Array | null`).
   * Supports negative indexes (`-1` for the last row) and throws `RangeError` when out of bounds.
   * Binary values return an independently owned `Uint8Array` copy.
   *
   * Note: O(1) slice in Rust — ideal for spot reads and small loops. For millions of rows,
   * use `toTypedArray()`, `toStringView()`, `toBinaryView()`, or `df.toColumnar()`.
   */
  get(index: number): ColumnScalar {
    if (!this.#getCell) {
      throw new Error(`Column("${this.name}").get() requires a parent DataFrame`);
    }
    return this.#getCell(index);
  }

  /**
   * Rechunks the column in Rust and copies its numeric/boolean Arrow buffer into
   * a contiguous JS `TypedArray` in a single `memcpy`.
   */
  toTypedArray(opts?: ToTypedArrayOptions): TypedArrayResult {
    const lib = getNativeLib();
    const dfHandle = this.#getHandle();
    const nameBytes = encodeUtf8(this.name);
    const optsBytes = encodeJson(opts);

    const status = lib.symbols.bp_df_col_to_typed_array(
      dfHandle,
      bufPtr(nameBytes),
      nameBytes.byteLength,
      bufPtr(optsBytes),
      optsBytes.byteLength,
      ptr(colMetaPtr),
      ptr(colMetaLen),
      ptr(colDataPtr),
      ptr(colDataLen),
      ptr(colValPtr),
      ptr(colValLen),
    );
    checkStatus(status, `Column("${this.name}").toTypedArray`);

    const metaJson = copyAndFreeString(colMetaPtr, colMetaLen);
    const dataBytes = copyAndFreeBytes(colDataPtr, colDataLen);
    const valBytes = copyAndFreeBytes(colValPtr, colValLen);

    const meta = JSON.parse(metaJson) as TypedArrayMetaJson;
    const result: TypedArrayResult = {
      dtype: meta.dtype,
      data: wrapTypedBytes(meta.dtype, dataBytes),
    };
    if (meta.hasValidity) {
      result.validity = valBytes;
    }
    return result;
  }

  /**
   * Rechunks a `String` (`Utf8View`) or `Binary` (`BinaryView`) column into
   * contiguous `{ offsets, data, validity? }` buffers without allocating per-row JS strings/Buffers.
   */
  toBinaryBuffers(): BinaryBuffersResult {
    const lib = getNativeLib();
    const dfHandle = this.#getHandle();
    const nameBytes = encodeUtf8(this.name);

    const status = lib.symbols.bp_df_col_to_binary_buffers(
      dfHandle,
      bufPtr(nameBytes),
      nameBytes.byteLength,
      ptr(colMetaPtr),
      ptr(colMetaLen),
      ptr(colOffsetsPtr),
      ptr(colOffsetsLen),
      ptr(colDataPtr),
      ptr(colDataLen),
      ptr(colValPtr),
      ptr(colValLen),
    );
    checkStatus(status, `Column("${this.name}").toBinaryBuffers`);

    const metaJson = copyAndFreeString(colMetaPtr, colMetaLen);
    const offsetsBytes = copyAndFreeBytes(colOffsetsPtr, colOffsetsLen);
    const dataBytes = copyAndFreeBytes(colDataPtr, colDataLen);
    const valBytes = copyAndFreeBytes(colValPtr, colValLen);

    const meta = JSON.parse(metaJson) as BinaryBuffersMetaJson;
    const offsetsBuf = toOwnedArrayBuffer(offsetsBytes);
    const offsets =
      meta.offsetWidth === 8
        ? new BigUint64Array(offsetsBuf)
        : new Uint32Array(offsetsBuf);

    const result: BinaryBuffersResult = {
      offsets,
      data: dataBytes,
      isUtf8: meta.isUtf8,
    };
    if (meta.hasValidity) {
      result.validity = valBytes;
    }
    return result;
  }

  /**
   * Returns a lightweight random-access `BinaryView` over `toBinaryBuffers()`.
   */
  toBinaryView(): BinaryView {
    return new BinaryView(this.toBinaryBuffers());
  }

  /**
   * Returns a lightweight random-access `StringView` (UTF-8) over `toBinaryBuffers()`.
   */
  toStringView(): StringView {
    return new StringView(this.toBinaryBuffers());
  }
}
