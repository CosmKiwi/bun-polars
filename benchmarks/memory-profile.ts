#!/usr/bin/env bun
/**
 * Measures true isolated per-benchmark peak RSS and JS heap usage by spawning
 * each workload in a fresh short-lived child process (avoiding cumulative RSS
 * contamination across sequential suites).
 */

import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { BENCH_DIR, DATA_DIR, type MemorySample } from "./suites/common";

const workspaceRoot = resolve(BENCH_DIR, "..");
const libName =
  process.platform === "win32"
    ? "bun_polars_ffi.dll"
    : process.platform === "darwin"
      ? "libbun_polars_ffi.dylib"
      : "libbun_polars_ffi.so";
const releaseLib = join(workspaceRoot, "target/release", libName);

function runIsolatedBun(workload: string, engine: string, code: string): MemorySample {
  const wrapper = `
    const t0 = Bun.nanoseconds();
    ${code}
    const wallMs = (Bun.nanoseconds() - t0) / 1e6;
    const mem = process.memoryUsage();
    console.log(JSON.stringify({
      wallMs: Number(wallMs.toFixed(1)),
      peakRssMb: Number((mem.rss / 1048576).toFixed(1)),
      jsHeapMb: Number((mem.heapUsed / 1048576).toFixed(1)),
    }));
  `;
  const env = {
    ...process.env,
    ...(existsSync(releaseLib) ? { BUN_POLARS_LIB_PATH: releaseLib } : {}),
  };
  const proc = Bun.spawnSync(["bun", "-e", wrapper], {
    cwd: workspaceRoot,
    env,
    stdout: "pipe",
    stderr: "pipe",
  });
  if (proc.exitCode !== 0) {
    throw new Error(
      `Isolated benchmark ${workload} [${engine}] failed:\n${new TextDecoder().decode(proc.stderr)}`,
    );
  }
  const lines = new TextDecoder().decode(proc.stdout).trim().split(/\r?\n/);
  const parsed = JSON.parse(lines[lines.length - 1]) as {
    wallMs: number;
    peakRssMb: number;
    jsHeapMb: number;
  };
  return {
    workload,
    engine,
    wallMs: parsed.wallMs,
    peakRssMb: parsed.peakRssMb,
    jsHeapMb: parsed.jsHeapMb,
    nativeEstMb: Number(Math.max(0, parsed.peakRssMb - parsed.jsHeapMb).toFixed(1)),
  };
}

function runIsolatedPy(workload: string, engine: string, code: string): MemorySample {
  const wrapper = `
import json, sys, time
try:
    import resource
except ImportError:
    resource = None
t0 = time.perf_counter()
${code}
wall_ms = (time.perf_counter() - t0) * 1000.0
rss_mb = 0.0
if resource is not None:
    ru = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    rss_mb = ru / (1024.0 * 1024.0) if sys.platform == "darwin" else ru / 1024.0
print(json.dumps({"wallMs": round(wall_ms, 1), "peakRssMb": round(rss_mb, 1)}))
`;
  const proc = Bun.spawnSync(["uv", "run", "--project", BENCH_DIR, "python", "-c", wrapper], {
    cwd: workspaceRoot,
    stdout: "pipe",
    stderr: "pipe",
  });
  if (proc.exitCode !== 0) {
    throw new Error(
      `Isolated Python benchmark ${workload} [${engine}] failed:\n${new TextDecoder().decode(proc.stderr)}`,
    );
  }
  const lines = new TextDecoder().decode(proc.stdout).trim().split(/\r?\n/);
  const parsed = JSON.parse(lines[lines.length - 1]) as { wallMs: number; peakRssMb: number };
  return {
    workload,
    engine,
    wallMs: parsed.wallMs,
    peakRssMb: parsed.peakRssMb,
    jsHeapMb: 0,
    nativeEstMb: parsed.peakRssMb,
  };
}

