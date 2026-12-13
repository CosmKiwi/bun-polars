#!/usr/bin/env bun
/**
 * Updates or verifies the workspace version across `Cargo.toml` (`[workspace.package].version`)
 * and `packages/bun-polars/package.json`.
 *
 * Usage:
 *   bun run bump 0.2.2                # updates Cargo.toml + packages/bun-polars/package.json
 *   bun run bump --check 0.2.2        # fails if either file does not match 0.2.2
 */

import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const rootDir = resolve(import.meta.dir, "..");
const cargoTomlPath = join(rootDir, "Cargo.toml");
const pkgJsonPath = join(rootDir, "packages/bun-polars/package.json");

function readCargoWorkspaceVersion(toml: string): string {
  const m = toml.match(/\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m);
  if (!m) {
    throw new Error("Could not locate [workspace.package] version in Cargo.toml");
  }
  return m[1];
}

function replaceCargoWorkspaceVersion(toml: string, nextVersion: string): string {
  const updated = toml.replace(
    /(\[workspace\.package\][\s\S]*?^version\s*=\s*")([^"]+)(")/m,
    `$1${nextVersion}$3`,
  );
  if (updated === toml && readCargoWorkspaceVersion(toml) !== nextVersion) {
    throw new Error("Failed to update [workspace.package] version in Cargo.toml");
  }
  return updated;
}

const args = process.argv.slice(2);
const isCheck = args[0] === "--check";
const rawVer = isCheck ? args[1] : args[0];

if (!rawVer) {
  console.error("Usage: bun run bump [--check] <version>");
  process.exit(1);
}

const version = rawVer.replace(/^v/, "");
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) {
  console.error(`Invalid semver version: "${rawVer}"`);
  process.exit(1);
}

const cargoToml = readFileSync(cargoTomlPath, "utf8");
const cargoVer = readCargoWorkspaceVersion(cargoToml);
const pkgJson = JSON.parse(readFileSync(pkgJsonPath, "utf8")) as { version: string };
const pkgVer = pkgJson.version;

if (isCheck) {
  let ok = true;
  if (cargoVer !== version) {
    console.error(`Version mismatch in Cargo.toml: expected ${version}, got ${cargoVer}`);
    ok = false;
  }
  if (pkgVer !== version) {
    console.error(
      `Version mismatch in packages/bun-polars/package.json: expected ${version}, got ${pkgVer}`,
    );
    ok = false;
  }
  if (!ok) process.exit(1);
  console.log(`Versions match ${version} across Cargo.toml and packages/bun-polars/package.json.`);
  process.exit(0);
}

writeFileSync(cargoTomlPath, replaceCargoWorkspaceVersion(cargoToml, version), "utf8");
pkgJson.version = version;
writeFileSync(pkgJsonPath, `${JSON.stringify(pkgJson, null, 2)}\n`, "utf8");
console.log(`Bumped Cargo.toml (${cargoVer} -> ${version}) and packages/bun-polars/package.json (${pkgVer} -> ${version}).`);
console.log("Reminder: run `cargo check --workspace` to refresh Cargo.lock before committing.");
