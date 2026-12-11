import { resolve } from "node:path";

export const BENCH_DIR = resolve(import.meta.dir, "..");
export const DATA_DIR = resolve(BENCH_DIR, "data");

export interface BenchResult {
  suite: string;
  benchmark: string;
  engine: string;
  medianMs: number;
  minMs: number;
  rssMb: number;
  rows: number;
  checksum: number;
}

export function timeBench<T extends { rows: number; checksum: number }>(
  suite: string,
  benchmark: string,
  engine: string,
  fn: () => T,
  warmup = 1,
  runs = 3,
): BenchResult {
  for (let i = 0; i < warmup; i++) {
    fn();
  }

  const times: number[] = [];
  let last!: T;
  let peakRss = 0;

  for (let i = 0; i < runs; i++) {
    const t0 = Bun.nanoseconds();
    last = fn();
    const dtMs = (Bun.nanoseconds() - t0) / 1e6;
    times.push(dtMs);
    peakRss = Math.max(peakRss, process.memoryUsage().rss / (1024 * 1024));
  }

  times.sort((a, b) => a - b);
  const medianMs = times[Math.floor(times.length / 2)];
  return {
    suite,
    benchmark,
    engine,
    medianMs: Number(medianMs.toFixed(2)),
    minMs: Number(times[0].toFixed(2)),
    rssMb: Number(peakRss.toFixed(1)),
    rows: last.rows,
    checksum: Number(last.checksum.toFixed(4)),
  };
}
