import { CString, dlopen, FFIType, ptr, suffix, toArrayBuffer, type Pointer } from "bun:ffi";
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

  const platformPkg = `@cosmkiwi/bun-polars-${process.platform}-${process.arch}`;
  try {
    return Bun.resolveSync(`${platformPkg}/${LIB_FILENAME}`, import.meta.dir);
  } catch {
    // Fall back to local Cargo build outputs during workspace development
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

  throw new Error(
    `Could not locate native library "${LIB_FILENAME}". ` +
      `Tried:\n  - ${platformPkg}\n  - ${candidates.join("\n  - ")}\n` +
      `Install the platform package or build locally with "cargo build --release -p bun-polars-ffi" (or set BUN_POLARS_LIB_PATH).`,
  );
}

const FFI_SYMBOLS = {
  // Healthcheck, error channel & memory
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

  // I/O & construction
  bp_scan_parquet: {
    args: [FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_scan_parquet_files: {
    args: [FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_read_parquet: {
    args: [FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_scan_csv: {
    args: [FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_read_csv: {
    args: [FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_read_ndjson: {
    args: [FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_read_ipc: {
    args: [FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_write_ipc: {
    args: [FFIType.u64, FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_write_parquet: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.i32,
  },
  bp_sink_parquet: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.i32,
  },
  bp_scan_ndjson: {
    args: [FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_sink_csv: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.i32,
  },
  bp_sink_ndjson: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.i32,
  },
  bp_lf_iter_batches_open: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_batch_stream_next: {
    args: [FFIType.u64, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_df_empty: {
    args: [],
    returns: FFIType.u64,
  },
  bp_df_append_typed_col: {
    args: [
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.u8,
      FFIType.ptr,
      FFIType.u64,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
    ],
    returns: FFIType.i32,
  },
  bp_df_append_binary_col: {
    args: [
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.u8,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
    ],
    returns: FFIType.i32,
  },

  // Execution, concat, metadata & inspection
  bp_lf_collect: {
    args: [FFIType.u64, FFIType.u8],
    returns: FFIType.u64,
  },
  bp_lf_explain: {
    args: [FFIType.u64, FFIType.u8, FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_df_lazy: {
    args: [FFIType.u64],
    returns: FFIType.u64,
  },
  bp_df_concat: {
    args: [FFIType.ptr, FFIType.u64, FFIType.u8],
    returns: FFIType.u64,
  },
  bp_lf_concat: {
    args: [FFIType.ptr, FFIType.u64, FFIType.u8],
    returns: FFIType.u64,
  },
  bp_df_height: {
    args: [FFIType.u64, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_df_schema_json: {
    args: [FFIType.u64, FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_lf_schema_json: {
    args: [FFIType.u64, FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_df_slice: {
    args: [FFIType.u64, FFIType.i64, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_df_rows_json: {
    args: [FFIType.u64, FFIType.i64, FFIType.u64, FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },

  // SQL & native scalar helpers
  bp_sql_execute: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_sql_execute_with_opts: {
    args: [
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
    ],
    returns: FFIType.u64,
  },
  bp_df_with_hash64: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_df_with_unix_date: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_df_profile_json: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },

  // Columnar export
  bp_df_col_to_typed_array: {
    args: [
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
    ],
    returns: FFIType.i32,
  },
  bp_df_col_to_binary_buffers: {
    args: [
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
    ],
    returns: FFIType.i32,
  },

  // Spatial & network (Phase 2)
  bp_spatial_index_from_df: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_spatial_index_query_points: {
    args: [
      FFIType.u64,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
    ],
    returns: FFIType.u64,
  },
  bp_spatial_index_query_wkb: {
    args: [
      FFIType.u64,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
    ],
    returns: FFIType.u64,
  },
  bp_spatial_index_nearest_coords: {
    args: [FFIType.u64, FFIType.ptr, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_spatial_index_match_nearest_df: {
    args: [FFIType.u64, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_point_index_from_coords_df: {
    args: [
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
    ],
    returns: FFIType.u64,
  },
  bp_point_index_from_wkb_df: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_point_index_len: {
    args: [FFIType.u64, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_point_index_nearest_coords: {
    args: [FFIType.u64, FFIType.ptr, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_point_index_within_tolerance_coords: {
    args: [FFIType.u64, FFIType.ptr, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_point_index_match_nearest_df: {
    args: [FFIType.u64, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_point_index_within_tolerance_df: {
    args: [FFIType.u64, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_line_index_from_wkb_df: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_line_index_len: {
    args: [FFIType.u64, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_line_index_nearest_coords: {
    args: [FFIType.u64, FFIType.ptr, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_line_index_within_tolerance_coords: {
    args: [FFIType.u64, FFIType.ptr, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_line_index_match_nearest_df: {
    args: [FFIType.u64, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_line_index_within_tolerance_df: {
    args: [FFIType.u64, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_grid_sample_bilinear: {
    args: [
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.u64,
    ],
    returns: FFIType.u64,
  },
  bp_grid_lerp_frames: {
    args: [FFIType.ptr, FFIType.ptr, FFIType.u64, FFIType.f32],
    returns: FFIType.u64,
  },
  bp_grid_isolines: {
    args: [FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_grid_contours: {
    args: [FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_df_geometry_length: {
    args: [
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
    ],
    returns: FFIType.u64,
  },
  bp_df_allocate_lines: {
    args: [FFIType.u64, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_df_clip_to_bounds: {
    args: [
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.f64,
      FFIType.f64,
      FFIType.f64,
      FFIType.f64,
    ],
    returns: FFIType.u64,
  },
  bp_df_geometry_bounds: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_df_simplify: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_df_polygon_centroids: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_df_triangulate_polygons: {
    args: [
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
      FFIType.ptr,
    ],
    returns: FFIType.i32,
  },
  bp_network_from_edges: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_network_from_wkb: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_network_connected_components: {
    args: [FFIType.u64],
    returns: FFIType.u64,
  },
  bp_network_trace: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_network_accumulate_flow: {
    args: [FFIType.u64, FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_network_shortest_path: {
    args: [
      FFIType.u64,
      FFIType.u32,
      FFIType.u32,
      FFIType.u64,
      FFIType.ptr,
      FFIType.u64,
      FFIType.ptr,
      FFIType.ptr,
    ],
    returns: FFIType.i32,
  },
  bp_network_to_csr: {
    args: [FFIType.u64, FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
  bp_network_from_csr: {
    args: [FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_grid_polygon_weights: {
    args: [FFIType.u64, FFIType.ptr, FFIType.u64],
    returns: FFIType.u64,
  },
  bp_read_geoparquet_meta: {
    args: [FFIType.ptr, FFIType.u64, FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
} as const;

type NativeLib = ReturnType<typeof dlopen<typeof FFI_SYMBOLS>>;

let cachedLib: NativeLib | null = null;

export function getNativeLib(): NativeLib {
  if (!cachedLib) {
    const libPath = resolveLibraryPath();
    try {
      cachedLib = dlopen(libPath, FFI_SYMBOLS);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (process.platform === "linux" && /GLIBC_|musl|libc\.musl|not found/i.test(msg)) {
        throw new Error(
          `Failed to load native library "${libPath}": ${msg}\n` +
            `Prebuilt Linux binaries for @cosmkiwi/bun-polars target glibc >= 2.35 (Debian 12 / Ubuntu 22.04+ / oven/bun:1). ` +
            `Alpine/musl and older glibc hosts are not supported by prebuilt binaries — use a glibc container or build from source with "cargo build --release -p bun-polars-ffi" and set BUN_POLARS_LIB_PATH.`,
          { cause: err },
        );
      }
      throw err;
    }
  }
  return cachedLib;
}

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

export function encodeUtf8(value: string): Uint8Array {
  return textEncoder.encode(value);
}

export function encodeJson(value: unknown | undefined): Uint8Array {
  if (value === undefined) {
    return new Uint8Array(0);
  }
  return textEncoder.encode(JSON.stringify(value));
}

export function bufPtr(
  buf: Parameters<typeof ptr>[0] | null | undefined,
): Pointer | null {
  if (!buf || (ArrayBuffer.isView(buf) && buf.byteLength === 0)) {
    return null;
  }
  return ptr(buf);
}

const EMPTY_U8 = new Uint8Array(0);

// Reusable single-call scratch slots (safe because bun:ffi calls are synchronous and
// per-isolate/Worker single-threaded). `readLastError()` uses its own dedicated pair so
// error reporting never clobbers an in-flight call's output slots.
const outPtrScratch = new BigUint64Array(1);
const outLenScratch = new BigUint64Array(1);
const errPtrScratch = new BigUint64Array(1);
const errLenScratch = new BigUint64Array(1);
export const scalarU64Scratch = new BigUint64Array(1);

export function copyAndFreeBytes(outPtrBuf: BigUint64Array, outLenBuf: BigUint64Array): Uint8Array {
  const lib = getNativeLib();
  const rawPtr = outPtrBuf[0];
  const len = Number(outLenBuf[0]);

  if (rawPtr === 0n || len === 0) {
    return EMPTY_U8;
  }

  try {
    return new Uint8Array(toArrayBuffer(rawPtr as unknown as Pointer, 0, len)).slice();
  } finally {
    lib.symbols.bp_free_bytes(rawPtr as unknown as Pointer, len);
  }
}

export function copyAndFreeString(outPtrBuf: BigUint64Array, outLenBuf: BigUint64Array): string {
  const lib = getNativeLib();
  const rawPtr = outPtrBuf[0];
  const len = Number(outLenBuf[0]);

  if (rawPtr === 0n || len === 0) {
    return "";
  }

  try {
    return new CString(rawPtr as unknown as Pointer, 0, len).toString();
  } finally {
    lib.symbols.bp_free_bytes(rawPtr as unknown as Pointer, len);
  }
}

export function readOwnedBytes(
  fn: (outPtr: Pointer, outLen: Pointer) => number,
): Uint8Array {
  outPtrScratch[0] = 0n;
  outLenScratch[0] = 0n;
  const status = fn(ptr(outPtrScratch), ptr(outLenScratch));
  if (status !== 0) {
    throw new Error(readLastError() || `FFI call failed with status ${status}`);
  }

  return copyAndFreeBytes(outPtrScratch, outLenScratch);
}

export function readOwnedString(
  fn: (outPtr: Pointer, outLen: Pointer) => number,
): string {
  outPtrScratch[0] = 0n;
  outLenScratch[0] = 0n;
  const status = fn(ptr(outPtrScratch), ptr(outLenScratch));
  if (status !== 0) {
    throw new Error(readLastError() || `FFI call failed with status ${status}`);
  }

  return copyAndFreeString(outPtrScratch, outLenScratch);
}

export function decodeUtf8(bytes: Uint8Array): string {
  return textDecoder.decode(bytes);
}

/**
 * Returns the underlying `ArrayBuffer` without copying when `bytes` owns the entire
 * buffer starting at offset 0 (the common case for buffers returned by `copyAndFreeBytes`).
 */
export function toOwnedArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  if (bytes.byteOffset === 0 && bytes.byteLength === bytes.buffer.byteLength) {
    return bytes.buffer as ArrayBuffer;
  }
  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
}

export function readLastError(): string {
  const lib = getNativeLib();
  errPtrScratch[0] = 0n;
  errLenScratch[0] = 0n;

  const status = lib.symbols.bp_last_error(ptr(errPtrScratch), ptr(errLenScratch));
  if (status !== 0) {
    return "";
  }

  return copyAndFreeString(errPtrScratch, errLenScratch);
}

export function checkStatus(status: number, context: string): void {
  if (status !== 0) {
    const err = readLastError();
    throw new Error(err ? `${context}: ${err}` : `${context}: FFI status ${status}`);
  }
}

export function checkHandle(handle: bigint, context: string): bigint {
  if (handle === 0n) {
    const err = readLastError();
    throw new Error(err ? `${context}: ${err}` : `${context}: returned null handle`);
  }
  return handle;
}
