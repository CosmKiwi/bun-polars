import type { BinaryBuffersResult } from "./types.js";

const sharedUtf8Decoder = new TextDecoder();

/**
 * Lightweight random-access view over a packed `Binary` column returned by
 * `col.toBinaryBuffers()`, avoiding per-row JS buffer allocations.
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

  /** Returns `true` if row `index` is null. */
  isNull(index: number): boolean {
    return this.validity !== undefined && this.validity[index] === 0;
  }

  /**
   * Returns a zero-copy `Uint8Array` subarray for row `index`, or `null` if null.
   */
  bytes(index: number): Uint8Array | null {
    if (this.isNull(index)) return null;
    const start = Number(this.offsets[index]);
    const end = Number(this.offsets[index + 1]);
    return this.data.subarray(start, end);
  }

  /**
   * Compares the raw bytes of row `a` and row `b` without allocating strings or subarrays.
   * Two null rows compare equal; a null and non-null row compare unequal.
   */
  equals(a: number, b: number): boolean {
    const nullA = this.isNull(a);
    const nullB = this.isNull(b);
    if (nullA || nullB) return nullA === nullB;
    const startA = Number(this.offsets[a]);
    const lenA = Number(this.offsets[a + 1]) - startA;
    const startB = Number(this.offsets[b]);
    const lenB = Number(this.offsets[b + 1]) - startB;
    if (lenA !== lenB) return false;
    for (let k = 0; k < lenA; k++) {
      if (this.data[startA + k] !== this.data[startB + k]) return false;
    }
    return true;
  }

  /**
   * Returns the byte at `offset` within row `index`, or `-1` if null or out of bounds.
   * Useful for reading 1-byte ASCII flags/suffixes without allocating a subarray.
   */
  byteAt(index: number, offset = 0): number {
    if (this.isNull(index) || offset < 0) return -1;
    const start = Number(this.offsets[index]);
    const end = Number(this.offsets[index + 1]);
    return start + offset < end ? this.data[start + offset] : -1;
  }
}

/**
 * Lightweight random-access UTF-8 view over a packed `String` column returned by
 * `col.toBinaryBuffers()`. Uses a single shared `TextDecoder` on demand while also
 * exposing `bytes(i)` for zero-string-allocation ASCII/WKT fast paths.
 */
export class StringView extends BinaryView {
  /** Decodes row `index` as a JS string, or returns `null` if null. */
  get(index: number): string | null {
    const slice = this.bytes(index);
    return slice === null ? null : sharedUtf8Decoder.decode(slice);
  }

  /** Decodes row `index` as a JS string, returning `""` for nulls. */
  getOrEmpty(index: number): string {
    const slice = this.bytes(index);
    if (slice === null || slice.byteLength === 0) return "";
    return sharedUtf8Decoder.decode(slice);
  }
}
