import { resolve } from "node:path";

export const BENCH_DIR = resolve(import.meta.dir, "..");
export const DATA_DIR = resolve(BENCH_DIR, "data");
export const DEFAULT_RUNS = Number(process.env.BENCH_RUNS ?? 10);
export const DEFAULT_WARMUP = Number(process.env.BENCH_WARMUP ?? 2);

export interface BenchResult {
  suite: string;
  benchmark: string;
  engine: string;
  medianMs: number;
  meanMs: number;
  minMs: number;
  p95Ms: number;
  maxMs: number;
  coldMs: number;
  rssMb: number;
  rows: number;
  checksum: number;
}

export interface MemorySample {
  workload: string;
  engine: string;
  wallMs: number;
  peakRssMb: number;
  jsHeapMb: number;
  nativeEstMb: number;
}

export function percentile(sorted: readonly number[], p: number): number {
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.ceil((p / 100) * sorted.length) - 1);
  return sorted[Math.max(0, idx)];
}

export function timeBench<T extends { rows: number; checksum: number }>(
  suite: string,
  benchmark: string,
  engine: string,
  fn: () => T,
  warmup = DEFAULT_WARMUP,
  runs = DEFAULT_RUNS,
): BenchResult {
  let coldMs = 0;
  let last!: T;
  let peakRss = process.memoryUsage().rss / (1024 * 1024);

  for (let i = 0; i < warmup; i++) {
    const t0 = Bun.nanoseconds();
    last = fn();
    const dtMs = (Bun.nanoseconds() - t0) / 1e6;
    if (i === 0) coldMs = dtMs;
    peakRss = Math.max(peakRss, process.memoryUsage().rss / (1024 * 1024));
  }

  const times: number[] = [];
  for (let i = 0; i < runs; i++) {
    const t0 = Bun.nanoseconds();
    last = fn();
    const dtMs = (Bun.nanoseconds() - t0) / 1e6;
    if (warmup === 0 && i === 0) coldMs = dtMs;
    times.push(dtMs);
    peakRss = Math.max(peakRss, process.memoryUsage().rss / (1024 * 1024));
  }

  times.sort((a, b) => a - b);
  const meanMs = times.reduce((acc, v) => acc + v, 0) / Math.max(1, times.length);
  return {
    suite,
    benchmark,
    engine,
    medianMs: Number(percentile(times, 50).toFixed(2)),
    meanMs: Number(meanMs.toFixed(2)),
    minMs: Number(times[0].toFixed(2)),
    p95Ms: Number(percentile(times, 95).toFixed(2)),
    maxMs: Number(times[times.length - 1].toFixed(2)),
    coldMs: Number(coldMs.toFixed(2)),
    rssMb: Number(peakRss.toFixed(1)),
    rows: last.rows,
    checksum: Number(last.checksum.toFixed(4)),
  };
}
