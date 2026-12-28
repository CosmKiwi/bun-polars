#!/usr/bin/env bun
/**
 * Packages a compiled native `bun-polars-ffi` library into its scoped npm
 * platform package (`@cosmkiwi/bun-polars-<os>-<arch>`), or packages
 * `edge-spatial-wasm` (`@cosmkiwi/edge-spatial-wasm`) with ESM `bundler` + `web` exports.
 */

import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";

interface CliOpts {
  mode: "native" | "wasm" | "sync-main";
  version: string;
  os?: string;
  cpu?: string;
  libPath?: string;
  outDir: string;
}

function parseArgs(argv: string[]): CliOpts {
  let mode: CliOpts["mode"] = "native";
  let version = "0.1.0";
  let os: string | undefined;
  let cpu: string | undefined;
  let libPath: string | undefined;
  let outDir = "dist-pkg";

  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--mode") mode = argv[++i] as CliOpts["mode"];
    else if (a === "--version") version = argv[++i];
    else if (a === "--os") os = argv[++i];
    else if (a === "--cpu") cpu = argv[++i];
    else if (a === "--lib") libPath = argv[++i];
    else if (a === "--out") outDir = argv[++i];
    else throw new Error(`Unknown argument: ${a}`);
  }

  return { mode, version: version.replace(/^v/, ""), os, cpu, libPath, outDir };
}

const rootDir = resolve(import.meta.dir, "..");
const opts = parseArgs(process.argv.slice(2));

if (opts.mode === "native") {
  if (!opts.os || !opts.cpu || !opts.libPath) {
    throw new Error("--mode native requires --os, --cpu, and --lib");
  }
  const out = resolve(opts.outDir);
  mkdirSync(out, { recursive: true });

  const libFile = basename(opts.libPath);
  copyFileSync(resolve(opts.libPath), join(out, libFile));
  copyFileSync(join(rootDir, "LICENSE"), join(out, "LICENSE"));

  const pkg = {
    name: `@cosmkiwi/bun-polars-${opts.os}-${opts.cpu}`,
    version: opts.version,
    description: `Prebuilt native bun-polars-ffi binary for ${opts.os}-${opts.cpu}`,
    license: "MIT",
    os: [opts.os],
    cpu: [opts.cpu],
    ...(opts.os === "linux" ? { libc: ["glibc"] } : {}),
    main: `./${libFile}`,
    files: [libFile, "LICENSE"],
    repository: {
      type: "git",
      url: "https://github.com/CosmKiwi/bun-polars.git",
    },
  };

  writeFileSync(join(out, "package.json"), `${JSON.stringify(pkg, null, 2)}\n`, "utf8");
  console.log(`Packaged ${pkg.name}@${pkg.version} -> ${out}`);
} else if (opts.mode === "wasm") {
  const out = resolve(opts.outDir);
  mkdirSync(out, { recursive: true });
  copyFileSync(join(rootDir, "LICENSE"), join(out, "LICENSE"));
  copyFileSync(
    join(rootDir, "crates/edge-spatial-wasm/README.md"),
    join(out, "README.md"),
  );

  const pkg = {
    name: "@cosmkiwi/edge-spatial-wasm",
    version: opts.version,
    description:
      "WebAssembly (wasm32) spatial indexing, tile clipping, triangulation, and CSR network tracing for Cloudflare Workers and browsers",
    license: "MIT",
    type: "module",
    main: "./bundler/edge_spatial_wasm.js",
    types: "./bundler/edge_spatial_wasm.d.ts",
    exports: {
      ".": {
        types: "./bundler/edge_spatial_wasm.d.ts",
        import: "./bundler/edge_spatial_wasm.js",
      },
      "./bundler": {
        types: "./bundler/edge_spatial_wasm.d.ts",
        import: "./bundler/edge_spatial_wasm.js",
      },
      "./web": {
        types: "./web/edge_spatial_wasm.d.ts",
        import: "./web/edge_spatial_wasm.js",
      },
    },
    files: ["bundler/", "web/", "README.md", "LICENSE"],
    sideEffects: ["./bundler/edge_spatial_wasm.js"],
    repository: {
      type: "git",
      url: "https://github.com/CosmKiwi/bun-polars.git",
    },
  };

  writeFileSync(join(out, "package.json"), `${JSON.stringify(pkg, null, 2)}\n`, "utf8");
  console.log(`Packaged ${pkg.name}@${pkg.version} -> ${out}`);
} else if (opts.mode === "sync-main") {
  const mainPkgPath = join(rootDir, "packages/bun-polars/package.json");
  const pkg = JSON.parse(readFileSync(mainPkgPath, "utf8")) as {
    version: string;
    main?: string;
    types?: string;
    exports?: Record<string, unknown>;
    files?: string[];
    optionalDependencies?: Record<string, string>;
  };
  pkg.version = opts.version;
  pkg.main = "./dist/index.js";
  pkg.types = "./dist/index.d.ts";
  pkg.exports = {
    ".": {
      types: "./dist/index.d.ts",
      import: "./dist/index.js",
    },
  };
  pkg.files = [
    "dist/**/*.js",
    "dist/**/*.d.ts",
    "dist/**/*.map",
    "skills/**",
    "llms.txt",
    "README.md",
    "LICENSE",
  ];
  pkg.optionalDependencies = {
    "@cosmkiwi/bun-polars-linux-x64": opts.version,
    "@cosmkiwi/bun-polars-linux-arm64": opts.version,
    "@cosmkiwi/bun-polars-darwin-arm64": opts.version,
    "@cosmkiwi/bun-polars-darwin-x64": opts.version,
    "@cosmkiwi/bun-polars-win32-x64": opts.version,
  };
  writeFileSync(mainPkgPath, `${JSON.stringify(pkg, null, 2)}\n`, "utf8");
  copyFileSync(join(rootDir, "LICENSE"), join(rootDir, "packages/bun-polars/LICENSE"));
  copyFileSync(join(rootDir, "README.md"), join(rootDir, "packages/bun-polars/README.md"));
  console.log(`Synced @cosmkiwi/bun-polars -> ${opts.version}`);
}
