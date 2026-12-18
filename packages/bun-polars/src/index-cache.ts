import { statSync } from "node:fs";
import { resolve } from "node:path";
import type { NativeHandle } from "./handle.js";

interface CachedEntry<T extends NativeHandle> {
  mtimeMs: number;
  index: T;
}

/**
 * Shared mtime-invalidated Parquet index cache used by `SpatialIndex`, `PointIndex`,
 * and `LineIndex` (`fromParquetCached()` / `clearCache()`).
 *
 * Cached instances are owned by the cache: if a caller disposes a cached instance or
 * the underlying Parquet file's `mtimeMs` changes, the next lookup transparently
 * rebuilds and replaces the entry.
 */
export class ParquetIndexCache<T extends NativeHandle> {
  readonly #entries = new Map<string, CachedEntry<T>>();

  getOrLoad(filePath: string, keyParts: readonly string[], loader: (absPath: string) => T): T {
    const absPath = resolve(filePath);
    const mtimeMs = statSync(absPath).mtimeMs;
    const cacheKey = `${absPath}\0${keyParts.join("\0")}`;

    const existing = this.#entries.get(cacheKey);
    if (existing && existing.mtimeMs === mtimeMs && !existing.index.disposed) {
      return existing.index;
    }
    if (existing) {
      existing.index.dispose();
      this.#entries.delete(cacheKey);
    }

    const index = loader(absPath);
    this.#entries.set(cacheKey, { mtimeMs, index });
    return index;
  }

  clear(): void {
    for (const entry of this.#entries.values()) {
      entry.index.dispose();
    }
    this.#entries.clear();
  }

  get size(): number {
    return this.#entries.size;
  }
}
