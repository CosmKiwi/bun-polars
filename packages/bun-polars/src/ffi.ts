import { dlopen, FFIType, ptr, suffix, toArrayBuffer, type Pointer } from "bun:ffi";
import { existsSync } from "node:fs";
import { resolve } from "node:path";

const LIB_BASENAME = process.platform === "win32" ? "bun_polars_ffi" : "libbun_polars_ffi";
const LIB_FILENAME = `${LIB_BASENAME}.${suffix}`;

export function resolveLibraryPath(): string {
  const envPath = process.env.BUN_POLARS_LIB_PATH;
  if (envPath) {
    if (!existsSync(envPath)) {
      throw new Error(`BUN_POLARS_LIB_PATH points to a missing file: ${envPath}`);
    }
    return envPath;
  }

  const workspaceRoot = resolve(import.meta.dir, "../../..");
  const candidates = [
    resolve(workspaceRoot, "target/release", LIB_FILENAME),
    resolve(workspaceRoot, "target/debug", LIB_FILENAME),
  ];

  for (const candidate of candidates) {
    if (existsSync(candidate)) {
      return candidate;
    }
  }

  const platformPkg = `@cosmkiwi/bun-polars-${process.platform}-${process.arch}`;
  try {
    return Bun.resolveSync(`${platformPkg}/${LIB_FILENAME}`, import.meta.dir);
  } catch {
    throw new Error(
      `Could not locate native library "${LIB_FILENAME}". ` +
        `Tried:\n  - ${candidates.join("\n  - ")}\n  - ${platformPkg}\n` +
        `Build it with "cargo build --release -p bun-polars-ffi" or set BUN_POLARS_LIB_PATH.`,
    );
  }
}

const FFI_SYMBOLS = {
  bp_version: {
    args: [FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_polars_version: {
    args: [FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_last_error: {
    args: [FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_free_bytes: {
    args: [FFIType.ptr, FFIType.u64],
    returns: FFIType.void,
  },
  bp_dispose_handle: {
    args: [FFIType.u64],
    returns: FFIType.i32,
  },
  bp_live_handle_count: {
    args: [],
    returns: FFIType.u64,
  },
  bp_smoke_test: {
    args: [],
    returns: FFIType.i32,
  },
} as const;

type NativeLib = ReturnType<typeof dlopen<typeof FFI_SYMBOLS>>;

let cachedLib: NativeLib | null = null;

export function getNativeLib(): NativeLib {
  if (!cachedLib) {
    const libPath = resolveLibraryPath();
    cachedLib = dlopen(libPath, FFI_SYMBOLS);
  }
  return cachedLib;
}

const textDecoder = new TextDecoder();

/**
 * Invokes an FFI function that writes an owned `(ptr, len)` byte buffer into
 * out-parameters, copies the bytes into JS memory, and frees the Rust buffer.
 */
export function readOwnedBytes(
  fn: (outPtr: Pointer, outLen: Pointer) => number,
): Uint8Array {
  const lib = getNativeLib();
  const outPtrBuf = new BigUint64Array(1);
  const outLenBuf = new BigUint64Array(1);

  const status = fn(ptr(outPtrBuf), ptr(outLenBuf));
  if (status !== 0) {
    throw new Error(readLastError() || `FFI call failed with status ${status}`);
  }

  const rawPtr = Number(outPtrBuf[0]);
  const len = Number(outLenBuf[0]);

  if (rawPtr === 0 || len === 0) {
    return new Uint8Array(0);
  }

  try {
    return new Uint8Array(toArrayBuffer(rawPtr as Pointer, 0, len)).slice();
  } finally {
    lib.symbols.bp_free_bytes(rawPtr as Pointer, BigInt(len));
  }
}

export function readOwnedString(
  fn: (outPtr: Pointer, outLen: Pointer) => number,
): string {
  return textDecoder.decode(readOwnedBytes(fn));
}

export function readLastError(): string {
  const lib = getNativeLib();
  const outPtrBuf = new BigUint64Array(1);
  const outLenBuf = new BigUint64Array(1);

  const status = lib.symbols.bp_last_error(ptr(outPtrBuf), ptr(outLenBuf));
  if (status !== 0) {
    return "";
  }

  const rawPtr = Number(outPtrBuf[0]);
  const len = Number(outLenBuf[0]);
  if (rawPtr === 0 || len === 0) {
    return "";
  }

  try {
    return textDecoder.decode(new Uint8Array(toArrayBuffer(rawPtr as Pointer, 0, len)));
  } finally {
    lib.symbols.bp_free_bytes(rawPtr as Pointer, BigInt(len));
  }
}

export function checkStatus(status: number, context: string): void {
  if (status !== 0) {
    const err = readLastError();
    throw new Error(err ? `${context}: ${err}` : `${context}: FFI status ${status}`);
  }
}
