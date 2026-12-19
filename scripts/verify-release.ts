#!/usr/bin/env bun
/**
 * Post-release verification script for published npm packages:
 *   bun run verify:release [version] [--stage-bench]
 *
 * 1. Verifies all 7 npm packages exist at the target version and reports unpacked sizes.
 * 2. Installs @cosmkiwi/bun-polars and @cosmkiwi/edge-spatial-wasm into a clean temp dir
 *    and runs an end-to-end native + WASM smoke test (including llms.txt and raw .wasm size).
 * 3. With --stage-bench, copies the published platform binary into target/release/ and
 *    updates benchmarks/@cosmkiwi/edge-spatial-wasm so `bun run benchmarks` measures the
 *    exact published npm artifacts without a local Rust rebuild.
 */

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const PLATFORM_PACKAGES = [
  "bun-polars-linux-x64",
  "bun-polars-linux-arm64",
  "bun-polars-win32-x64",
  "bun-polars-darwin-x64",
  "bun-polars-darwin-arm64",
] as const;

const args = process.argv.slice(2);
const stageBench = args.includes("--stage-bench");
const rawVersion = args.find((a) => !a.startsWith("-")) ?? "latest";
const requestedVersion = rawVersion.replace(/^v(?=\d)/, "");

function runOrThrow(cmd: string[], cwd?: string): string {
  const proc = Bun.spawnSync(cmd, { cwd, stdout: "pipe", stderr: "pipe" });
  const stdout = new TextDecoder().decode(proc.stdout).trim();
  const stderr = new TextDecoder().decode(proc.stderr).trim();
  if (proc.exitCode !== 0) {
    throw new Error(
      `Command failed (${proc.exitCode}): ${cmd.join(" ")}\n${stderr || stdout}`,
    );
  }
  return stdout;
}

function fmtSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}

interface NpmViewInfo {
  version: string;
  "dist.unpackedSize"?: number;
}

function npmView(pkg: string, version: string): NpmViewInfo {
  const npmBin = process.platform === "win32" ? "npm.cmd" : "npm";
  const out = runOrThrow([npmBin, "view", `${pkg}@${version}`, "version", "dist.unpackedSize", "--json"]);
  return JSON.parse(out) as NpmViewInfo;
}

console.log(`Checking published npm metadata for @cosmkiwi/bun-polars@${requestedVersion}...`);
const rootInfo = npmView("@cosmkiwi/bun-polars", requestedVersion);
const resolvedVersion = rootInfo.version;
console.log(`Resolved version: ${resolvedVersion}\n`);

const allPackages = [
  "@cosmkiwi/bun-polars",
  "@cosmkiwi/edge-spatial-wasm",
  ...PLATFORM_PACKAGES.map((p) => `@cosmkiwi/${p}`),
];

console.log("Package sizes (unpacked):");
for (const pkg of allPackages) {
  const info = pkg === "@cosmkiwi/bun-polars" ? rootInfo : npmView(pkg, resolvedVersion);
  if (info.version !== resolvedVersion) {
    throw new Error(`Version mismatch for ${pkg}: expected ${resolvedVersion}, got ${info.version}`);
  }
  const size = info["dist.unpackedSize"] ?? 0;
  console.log(`  ${pkg.padEnd(34)} ${info.version}  (${fmtSize(size)})`);
}

