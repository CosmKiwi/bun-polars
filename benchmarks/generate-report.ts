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
const DEFAULT_README_PATH = join(ROOT_DIR, "README.md");
const README_START_MARKER = "<!-- BENCHMARKS:START -->";
const README_END_MARKER = "<!-- BENCHMARKS:END -->";

function findResult(
  results: readonly BenchResult[],
  benchPrefix: string,
  enginePrefix: string,
): BenchResult | undefined {
  return results.find(
    (r) => r.benchmark.startsWith(benchPrefix) && r.engine.startsWith(enginePrefix),
  );
}

function findMem(
  samples: readonly MemorySample[],
  workloadPrefix: string,
  enginePrefix: string,
): MemorySample | undefined {
  return samples.find(
    (s) => s.workload.startsWith(workloadPrefix) && s.engine.startsWith(enginePrefix),
  );
}

function fmtCell(r?: BenchResult, mem?: MemorySample, bold = false, tag?: string): string {
  if (!r) return "—";
  const med = bold ? `**${r.medianMs.toFixed(1)} ms**` : `${r.medianMs.toFixed(1)} ms`;
  const parts: string[] = [med];
  if (tag) parts.push(`(${tag})`);
  if (mem) parts.push(`· ${mem.peakRssMb.toFixed(0)} MB isolated peak RSS`);
  return parts.join(" ");
}