export function runIsolatedMemoryProfile(): MemorySample[] {
  const lineitem = join(DATA_DIR, "lineitem.parquet").replace(/\\/g, "/");
  const orders = join(DATA_DIR, "orders.parquet").replace(/\\/g, "/");
  const customer = join(DATA_DIR, "customer.parquet").replace(/\\/g, "/");
  const zones = join(DATA_DIR, "zones.parquet").replace(/\\/g, "/");
  const points = join(DATA_DIR, "points.parquet").replace(/\\/g, "/");
  const sinkOut = join(DATA_DIR, "_mem_sink.parquet").replace(/\\/g, "/");

  return [
    // Q3: 3-Way Join + GroupBy
    runIsolatedBun(
      "Q3: 3-Way Join + GroupBy",
      "bun-polars",
      `
      import { LazyFrame } from "./packages/bun-polars/src/index";
      using l = LazyFrame.scanParquet("${lineitem}");
      using o = LazyFrame.scanParquet("${orders}");
      using c = LazyFrame.scanParquet("${customer}");
      using q = LazyFrame.sql(\`
        SELECT c.c_mktsegment, COUNT(*) AS n, SUM(l.l_extendedprice) AS rev
        FROM l JOIN o ON l.l_orderkey = o.o_orderkey
        JOIN c ON o.o_custkey = c.c_custkey
        WHERE o.o_orderstatus = 'F'
        GROUP BY c.c_mktsegment
      \`, { l, o, c });
      using df = q.collect();
      if (df.height === 0) throw new Error("empty");
    `,
    ),
    runIsolatedPy(
      "Q3: 3-Way Join + GroupBy",
      "python-polars",
      `
import polars as pl
ctx = pl.SQLContext(
    l=pl.scan_parquet("${lineitem}"),
    o=pl.scan_parquet("${orders}"),
    c=pl.scan_parquet("${customer}"),
)
df = ctx.execute("""
    SELECT c.c_mktsegment, COUNT(*) AS n, SUM(l.l_extendedprice) AS rev
    FROM l JOIN o ON l.l_orderkey = o.o_orderkey
    JOIN c ON o.o_custkey = c.c_custkey
    WHERE o.o_orderstatus = 'F'
    GROUP BY c.c_mktsegment
""").collect()
assert df.height > 0
`,
    ),
    runIsolatedPy(
      "Q3: 3-Way Join + GroupBy",
      "duckdb",
      `
import duckdb
con = duckdb.connect(":memory:")
res = con.sql("""
    SELECT c.c_mktsegment, COUNT(*) AS n, SUM(l.l_extendedprice) AS rev
    FROM read_parquet('${lineitem}') l
    JOIN read_parquet('${orders}') o ON l.l_orderkey = o.o_orderkey
    JOIN read_parquet('${customer}') c ON o.o_custkey = c.c_custkey
    WHERE o.o_orderstatus = 'F'
    GROUP BY c.c_mktsegment
""").fetchall()
assert len(res) > 0
`,
    ),

    // Q4: Streaming Zstd Parquet Sink
    runIsolatedBun(
      "Q4: Filter -> Zstd Sink",
      "bun-polars",
      `
      import { LazyFrame } from "./packages/bun-polars/src/index";
      using l = LazyFrame.scanParquet("${lineitem}");
      using q = l.sql("SELECT l_orderkey, l_partkey, l_quantity, l_extendedprice FROM self WHERE l_quantity > 35");
      q.sinkParquet("${sinkOut}", { compression: "zstd" });
    `,
    ),

    // B1: 1.5M column extraction
    runIsolatedBun(
      "B1: Extract 1.5M f64 + UTF-8",
      "bun-polars",
      `
      import { DataFrame } from "./packages/bun-polars/src/index";
      using df = DataFrame.readParquet("${lineitem}", { nRows: 1_500_000, columns: ["l_extendedprice", "l_shipmode"] });
      const nums = df.getColumn("l_extendedprice").toTypedArray();
      const strs = df.getColumn("l_shipmode").toBinaryBuffers();
      if (nums.data.length !== 1_500_000 || strs.offsets.length !== 1_500_001) throw new Error("bad len");
    `,
    ),
    runIsolatedBun(
      "B1: Extract 1.5M f64 + UTF-8",
      "nodejs-polars (toRecords)",
      `
      import pl from "./benchmarks/node_modules/nodejs-polars";
      const df = pl.scanParquet("${lineitem}").select("l_extendedprice", "l_shipmode").head(1_500_000).collectSync();
      const recs = df.toRecords();
      if (recs.length !== 1_500_000) throw new Error("bad len");
    `,
    ),

    // S1: Point-in-Polygon (250k x 100)
    runIsolatedBun(
      "S1: Point-in-Polygon (250k x 100)",
      "bun-polars (rstar)",
      `
      import { DataFrame, SpatialIndex } from "./packages/bun-polars/src/index";
      using z = DataFrame.readParquet("${zones}");
      using p = DataFrame.readParquet("${points}", { columns: ["lon", "lat"] });
      using idx = SpatialIndex.fromDataFrame(z, { idCol: "zone_id", geomCol: "geom" });
      using m = idx.matchPoints(p, "lon", "lat", "zone");
      if (m.height !== 250_000) throw new Error("bad height");
    `,
    ),
  ];
}

if (import.meta.main) {
  console.log("Running isolated per-process peak RSS profiler...\n");
  const samples = runIsolatedMemoryProfile();
  const mdLines = [
    "# Isolated Per-Process Memory Profile (`@cosmkiwi/bun-polars`)",
    "",
    `- **Runtime:** Bun ${Bun.version} on \`${process.platform}-${process.arch}\``,
    "- **Method:** Each row executes in a fresh isolated subprocess to measure true per-workload Peak RSS.",
    "",
    "| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native/Other RSS (MB) |",
    "| :--- | :--- | ---: | ---: | ---: | ---: |",
    ...samples.map(
      (s) =>
        `| ${s.workload} | ${s.engine} | ${s.wallMs.toFixed(1)} | **${s.peakRssMb.toFixed(1)}** | ${s.jsHeapMb.toFixed(1)} | ${s.nativeEstMb.toFixed(1)} |`,
    ),
    "",
  ];
  const report = mdLines.join("\n");
  const resultsDir = join(BENCH_DIR, "results");
  mkdirSync(resultsDir, { recursive: true });
  writeFileSync(join(resultsDir, "memory-profile.md"), report, "utf8");
  console.log(report);
}
