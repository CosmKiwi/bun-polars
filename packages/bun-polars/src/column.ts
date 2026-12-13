import { ptr } from "bun:ffi";
import {
  bufPtr,
  checkStatus,
  copyAndFreeBytes,
  decodeUtf8,
  encodeJson,
  encodeUtf8,
  getNativeLib,
} from "./ffi.js";
import type {
  BinaryBuffersResult,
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
  const buf = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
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

/**
 * Column accessor bound to a live `DataFrame`.
 * Does not hold an independent native handle; valid while its parent `DataFrame` is alive.
 */
export class Column {
  readonly name: string;
  readonly dtype: DType;
  readonly #getHandle: () => bigint;

  constructor(name: string, dtype: DType, getHandle: () => bigint) {
    this.name = name;
    this.dtype = dtype;
    this.#getHandle = getHandle;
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

    const outMetaPtr = new BigUint64Array(1);
    const outMetaLen = new BigUint64Array(1);
    const outDataPtr = new BigUint64Array(1);
    const outDataLen = new BigUint64Array(1);
    const outValPtr = new BigUint64Array(1);
    const outValLen = new BigUint64Array(1);

    const status = lib.symbols.bp_df_col_to_typed_array(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      bufPtr(optsBytes),
      BigInt(optsBytes.byteLength),
      ptr(outMetaPtr),
      ptr(outMetaLen),
      ptr(outDataPtr),
      ptr(outDataLen),
      ptr(outValPtr),
      ptr(outValLen),
    );
    checkStatus(status, `Column("${this.name}").toTypedArray`);

    const metaBytes = copyAndFreeBytes(outMetaPtr, outMetaLen);
    const dataBytes = copyAndFreeBytes(outDataPtr, outDataLen);
    const valBytes = copyAndFreeBytes(outValPtr, outValLen);

    const meta = JSON.parse(decodeUtf8(metaBytes)) as TypedArrayMetaJson;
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

    const outMetaPtr = new BigUint64Array(1);
    const outMetaLen = new BigUint64Array(1);
    const outOffsetsPtr = new BigUint64Array(1);
    const outOffsetsLen = new BigUint64Array(1);
    const outDataPtr = new BigUint64Array(1);
    const outDataLen = new BigUint64Array(1);
    const outValPtr = new BigUint64Array(1);
    const outValLen = new BigUint64Array(1);

    const status = lib.symbols.bp_df_col_to_binary_buffers(
      dfHandle,
      bufPtr(nameBytes),
      BigInt(nameBytes.byteLength),
      ptr(outMetaPtr),
      ptr(outMetaLen),
      ptr(outOffsetsPtr),
      ptr(outOffsetsLen),
      ptr(outDataPtr),
      ptr(outDataLen),
      ptr(outValPtr),
      ptr(outValLen),
    );
    checkStatus(status, `Column("${this.name}").toBinaryBuffers`);

    const metaBytes = copyAndFreeBytes(outMetaPtr, outMetaLen);
    const offsetsBytes = copyAndFreeBytes(outOffsetsPtr, outOffsetsLen);
    const dataBytes = copyAndFreeBytes(outDataPtr, outDataLen);
    const valBytes = copyAndFreeBytes(outValPtr, outValLen);

    const meta = JSON.parse(decodeUtf8(metaBytes)) as BinaryBuffersMetaJson;
    const offsetsBuf = offsetsBytes.buffer.slice(
      offsetsBytes.byteOffset,
      offsetsBytes.byteOffset + offsetsBytes.byteLength,
    );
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
