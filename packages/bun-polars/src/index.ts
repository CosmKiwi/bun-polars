import { checkStatus, getNativeLib, readOwnedString } from "./ffi";

export { Column } from "./column";
export { DataFrame } from "./data-frame";
export { NativeHandle } from "./handle";
export { LazyFrame } from "./lazy-frame";
export { NetworkGraph } from "./network";
export { SpatialIndex } from "./spatial";
export type * from "./types";

/** Returns the native `bun-polars-ffi` crate version. */
export function nativeVersion(): string {
  const lib = getNativeLib();
  return readOwnedString((outPtr, outLen) => lib.symbols.bp_version(outPtr, outLen));
}

/** Returns the resolved Rust `polars` version compiled into the native library. */
export function polarsVersion(): string {
  const lib = getNativeLib();
  return readOwnedString((outPtr, outLen) => lib.symbols.bp_polars_version(outPtr, outLen));
}

/** Returns the number of currently live native handles in the Rust registry. */
export function liveHandleCount(): number {
  return Number(getNativeLib().symbols.bp_live_handle_count());
}

/** Runs the native FFI smoke check verifying Polars + spatial-core linkage. */
export function smokeTest(): void {
  const status = getNativeLib().symbols.bp_smoke_test();
  checkStatus(status, "bp_smoke_test");
}