export function renderPivotedSummary(data: BenchmarkReportJson): string[] {
  const { results, memoryProfile } = data;
  const rows: [string, string, string, string, string][] = [
    [
      "**Q1: Scan + Filter + Agg (6M lineitem)**",
      fmtCell(findResult(results, "Q1:", "bun-polars"), undefined, true),
      fmtCell(findResult(results, "Q1:", "nodejs-polars")),
      fmtCell(findResult(results, "Q1:", "python-polars")),
      fmtCell(findResult(results, "Q1:", "duckdb")),
    ],
    [
      "**Q2: High-Card GroupBy (200k keys)**",
      fmtCell(findResult(results, "Q2:", "bun-polars"), undefined, true),
      fmtCell(findResult(results, "Q2:", "nodejs-polars")),
      fmtCell(findResult(results, "Q2:", "python-polars")),
      fmtCell(findResult(results, "Q2:", "duckdb")),
    ],
    [
      "**Q3: 3-Way Join + GroupBy (TPC-H)**",
      fmtCell(
        findResult(results, "Q3:", "bun-polars"),
        findMem(memoryProfile, "Q3:", "bun-polars"),
        true,
      ),
      fmtCell(findResult(results, "Q3:", "nodejs-polars")),
      fmtCell(
        findResult(results, "Q3:", "python-polars"),
        findMem(memoryProfile, "Q3:", "python-polars"),
      ),
      fmtCell(findResult(results, "Q3:", "duckdb"), findMem(memoryProfile, "Q3:", "duckdb")),
    ],
    [
      "**Q4: Filter → Zstd Parquet Sink (1.7M)**",
      fmtCell(
        findResult(results, "Q4:", "bun-polars"),
        findMem(memoryProfile, "Q4:", "bun-polars"),
        true,
      ),
      fmtCell(findResult(results, "Q4:", "nodejs-polars")),
      fmtCell(findResult(results, "Q4:", "python-polars")),
      fmtCell(findResult(results, "Q4:", "duckdb")),
    ],
    [
      "**B1: Extract 1.5M `f64` + UTF-8 to JS**",
      fmtCell(
        findResult(results, "B1:", "bun-polars"),
        findMem(memoryProfile, "B1:", "bun-polars"),
        true,
      ),
      (() => {
        const arr = findResult(results, "B1:", "nodejs-polars (toArray)");
        const rec = findResult(results, "B1:", "nodejs-polars (toRecords)");
        const recMem = findMem(memoryProfile, "B1:", "nodejs-polars");
        if (!arr && !rec) return "—";
        const parts: string[] = [];
        if (arr) parts.push(`${arr.medianMs.toFixed(1)} ms (\`toArray\`)`);
        if (rec) {
          parts.push(
            `${rec.medianMs.toFixed(1)} ms (\`toRecords\`${recMem ? `, ${recMem.peakRssMb.toFixed(0)} MB isolated peak RSS` : ""})`,
          );
        }
        return parts.join(" / ");
      })(),
      "—",
      "—",
    ],
    [
      "**B2: Extract 250k `f64` + WKB Binary**",
      fmtCell(findResult(results, "B2:", "bun-polars"), undefined, true),
      "Unsupported",
      "—",
      "—",
    ],
    [
      "**S1: Point-in-Polygon (250k × 100)**",
      fmtCell(
        findResult(results, "S1:", "bun-polars"),
        findMem(memoryProfile, "S1:", "bun-polars"),
        true,
        "`rstar`",
      ),
      fmtCell(findResult(results, "S1:", "JS baseline"), undefined, false, "JS ray-cast"),
      "—",
      fmtCell(findResult(results, "S1:", "duckdb-spatial"), undefined, false, "`spatial`"),
    ],
    [
      "**S2: Line-to-Polygon Clip (50k × 100)**",
      fmtCell(findResult(results, "S2:", "bun-polars"), undefined, true, "`geo`"),
      "—",
      "—",
      "—",
    ],
    [
      "**S3: Network Trace + Flow + CSR (100k)**",
      fmtCell(findResult(results, "S3:", "bun-polars"), undefined, true, "`CSR`"),
      fmtCell(findResult(results, "S3:", "JS baseline"), undefined, false, "JS BFS only"),
      "—",
      "—",
    ],
  ];

  const s4 = findResult(results, "S4:", "bun-polars");
  if (s4) {
    rows.push([
      "**S4: LineIndex Snap (50k × 50k lines)**",
      fmtCell(s4, undefined, true, "`rstar`"),
      "—",
      "—",
      "—",
    ]);
  }
  const v1 = findResult(results, "V1:", "bun-polars");
  if (v1) {
    rows.push([
      "**V1: Validate 6M lineitem (5 cols)**",
      fmtCell(v1, undefined, true),
      "—",
      "—",
      "—",
    ]);
  }

  const w1 = findResult(results, "W1:", "edge-spatial-wasm");
  const w2 = findResult(results, "W2:", "edge-spatial-wasm");
  const w3 = findResult(results, "W3:", "edge-spatial-wasm");
  const w4 = findResult(results, "W4:", "edge-spatial-wasm");

  const lines: string[] = [
    `Measured on \`${data.environment.platform}\` (${data.environment.cpuModel}, ${data.environment.logicalCores} threads, Bun \`${data.environment.bunVersion}\`, \`${data.environment.nativeBuild}\` with \`mimalloc\`, ${data.protocol.warmup} warmup + ${data.protocol.runs} timed runs, commit \`${data.gitSha}\`):`,
    "",
    `- **Versions:** \`@cosmkiwi/bun-polars@${data.packageVersion}\` (Rust Polars \`${data.versions.polars}\`) · \`@cosmkiwi/edge-spatial-wasm\` \`${data.versions.edgeSpatialWasm}\` · \`nodejs-polars\` \`${data.versions.nodejsPolars}\` · \`python-polars\` \`${data.versions.pythonPolars}\` · \`duckdb\` \`${data.versions.duckdb}\``,
    "",
    "| Benchmark | `@cosmkiwi/bun-polars` | `nodejs-polars` / JS | Python Polars | DuckDB |",
    "| :--- | ---: | ---: | ---: | ---: |",
    ...rows.map((r) => `| ${r[0]} | ${r[1]} | ${r[2]} | ${r[3]} | ${r[4]} |`),
    "",
    "_Note: Memory figures above are isolated per-process peak RSS (whole MB). `—` indicates no comparable benchmark was run for that engine. On `S3`, `JS BFS only` performs unweighted reachability whereas `bun-polars` builds the graph, traces via Dijkstra, accumulates flow, and serializes a 1.7 MB `.graph.bin` CSR buffer._",
    "",
  ];

  if (w1 || w2 || w3) {
    lines.push(
      "**Independent `@cosmkiwi/edge-spatial-wasm` (`wasm32` single-threaded, ~740 KB raw `.wasm`):**",
      "",
      "| WASM Benchmark | Median (ms) | p95 (ms) | Cold (ms) |",
      "| :--- | ---: | ---: | ---: |",
    );
    if (w1) {
      lines.push(
        `| **W1: CSR \`.graph.bin\` Deserialize (100k edges / 1.7 MB)** | **${w1.medianMs.toFixed(1)}** | ${w1.p95Ms.toFixed(1)} | ${w1.coldMs.toFixed(1)} |`,
      );
    }
    if (w2) {
      lines.push(
        `| **W2: Network Trace (100k edges)** | **${w2.medianMs.toFixed(1)}** | ${w2.p95Ms.toFixed(1)} | ${w2.coldMs.toFixed(1)} |`,
      );
    }
    if (w3) {
      lines.push(
        `| **W3: Point-in-Polygon (50k × 100 zones)** | **${w3.medianMs.toFixed(1)}** | ${w3.p95Ms.toFixed(1)} | ${w3.coldMs.toFixed(1)} |`,
      );
    }
    if (w4) {
      lines.push(
        `| **W4: LineIndex Snap (10k × 10k lines)** | **${w4.medianMs.toFixed(1)}** | ${w4.p95Ms.toFixed(1)} | ${w4.coldMs.toFixed(1)} |`,
      );
    }
    lines.push("");
  }

  return lines;
}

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
  const vRows = data.results.filter((r) => r.benchmark.startsWith("V"));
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
    `- **Timing Protocol:** ${data.protocol.warmup} warmup runs + ${data.protocol.runs} timed runs per benchmark. \`Median\`, \`Mean\`, \`Min\`, \`p95\`, and \`Max\` are computed strictly from the timed runs using nearest-rank percentiles (\`ceil(p / 100 * N) - 1\`; at \`N = 10\`, \`p95\` equals the maximum observation—set \`BENCH_RUNS=30\`+ for finer tail distributions). \`Cold\` records the first warmup execution.`,
    `- **Parity Gate:** ${data.parityPassed ? "100% row-count and checksum parity verified across comparable engines." : "Parity mismatches detected."}`,
    "",
    "---",
    "",
    "## Executive Summary (Pivoted)",
    "",
    ...renderPivotedSummary(data),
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
    "Measures 1,000 tiny 75-row query dispatches (not representative of large analytical workloads). `bun-polars` executes on Polars 2.x's default streaming engine (~250 µs/query pipeline setup) while `nodejs-polars` runs Polars 1.x's in-memory engine (~100 µs/query). For latency-sensitive tiny queries in `bun-polars`, use `collect({ engine: \"in-memory\" })`.",
    "",
    ...renderTimingTable(bDispatchRows),
    "## 4. Native Geospatial & Network (`S1`–`S3`)",
    "",
    "_Note on `S3` scope:_ `JS baseline (BFS)` runs unweighted BFS reachability only, whereas `bun-polars (Rust CSR)` performs graph construction, Dijkstra trace, reverse-topological flow accumulation, and `.graph.bin` (1.7 MB CSR) binary serialization.",
    "",
    ...renderTimingTable(sRows),
    ...(vRows.length > 0
      ? [
          "## 4b. Data Validation & Profiling (`V1`–`V2`, 6M rows)",
          "",
          "Measures in-memory `df.validate()` (structural + numeric bounds + `allowedValues`, exercising the `topK: 0` fast path) and full single-pass `df.profile()` over 6M rows × 5 columns of TPC-H `lineitem`.",
          "",
          ...renderTimingTable(vRows),
        ]
      : []),
    "## 5. Independent `@cosmkiwi/edge-spatial-wasm` (`W1`–`W3`, `wasm32` Single-Threaded)",
    "",
    "Executed directly against the single-threaded `wasm32` package (~740 KB raw `.wasm`, zero `SharedArrayBuffer` / COOP-COEP requirement).",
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
        `| ${s.workload} | ${s.engine} | ${s.wallMs.toFixed(1)} | **${s.peakRssMb.toFixed(0)}** | ${s.jsHeapMb.toFixed(0)} | ${s.nativeEstMb.toFixed(0)} |`,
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

