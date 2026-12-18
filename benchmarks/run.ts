#!/usr/bin/env bun
/**
 * Orchestrates all benchmark suites (bun-polars, nodejs-polars, python-polars, duckdb,
 * edge-spatial-wasm, and isolated per-process memory profiling), verifies exact row-count
 * & checksum parity, writes `benchmarks/results/latest.json`, and generates `BENCHMARKS.md`.
 */

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { cpus, totalmem } from "node:os";
import { join, resolve } from "node:path";
import { nativeVersion, polarsVersion } from "../packages/bun-polars/src/index";
import { BENCH_DIR, DATA_DIR, DEFAULT_RUNS, DEFAULT_WARMUP, type BenchResult } from "./suites/common";
import { runSqlParquetSuite } from "./suites/01-sql-parquet";
import { runBoundaryFfiSuite } from "./suites/02-boundary-ffi";
import { runSpatialGraphSuite } from "./suites/03-spatial-graph";
import { runEdgeWasmSuite } from "./suites/04-edge-wasm";
import { runValidateProfileSuite } from "./suites/05-validate-profile";
import { runIsolatedMemoryProfile } from "./memory-profile";
import {
  injectReadmeSummary,
  renderBenchmarksMarkdown,
  type BenchmarkReportJson,
} from "./generate-report";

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

function runCmdText(cmd: string[]): string {
  try {
    const proc = Bun.spawnSync(cmd, { cwd: workspaceRoot, stdout: "pipe", stderr: "pipe" });
    if (proc.exitCode === 0) {
      return new TextDecoder().decode(proc.stdout).trim();
    }
  } catch {
    // ignore
  }
  return "unknown";
}

function readPkgVersion(pkgJsonPath: string): string {
  try {
    const pkg = JSON.parse(readFileSync(pkgJsonPath, "utf8")) as { version?: string };
    return pkg.version ?? "unknown";
  } catch {
    return "unknown";
  }
}

console.log(`Running benchmarks against @cosmkiwi/bun-polars (Rust Polars ${polarsVersion()})...\n`);

const allResults: BenchResult[] = [];

console.log("1/7 Running SQL & Parquet suite (bun-polars vs nodejs-polars)...");
allResults.push(...runSqlParquetSuite());

console.log("2/7 Running FFI boundary extraction suite (bun-polars vs nodejs-polars)...");
allResults.push(...runBoundaryFfiSuite());

console.log("3/7 Running Spatial & Network suite (bun-polars vs JS baseline)...");
allResults.push(...runSpatialGraphSuite());

console.log("4/7 Running Python Polars + DuckDB baseline via uv...");
const pyProc = Bun.spawnSync(
  ["uv", "run", "--project", BENCH_DIR, "python", join(BENCH_DIR, "suites/baseline.py")],
  { stdout: "pipe", stderr: "inherit" },
);
if (pyProc.exitCode !== 0) {
  throw new Error(`baseline.py failed with exit code ${pyProc.exitCode}`);
}
const pyPayload = JSON.parse(new TextDecoder().decode(pyProc.stdout)) as {
  versions: { "python-polars": string; duckdb: string };
  results: BenchResult[];
};
allResults.push(...pyPayload.results);

console.log("5/7 Running independent @cosmkiwi/edge-spatial-wasm (wasm32) suite...");
allResults.push(...(await runEdgeWasmSuite()));

console.log("6/7 Running Data Validation & Profiling suite (6M lineitem)...");
allResults.push(...runValidateProfileSuite());

console.log("7/7 Running isolated per-process memory profiler...");
const memoryProfile = runIsolatedMemoryProfile();

// Parity check across engines for identical benchmarks
const grouped = new Map<string, BenchResult[]>();
for (const r of allResults) {
  const list = grouped.get(r.benchmark) ?? [];
  list.push(r);
  grouped.set(r.benchmark, list);
}

const parityErrors: string[] = [];
for (const [benchName, entries] of grouped) {
  const ref = entries.find((e) => e.engine.startsWith("bun-polars")) ?? entries[0];
  for (const e of entries) {
    const strictChecksum = !benchName.startsWith("S3:");
    const rowsMatch = e.rows === ref.rows;
    const relDiff =
      ref.checksum === 0
        ? Math.abs(e.checksum)
        : Math.abs(e.checksum - ref.checksum) / Math.abs(ref.checksum);
    if (!rowsMatch || (strictChecksum && relDiff >= 1e-4)) {
      parityErrors.push(
        `${benchName} [${e.engine}]: rows=${e.rows} (ref ${ref.rows}), checksum=${e.checksum} (ref ${ref.checksum})`,
      );
    }
  }
}

const cpuList = cpus();
const detectedSha = process.env.BENCH_GIT_SHA ?? runCmdText(["git", "rev-parse", "--short", "HEAD"]);
const reportJson: BenchmarkReportJson = {
  schemaVersion: 1,
  timestamp: new Date().toISOString(),
  gitSha: detectedSha,
  packageVersion: nativeVersion(),
  environment: {
    platform: `${process.platform}-${process.arch}`,
    cpuModel: cpuList[0]?.model?.trim() ?? "unknown",
    logicalCores: cpuList.length,
    totalMemGb: Math.round(totalmem() / 1024 ** 3),
    bunVersion: Bun.version,
    rustVersion: runCmdText(["rustc", "--version"]).replace(/^rustc\s+/, ""),
    nativeBuild: existsSync(releaseLib) ? "release" : "debug",
  },
  versions: {
    polars: polarsVersion(),
    nodejsPolars: readPkgVersion(join(BENCH_DIR, "node_modules/nodejs-polars/package.json")),
    pythonPolars: pyPayload.versions["python-polars"],
    duckdb: pyPayload.versions.duckdb,
    edgeSpatialWasm: readPkgVersion(
      join(BENCH_DIR, "node_modules/@cosmkiwi/edge-spatial-wasm/package.json"),
    ),
  },
  protocol: {
    warmup: DEFAULT_WARMUP,
    runs: DEFAULT_RUNS,
  },
  parityPassed: parityErrors.length === 0,
  results: allResults,
  memoryProfile,
};

const resultsDir = join(BENCH_DIR, "results");
mkdirSync(resultsDir, { recursive: true });
const jsonOutPath = join(resultsDir, "latest.json");
writeFileSync(jsonOutPath, `${JSON.stringify(reportJson, null, 2)}\n`, "utf8");

const markdown = renderBenchmarksMarkdown(reportJson);
const rootBenchMd = join(workspaceRoot, "BENCHMARKS.md");
writeFileSync(rootBenchMd, markdown, "utf8");

const rootReadme = join(workspaceRoot, "README.md");
if (existsSync(rootReadme)) {
  const updatedReadme = injectReadmeSummary(
    readFileSync(rootReadme, "utf8").replace(/\r\n/g, "\n"),
    reportJson,
  );
  writeFileSync(rootReadme, updatedReadme, "utf8");
}

console.log(`\n${markdown}`);
console.log(`Saved JSON baseline to ${jsonOutPath}, regenerated ${rootBenchMd}, and synced ${rootReadme}`);

if (parityErrors.length > 0) {
  console.error("\nParity mismatches detected:");
  for (const err of parityErrors) console.error(`  - ${err}`);
  process.exit(1);
}
