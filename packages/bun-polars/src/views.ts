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
