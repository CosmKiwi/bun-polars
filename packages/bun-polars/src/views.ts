import type { BinaryBuffersResult } from "./types.js";

const sharedUtf8Decoder = new TextDecoder();

/**
 * Lightweight random-access view over a packed `Binary` column returned by
 * `col.toBinaryBuffers()`, avoiding per-row JS buffer allocations.
 *
 * Supports negative indexing (`-1` = last row) matching `Column.get(i)` and
 * throws `RangeError` on out-of-bounds or non-integer indices.
 */
export class BinaryView {
  readonly offsets: Uint32Array | BigUint64Array;
  readonly data: Uint8Array;
  readonly validity?: Uint8Array;
  readonly length: number;

  constructor(bufs: BinaryBuffersResult) {
    this.offsets = bufs.offsets;
    this.data = bufs.data;
    this.validity = bufs.validity;
    this.length = Math.max(0, bufs.offsets.length - 1);
  }

  protected resolveIndex(index: number): number {
    if (!Number.isInteger(index)) {
      throw new RangeError(`View index must be an integer, got ${index}`);
    }
    const resolved = index < 0 ? this.length + index : index;
    if (resolved < 0 || resolved >= this.length) {
      throw new RangeError(
        `View index ${index} out of bounds for length ${this.length}`,
      );
    }
    return resolved;
  }

  /** Returns `true` if row `index` is null. Supports negative indexing; throws `RangeError` out of bounds. */
  isNull(index: number): boolean {
    const i = this.resolveIndex(index);
    return this.validity !== undefined && this.validity[i] === 0;
  }

  /**
   * Returns a zero-copy `Uint8Array` subarray for row `index`, or `null` if null.
   * Supports negative indexing; throws `RangeError` out of bounds.
   */
  bytes(index: number): Uint8Array | null {
    const i = this.resolveIndex(index);
    if (this.validity !== undefined && this.validity[i] === 0) return null;
    const start = Number(this.offsets[i]);
    const end = Number(this.offsets[i + 1]);
    return this.data.subarray(start, end);
  }

  /**
   * Compares the raw bytes of row `a` and row `b` without allocating strings or subarrays.
   * Two null rows compare equal; a null and non-null row compare unequal.
   * Supports negative indexing; throws `RangeError` out of bounds.
   */
  equals(a: number, b: number): boolean {
    const ia = this.resolveIndex(a);
    const ib = this.resolveIndex(b);
    const nullA = this.validity !== undefined && this.validity[ia] === 0;
    const nullB = this.validity !== undefined && this.validity[ib] === 0;
    if (nullA || nullB) return nullA === nullB;
    const startA = Number(this.offsets[ia]);
    const lenA = Number(this.offsets[ia + 1]) - startA;
    const startB = Number(this.offsets[ib]);
    const lenB = Number(this.offsets[ib + 1]) - startB;
    if (lenA !== lenB) return false;
    for (let k = 0; k < lenA; k++) {
      if (this.data[startA + k] !== this.data[startB + k]) return false;
    }
    return true;
  }

  /**
   * Returns the byte at `offset` within row `index`, or `-1` if null or `offset` is past row end.
   * Supports negative row indexing; throws `RangeError` when row `index` is out of bounds.
   */
  byteAt(index: number, offset = 0): number {
    const i = this.resolveIndex(index);
    if ((this.validity !== undefined && this.validity[i] === 0) || offset < 0) return -1;
    const start = Number(this.offsets[i]);
    const end = Number(this.offsets[i + 1]);
    return start + offset < end ? this.data[start + offset] : -1;
  }
}

/**
 * Lightweight random-access UTF-8 view over a packed `String` column returned by
 * `col.toBinaryBuffers()`. Uses a single shared `TextDecoder` on demand while also
 * exposing `bytes(i)` for zero-string-allocation ASCII/WKT fast paths.
 */
export class StringView extends BinaryView {
  /** Decodes row `index` as a JS string, or returns `null` if null. Supports negative indexing. */
  get(index: number): string | null {
    const slice = this.bytes(index);
    return slice === null ? null : sharedUtf8Decoder.decode(slice);
  }

  /** Decodes row `index` as a JS string, returning `""` for nulls. Supports negative indexing. */
  getOrEmpty(index: number): string {
    const slice = this.bytes(index);
    if (slice === null || slice.byteLength === 0) return "";
    return sharedUtf8Decoder.decode(slice);
  }
}