const SMOKE_SCRIPT = `
import fs from "node:fs";
import path from "node:path";
import { DataFrame, LazyFrame, NetworkGraph, help } from "@cosmkiwi/bun-polars";
import {
  initSync,
  NetworkGraph as WasmNetworkGraph,
  SpatialIndex as WasmSpatialIndex,
  isParallelEnabled,
  spatialCoreVersion,
} from "@cosmkiwi/edge-spatial-wasm/web";

const llmsPath = path.join("node_modules", "@cosmkiwi", "bun-polars", "llms.txt");
if (!fs.existsSync(llmsPath)) throw new Error("Missing llms.txt in @cosmkiwi/bun-polars package");
const wasmPath = path.join("node_modules", "@cosmkiwi", "edge-spatial-wasm", "web", "edge_spatial_wasm_bg.wasm");
const wasmBuf = fs.readFileSync(wasmPath);
initSync({ module: wasmBuf });

using df = DataFrame.fromColumns({
  id: new Int32Array([1, 2, 3, 4]),
  grp: ["a", "a", "b", "b"],
  val: new Float64Array([10, 20, 30, 40]),
});

using inMem = df
  .lazy()
  .sql("SELECT grp, SUM(val) AS total FROM self GROUP BY grp ORDER BY grp")
  .collect({ engine: "in-memory" });
if (inMem.height !== 2) throw new Error(\`Expected 2 rows, got \${inMem.height}\`);

using ranked = df.sql("SELECT id, RANK() OVER (PARTITION BY grp ORDER BY val DESC) AS rk FROM self ORDER BY id");
if (ranked.height !== 4) throw new Error("Expected 4 ranked rows");

let blockedQuotedPath = false;
try {
  using _bad = df.sql("SELECT * FROM 'secret.parquet'", { policy: "restricted" });
} catch {
  blockedQuotedPath = true;
}
if (!blockedQuotedPath) throw new Error("Quoted file path was NOT blocked in restricted mode");

const pqPath = path.resolve("test.parquet");
df.writeParquet(pqPath, { compression: "zstd", compressionLevel: 3, rowGroupSize: 2, dataPageSize: 65536 });
using readBack = LazyFrame.scanParquet(pqPath).collect({ engine: "in-memory" });
if (readBack.height !== 4) throw new Error("Parquet round-trip height mismatch");

function makeLineWkb(x0: number, y0: number, x1: number, y1: number): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 4 + 32);
  const v = new DataView(buf);
  v.setUint8(0, 1);
  v.setUint32(1, 2, true);
  v.setUint32(5, 2, true);
  v.setFloat64(9, x0, true);
  v.setFloat64(17, y0, true);
  v.setFloat64(25, x1, true);
  v.setFloat64(33, y1, true);
  return new Uint8Array(buf);
}

using edgesDf = DataFrame.fromColumns({
  edge_id: ["e0", "e1", "e2"],
  geom: [makeLineWkb(0, 0, 1, 0), makeLineWkb(1, 0, 2, 0), makeLineWkb(10, 10, 11, 10)],
});
using net = NetworkGraph.fromWkb(edgesDf, { geomCol: "geom", snapToleranceMeters: 0.1, crsMode: "projected" });
const csrBytes = net.toCsr();
using wasmNet = WasmNetworkGraph.fromBytes(csrBytes);
const reachable = wasmNet.traceReachableEdgeIds(new Uint32Array([0]), "downstream", null, null);
const comps = wasmNet.connectedComponentIds();
if (reachable.length !== 2) throw new Error(\`Expected 2 reachable edges, got \${reachable.length}\`);
if (comps.length !== 3) throw new Error(\`Expected 3 component IDs, got \${comps.length}\`);

const polyWkb = (() => {
  const buf = new ArrayBuffer(1 + 4 + 4 + 4 + 5 * 16);
  const v = new DataView(buf);
  v.setUint8(0, 1);
  v.setUint32(1, 3, true);
  v.setUint32(5, 1, true);
  v.setUint32(9, 5, true);
  const pts = [[0, 0], [10, 0], [10, 10], [0, 10], [0, 0]];
  pts.forEach(([x, y], i) => {
    v.setFloat64(13 + i * 16, x, true);
    v.setFloat64(21 + i * 16, y, true);
  });
  return new Uint8Array(buf);
})();
using spWasm = WasmSpatialIndex.fromWkb(["p0"], polyWkb, new Uint32Array([0, polyWkb.byteLength]));
const hits = JSON.parse(spWasm.queryPointsJson(new Float64Array([5]), new Float64Array([5])));
if (hits[0] !== "p0") throw new Error(\`Expected p0 hit, got \${hits[0]}\`);

// 0.2.3 Exploratory & AI-Native DX checks
const safeRows = df.toRows({ limit: 2 });
if (safeRows.length !== 2 || safeRows[0].id !== 1) throw new Error("df.toRows() check failed");
if (df.getColumn("grp").get(-1) !== "b") throw new Error("col.get(-1) check failed");
if (!df.toString().includes("shape: (4, 3)")) throw new Error("df.toString() check failed");
const helpRes = help("toRows", { format: "json" });
if (helpRes.version !== "1.0" || helpRes.items.length === 0) throw new Error("help() JSON check failed");

console.log(JSON.stringify({
  ok: true,
  platform: \`\${process.platform}-\${process.arch}\`,
  llmsBytes: fs.statSync(llmsPath).size,
  wasmBytes: wasmBuf.byteLength,
  spatialCoreVersion: spatialCoreVersion(),
  isParallelEnabled: isParallelEnabled(),
}));
`;

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "bun-polars-verify-"));
try {
  console.log(`\nInstalling @cosmkiwi/bun-polars@${resolvedVersion} and @cosmkiwi/edge-spatial-wasm@${resolvedVersion} in ${tmpDir}...`);
  runOrThrow(["bun", "init", "-y"], tmpDir);
  runOrThrow(
    ["bun", "add", "--no-cache", `@cosmkiwi/bun-polars@${resolvedVersion}`, `@cosmkiwi/edge-spatial-wasm@${resolvedVersion}`],
    tmpDir,
  );

  const smokePath = path.join(tmpDir, "smoke.ts");
  fs.writeFileSync(smokePath, SMOKE_SCRIPT, "utf8");
  const smokeOut = runOrThrow(["bun", "run", smokePath], tmpDir);
  const result = JSON.parse(smokeOut) as {
    ok: boolean;
    platform: string;
    llmsBytes: number;
    wasmBytes: number;
    spatialCoreVersion: string;
    isParallelEnabled: boolean;
  };

  console.log(
    `\nSmoke test PASS (${result.platform}):\n` +
      `  spatialCoreVersion : ${result.spatialCoreVersion} (parallel=${result.isParallelEnabled})\n` +
      `  raw .wasm size     : ${fmtSize(result.wasmBytes)} (${result.wasmBytes} bytes)\n` +
      `  bundled llms.txt   : ${fmtSize(result.llmsBytes)} (${result.llmsBytes} bytes)`,
  );

  if (stageBench) {
    const repoRoot = path.resolve(import.meta.dir, "..");
    const platformPkg = `@cosmkiwi/bun-polars-${process.platform}-${process.arch}`;
    const libName =
      process.platform === "win32"
        ? "bun_polars_ffi.dll"
        : process.platform === "darwin"
          ? "libbun_polars_ffi.dylib"
          : "libbun_polars_ffi.so";
    const srcLib = path.join(tmpDir, "node_modules", ...platformPkg.split("/"), libName);
    const dstDir = path.join(repoRoot, "target", "release");
    const dstLib = path.join(dstDir, libName);
    if (!fs.existsSync(srcLib)) {
      throw new Error(`Published native library not found at ${srcLib}`);
    }
    fs.mkdirSync(dstDir, { recursive: true });
    fs.copyFileSync(srcLib, dstLib);
    console.log(`\nStaged published native library -> ${dstLib}`);

    const benchDir = path.join(repoRoot, "benchmarks");
    runOrThrow(["bun", "add", "--no-cache", `@cosmkiwi/edge-spatial-wasm@${resolvedVersion}`], benchDir);
    console.log(`Updated benchmarks/@cosmkiwi/edge-spatial-wasm -> ${resolvedVersion}`);
    console.log("Next: run `bun run test:ts && bun run benchmarks && bun run benchmarks:verify-report`");
  }
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