export function injectReadmeSummary(readmeContent: string, data: BenchmarkReportJson): string {
  const startIdx = readmeContent.indexOf(README_START_MARKER);
  const endIdx = readmeContent.indexOf(README_END_MARKER);
  if (startIdx === -1 || endIdx === -1 || endIdx < startIdx) {
    throw new Error(
      `README.md is missing ${README_START_MARKER} ... ${README_END_MARKER} markers`,
    );
  }
  const block = [
    README_START_MARKER,
    ...renderPivotedSummary(data),
    "See [BENCHMARKS.md](https://github.com/CosmKiwi/bun-polars/blob/main/BENCHMARKS.md) for the full programmatically generated report (`median`, `mean`, `min`, `p95`, `max`, `cold`, `B3` dispatch microbenchmark, and isolated per-process Peak RSS breakdown), verified against [`benchmarks/results/latest.json`](./benchmarks/results/latest.json) via `bun run benchmarks:verify-report`.",
    README_END_MARKER,
  ].join("\n");

  return (
    readmeContent.slice(0, startIdx) +
    block +
    readmeContent.slice(endIdx + README_END_MARKER.length)
  );
}

if (import.meta.main) {
  const verify = process.argv.includes("--verify");
  if (!existsSync(DEFAULT_JSON_PATH)) {
    console.error(`Missing benchmark JSON at ${DEFAULT_JSON_PATH}`);
    process.exit(1);
  }
  const data = JSON.parse(readFileSync(DEFAULT_JSON_PATH, "utf8")) as BenchmarkReportJson;
  const renderedBench = renderBenchmarksMarkdown(data);
  const existingReadme = readFileSync(DEFAULT_README_PATH, "utf8").replace(/\r\n/g, "\n");
  const renderedReadme = injectReadmeSummary(existingReadme, data);

  if (verify) {
    let ok = true;
    if (!existsSync(DEFAULT_MD_PATH)) {
      console.error(`Missing ${DEFAULT_MD_PATH}. Run: bun run benchmarks:report`);
      ok = false;
    } else {
      const existingBench = readFileSync(DEFAULT_MD_PATH, "utf8").replace(/\r\n/g, "\n");
      if (existingBench !== renderedBench) {
        console.error(
          `BENCHMARKS.md is out of date with benchmarks/results/latest.json. Run: bun run benchmarks:report`,
        );
        ok = false;
      }
    }
    if (existingReadme !== renderedReadme) {
      console.error(
        `README.md benchmark summary is out of date with benchmarks/results/latest.json. Run: bun run benchmarks:report`,
      );
      ok = false;
    }
    if (!ok) process.exit(1);
    console.log("BENCHMARKS.md and README.md match benchmarks/results/latest.json (OK).");
  } else {
    writeFileSync(DEFAULT_MD_PATH, renderedBench, "utf8");
    writeFileSync(DEFAULT_README_PATH, renderedReadme, "utf8");
    console.log(
      `Generated ${DEFAULT_MD_PATH} and synced ${DEFAULT_README_PATH} from ${DEFAULT_JSON_PATH}`,
    );
  }
}
