#!/usr/bin/env bun
/**
 * Deterministically converts `benchmarks/results/latest.json` into root `BENCHMARKS.md`.
 *
 * Usage:
 *   bun benchmarks/generate-report.ts           # writes BENCHMARKS.md
 *   bun benchmarks/generate-report.ts --verify  # fails if BENCHMARKS.md differs from JSON source
 */

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { BenchResult, MemorySample } from "./suites/common";

export interface BenchmarkReportJson {
  schemaVersion: number;
  timestamp: string;
  gitSha: string;
  packageVersion: string;
  environment: {
    platform: string;
    cpuModel: string;
    logicalCores: number;
    totalMemGb: number;
    bunVersion: string;
    rustVersion: string;
    nativeBuild: "release" | "debug";
  };
  versions: {
    polars: string;
    nodejsPolars: string;
    pythonPolars: string;
    duckdb: string;
    edgeSpatialWasm: string;
  };
  protocol: {
    warmup: number;
    runs: number;
  };
  parityPassed: boolean;
  results: BenchResult[];
  memoryProfile: MemorySample[];
}

const BENCH_DIR = resolve(import.meta.dir);
const ROOT_DIR = resolve(BENCH_DIR, "..");
const DEFAULT_JSON_PATH = join(BENCH_DIR, "results/latest.json");
const DEFAULT_MD_PATH = join(ROOT_DIR, "BENCHMARKS.md");

function renderTimingTable(entries: BenchResult[]): string[] {
  if (entries.length === 0) {
    return ["_No results recorded for this section._", ""];
  }

  const grouped = new Map<string, BenchResult[]>();
  for (const r of entries) {
    const list = grouped.get(r.benchmark) ?? [];
    list.push(r);
    grouped.set(r.benchmark, list);
  }

  const lines: string[] = [
    "| Benchmark | Engine | Median (ms) | Mean (ms) | Min (ms) | p95 (ms) | Max (ms) | Cold (ms) | Rows | Parity |",
    "| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |",
  ];

  for (const [benchName, group] of grouped) {
    const ref = group.find((e) => e.engine.startsWith("bun-polars")) ?? group[0];
    const sorted = [...group].sort((a, b) => a.medianMs - b.medianMs);

    for (const e of sorted) {
      const strictChecksum = !benchName.startsWith("S3:");
      const rowsMatch = e.rows === ref.rows;
      const relDiff =
        ref.checksum === 0
          ? Math.abs(e.checksum)
          : Math.abs(e.checksum - ref.checksum) / Math.abs(ref.checksum);
      const ok = rowsMatch && (!strictChecksum || relDiff < 1e-4);

      lines.push(
        `| ${benchName} | ${e.engine} | **${e.medianMs.toFixed(1)}** | ${e.meanMs.toFixed(1)} | ${e.minMs.toFixed(1)} | ${e.p95Ms.toFixed(1)} | ${e.maxMs.toFixed(1)} | ${e.coldMs.toFixed(1)} | ${e.rows.toLocaleString("en-US")} | ${ok ? "PASS" : "DIFF"} |`,
      );
    }
  }

  lines.push("");
  return lines;
}

