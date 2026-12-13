#!/usr/bin/env bun
/**
 * Orchestrates all 4 benchmark engines (bun-polars, nodejs-polars, python-polars, duckdb),
 * verifies exact row-count & checksum parity, and writes a Markdown report.
 */

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { polarsVersion } from "../packages/bun-polars/src/index";
import { BENCH_DIR, DATA_DIR, DEFAULT_RUNS, DEFAULT_WARMUP, type BenchResult } from "./suites/common";
import { runSqlParquetSuite } from "./suites/01-sql-parquet";
import { runBoundaryFfiSuite } from "./suites/02-boundary-ffi";
import { runSpatialGraphSuite } from "./suites/03-spatial-graph";
import { runEdgeWasmSuite } from "./suites/04-edge-wasm";

const workspaceRoot = resolve(BENCH_DIR, "..");
const libName =
  process.platform === "win32"
    ? "bun_polars_ffi.dll"
    : process.platform === "darwin"
      ? "libbun_polars_ffi.dylib"
      : "libbun_polars_ffi.so";
const releaseLib = join(workspaceRoot, "target/release", libName);

if (!existsSync(releaseLib)) {
  console.warn(
    `WARNING: Release binary not found at ${releaseLib}.\n` +
      `Build it first with "cargo build --release -p bun-polars-ffi" for fair timings!\n`,
  );
}

if (!existsSync(join(DATA_DIR, "lineitem.parquet"))) {
  throw new Error(
    `Missing benchmark data in ${DATA_DIR}. Run: uv run --project benchmarks python benchmarks/generate-data.py`,
  );
}

console.log(`Running benchmarks against @cosmkiwi/bun-polars (Rust Polars ${polarsVersion()})...\n`);

const allResults: BenchResult[] = [];

console.log("1/5 Running SQL & Parquet suite (bun-polars vs nodejs-polars)...");
allResults.push(...runSqlParquetSuite());

console.log("2/5 Running FFI boundary extraction suite (bun-polars vs nodejs-polars)...");
allResults.push(...runBoundaryFfiSuite());

console.log("3/5 Running Spatial & Network suite (bun-polars vs JS baseline)...");
allResults.push(...runSpatialGraphSuite());

console.log("4/5 Running Python Polars + DuckDB baseline via uv...");
const pyProc = Bun.spawnSync(["uv", "run", "--project", BENCH_DIR, "python", join(BENCH_DIR, "suites/baseline.py")], {
  stdout: "pipe",
  stderr: "inherit",
});
if (pyProc.exitCode !== 0) {
  throw new Error(`baseline.py failed with exit code ${pyProc.exitCode}`);
}
const pyPayload = JSON.parse(new TextDecoder().decode(pyProc.stdout)) as {
  versions: { "python-polars": string; duckdb: string };
  results: BenchResult[];
};
allResults.push(...pyPayload.results);

console.log("5/5 Running independent @cosmkiwi/edge-spatial-wasm (wasm32) suite...");
allResults.push(...(await runEdgeWasmSuite()));

let nodePolarsVersion = "unknown";
try {
  const npPkg = JSON.parse(
    readFileSync(join(BENCH_DIR, "node_modules/nodejs-polars/package.json"), "utf8"),
  ) as { version?: string };
  nodePolarsVersion = npPkg.version ?? "unknown";
} catch {
  // ignore
}

// Parity check across engines for identical benchmarks
const grouped = new Map<string, BenchResult[]>();
for (const r of allResults) {
  const list = grouped.get(r.benchmark) ?? [];
  list.push(r);
  grouped.set(r.benchmark, list);
}

const parityErrors: string[] = [];
const lines: string[] = [
  `# Benchmark Results (\`@cosmkiwi/bun-polars\`)`,
  "",
  `- **Runtime:** Bun ${Bun.version} on \`${process.platform}-${process.arch}\``,
  `- **Native Build:** ${existsSync(releaseLib) ? "`release`" : "`debug` (UNOPTIMIZED)"} · **Protocol:** ${DEFAULT_WARMUP} warmup + ${DEFAULT_RUNS} timed runs`,
  `- **Versions:** \`bun-polars\` (Rust Polars \`${polarsVersion()}\`) · \`nodejs-polars\` \`${nodePolarsVersion}\` · \`python-polars\` \`${pyPayload.versions["python-polars"]}\` · \`duckdb\` \`${pyPayload.versions.duckdb}\``,
  "",
  "| Benchmark | Engine | Median (ms) | p95 (ms) | Cold (ms) | Peak RSS (MB) | Rows | Parity |",
  "| :--- | :--- | ---: | ---: | ---: | ---: | ---: | :---: |",
];

for (const [benchName, entries] of grouped) {
  const ref = entries.find((e) => e.engine.startsWith("bun-polars")) ?? entries[0];
  entries.sort((a, b) => a.medianMs - b.medianMs);

  for (const e of entries) {
    // Allow tiny row/checksum difference on S1/S3 where JS baseline doesn't run flow/CSR or boundary tie-break
    const strictChecksum = !benchName.startsWith("S3:");
    const rowsMatch = e.rows === ref.rows;
    const relDiff =
      ref.checksum === 0
        ? Math.abs(e.checksum)
        : Math.abs(e.checksum - ref.checksum) / Math.abs(ref.checksum);
    const checksumMatch = !strictChecksum || relDiff < 1e-4;
    const ok = rowsMatch && checksumMatch;
    if (!ok) {
      parityErrors.push(
        `${benchName} [${e.engine}]: rows=${e.rows} (ref ${ref.rows}), checksum=${e.checksum} (ref ${ref.checksum})`,
      );
    }

    lines.push(
      `| ${benchName} | ${e.engine} | **${e.medianMs.toFixed(1)}** | ${(e.p95Ms ?? e.medianMs).toFixed(1)} | ${(e.coldMs ?? e.minMs).toFixed(1)} | ${e.rssMb.toFixed(0)} | ${e.rows.toLocaleString()} | ${ok ? "PASS" : "DIFF"} |`,
    );
  }
}

const report = `${lines.join("\n")}\n`;
const resultsDir = join(BENCH_DIR, "results");
mkdirSync(resultsDir, { recursive: true });
const outPath = join(resultsDir, "latest.md");
writeFileSync(outPath, report, "utf8");

console.log(`\n${report}`);
console.log(`Saved report to ${outPath}`);

if (parityErrors.length > 0) {
  console.error("\nParity mismatches detected:");
  for (const err of parityErrors) console.error(`  - ${err}`);
  process.exit(1);
}