export function renderBenchmarksMarkdown(data: BenchmarkReportJson): string {
  const qRows = data.results.filter((r) => r.benchmark.startsWith("Q"));
  const bExtractRows = data.results.filter(
    (r) => r.benchmark.startsWith("B1:") || r.benchmark.startsWith("B2:"),
  );
  const bDispatchRows = data.results.filter((r) => r.benchmark.startsWith("B3:"));
  const sRows = data.results.filter((r) => r.benchmark.startsWith("S"));
  const wRows = data.results.filter((r) => r.benchmark.startsWith("W"));

  const lines: string[] = [
    "<!-- GENERATED FILE: Do not edit manually. Run `bun run benchmarks:report` from `benchmarks/results/latest.json`. -->",
    "",
    "# Benchmarks (`@cosmkiwi/bun-polars` & `@cosmkiwi/edge-spatial-wasm`)",
    "",
    "Programmatically generated from [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via [`benchmarks/generate-report.ts`](./benchmarks/generate-report.ts).",
    "",
    "## Environment & Methodology",
    "",
    `- **Package Version:** \`@cosmkiwi/bun-polars@${data.packageVersion}\` (commit \`${data.gitSha}\`)`,
    `- **Hardware / OS:** ${data.environment.cpuModel} (${data.environment.logicalCores} logical cores, ${data.environment.totalMemGb} GB RAM) on \`${data.environment.platform}\``,
    `- **Toolchains:** Bun \`${data.environment.bunVersion}\` · Rust \`${data.environment.rustVersion}\` · Native build: \`${data.environment.nativeBuild}\` (\`mimalloc\`)`,
    `- **Engine Versions:** \`bun-polars\` (Rust Polars \`${data.versions.polars}\`) · \`@cosmkiwi/edge-spatial-wasm\` \`${data.versions.edgeSpatialWasm}\` · \`nodejs-polars\` \`${data.versions.nodejsPolars}\` · \`python-polars\` \`${data.versions.pythonPolars}\` · \`duckdb\` \`${data.versions.duckdb}\``,
    `- **Timing Protocol:** ${data.protocol.warmup} warmup runs + ${data.protocol.runs} timed runs per benchmark. \`Median\`, \`Mean\`, \`Min\`, \`p95\`, and \`Max\` are computed strictly from the timed runs; \`Cold\` records the first warmup execution.`,
    `- **Parity Gate:** ${data.parityPassed ? "100% row-count and checksum parity verified across comparable engines." : "Parity mismatches detected."}`,
    "",
    "---",
    "",
    "## 1. Analytical SQL & Parquet (`Q1`–`Q4`)",
    "",
    ...renderTimingTable(qRows),
    "## 2. Host-Language Bulk Columnar Extraction (`B1`–`B2`)",
    "",
    "Compares bulk columnar `TypedArray` / packed binary transfer (single `memcpy`, zero JS row-object materialization) against `nodejs-polars` JS extraction. (`nodejs-polars` throws `Binary is not supported` on WKB `Binary` columns in `B2`.)",
    "",
    ...renderTimingTable(bExtractRows),
    "## 3. Small-Query Dispatch Microbenchmark (`B3`)",
    "",
    "Measures 1,000 tiny 75-row query dispatches. Under Polars 2.x's default streaming engine, per-query streaming pipeline setup adds ~250 µs/query; for latency-sensitive tiny queries, pass `collect({ engine: \"in-memory\" })`.",
    "",
    ...renderTimingTable(bDispatchRows),
    "## 4. Native Geospatial & Network (`S1`–`S3`)",
    "",
    ...renderTimingTable(sRows),
    "## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)",
    "",
    "Executed directly against the single-threaded `wasm32` package (~657 KB raw `.wasm` / ~369 KB packaged npm artifact, zero `SharedArrayBuffer` / COOP-COEP requirement).",
    "",
    ...renderTimingTable(wRows),
    "## 6. Isolated Per-Process Peak Memory Profile",
    "",
    "Each row executes in a **fresh isolated subprocess** so large allocations in one engine never contaminate Peak RSS measurements of subsequent workloads. `Native / Other RSS` is `Peak RSS - JS Heap` (covering Rust/Arrow/mimalloc buffers, runtime libraries, and OS stacks).",
    "",
  ];

  if (data.memoryProfile.length > 0) {
    lines.push(
      "| Workload | Engine | Cold Wall (ms) | Isolated Peak RSS (MB) | JS Heap (MB) | Native / Other RSS (MB) |",
      "| :--- | :--- | ---: | ---: | ---: | ---: |",
    );
    for (const s of data.memoryProfile) {
      lines.push(
        `| ${s.workload} | ${s.engine} | ${s.wallMs.toFixed(1)} | **${s.peakRssMb.toFixed(1)}** | ${s.jsHeapMb.toFixed(1)} | ${s.nativeEstMb.toFixed(1)} |`,
      );
    }
    lines.push("");
  } else {
    lines.push("_No isolated memory samples recorded._", "");
  }

  lines.push(
    "---",
    "",
    "## Reproducing",
    "",
    "```bash",
    "# 1. Generate TPC-H SF1 + WKB spatial/network datasets",
    "uv run --project benchmarks python benchmarks/generate-data.py",
    "",
    "# 2. Build native release binary",
    "cargo build --release -p bun-polars-ffi",
    "",
    "# 3. Run all timing + isolated memory suites and regenerate BENCHMARKS.md",
    "BENCH_RUNS=10 bun benchmarks/run.ts",
    "",
    "# 4. Verify BENCHMARKS.md matches benchmarks/results/latest.json (zero drift)",
    "bun run benchmarks:verify-report",
    "```",
    "",
  );

  return lines.join("\n");
}

if (import.meta.main) {
  const verify = process.argv.includes("--verify");
  if (!existsSync(DEFAULT_JSON_PATH)) {
    console.error(`Missing benchmark JSON at ${DEFAULT_JSON_PATH}`);
    process.exit(1);
  }
  const data = JSON.parse(readFileSync(DEFAULT_JSON_PATH, "utf8")) as BenchmarkReportJson;
  const rendered = renderBenchmarksMarkdown(data);

  if (verify) {
    if (!existsSync(DEFAULT_MD_PATH)) {
      console.error(`Missing ${DEFAULT_MD_PATH}. Run: bun run benchmarks:report`);
      process.exit(1);
    }
    const existing = readFileSync(DEFAULT_MD_PATH, "utf8").replace(/\r\n/g, "\n");
    if (existing !== rendered) {
      console.error(
        `BENCHMARKS.md is out of date with benchmarks/results/latest.json. Run: bun run benchmarks:report`,
      );
      process.exit(1);
    }
    console.log("BENCHMARKS.md matches benchmarks/results/latest.json (OK).");
  } else {
    writeFileSync(DEFAULT_MD_PATH, rendered, "utf8");
    console.log(`Generated ${DEFAULT_MD_PATH} from ${DEFAULT_JSON_PATH}`);
  }
}
