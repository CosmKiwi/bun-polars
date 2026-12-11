#!/usr/bin/env bun
/**
 * Checks for upstream Rust Polars updates (latest stable `pola-rs/polars` `py-*`
 * release tag by default, or an explicit crates.io `--version` / `--rev` tag or SHA)
 * and optionally rewrites the workspace `polars` dependency in root `Cargo.toml`.
 */

import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

export type TargetSpec =
  | { kind: "crates-io"; value: string }
  | { kind: "git-tag"; value: string }
  | { kind: "git-rev"; value: string };

export interface UpdatePlan {
  needsUpdate: boolean;
  currentSpec: string;
  target: TargetSpec;
  targetLabel: string;
  branchName: string;
  releaseUrl: string;
  updatedCargoToml: string;
}

const POLARS_REPO = "https://github.com/pola-rs/polars.git";
const POLARS_ENTRY_RE = /(polars\s*=\s*\{\s*)([^}\n]+?)(,\s*default-features\s*=)/;
const README_POLARS_BADGE_RE = /(https:\/\/img\.shields\.io\/badge\/Rust%20Polars-)([^?-]+)(-24292e\?logo=polars)/;

export function updateReadmePolarsBadge(readme: string, targetLabel: string): string {
  const escaped = encodeURIComponent(targetLabel.replace(/-/g, "--"));
  return readme.replace(README_POLARS_BADGE_RE, `$1${escaped}$3`);
}

export function parseCurrentPolarsSpec(cargoToml: string): string {
  const match = cargoToml.match(POLARS_ENTRY_RE);
  if (!match) {
    throw new Error("Could not locate workspace `polars = { ..., default-features = ... }` entry in Cargo.toml");
  }
  return match[2].trim();
}

export function formatSourceClause(target: TargetSpec): string {
  switch (target.kind) {
    case "crates-io":
      return `version = "${target.value}"`;
    case "git-tag":
      return `git = "${POLARS_REPO}", tag = "${target.value}"`;
    case "git-rev":
      return `git = "${POLARS_REPO}", rev = "${target.value}"`;
  }
}

export function isGitSha(value: string): boolean {
  return /^[0-9a-f]{7,40}$/i.test(value);
}

export function sanitizeBranchSegment(value: string): string {
  return value.replace(/[^a-zA-Z0-9._-]+/g, "-").replace(/^-+|-+$/g, "");
}

export function buildReleaseUrl(target: TargetSpec): string {
  switch (target.kind) {
    case "crates-io":
      return `https://crates.io/crates/polars/${target.value}`;
    case "git-tag":
      return `https://github.com/pola-rs/polars/releases/tag/${target.value}`;
    case "git-rev":
      return `https://github.com/pola-rs/polars/commit/${target.value}`;
  }
}

export function planCargoTomlUpdate(cargoToml: string, target: TargetSpec): UpdatePlan {
  const currentSpec = parseCurrentPolarsSpec(cargoToml);
  const nextClause = formatSourceClause(target);

  // If current is `version = "0.55"` and target is `0.55.2`, compare against full string
  // so minor/patch updates trigger cleanly when desired.
  const needsUpdate = currentSpec !== nextClause;
  const updatedCargoToml = cargoToml.replace(POLARS_ENTRY_RE, `$1${nextClause}$3`);

  const targetLabel = target.value;
  const branchName = `chore/polars-${sanitizeBranchSegment(targetLabel)}`;
  const releaseUrl = buildReleaseUrl(target);

  return {
    needsUpdate,
    currentSpec,
    target,
    targetLabel,
    branchName,
    releaseUrl,
    updatedCargoToml,
  };
}

export async function fetchLatestPythonPolarsTag(): Promise<string> {
  const headers: Record<string, string> = {
    Accept: "application/vnd.github+json",
    "User-Agent": "cosmkiwi-bun-polars-ci (https://github.com/CosmKiwi/bun-polars)",
  };
  if (process.env.GITHUB_TOKEN) {
    headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  }
  const res = await fetch("https://api.github.com/repos/pola-rs/polars/releases?per_page=30", {
    headers,
  });
  if (!res.ok) {
    throw new Error(`GitHub Releases API returned HTTP ${res.status} ${res.statusText}`);
  }
  const releases = (await res.json()) as {
    tag_name?: string;
    draft?: boolean;
    prerelease?: boolean;
  }[];
  const match = releases.find(
    (r) => !r.draft && !r.prerelease && typeof r.tag_name === "string" && /^py-\d+\.\d+\.\d+$/.test(r.tag_name),
  );
  if (!match?.tag_name) {
    throw new Error("Could not find a stable py-X.Y.Z release tag on pola-rs/polars");
  }
  return match.tag_name;
}

export async function fetchLatestCratesIoVersion(): Promise<string> {
  const res = await fetch("https://crates.io/api/v1/crates/polars", {
    headers: {
      "User-Agent": "cosmkiwi-bun-polars-ci (https://github.com/CosmKiwi/bun-polars)",
    },
  });
  if (!res.ok) {
    throw new Error(`crates.io API returned HTTP ${res.status} ${res.statusText}`);
  }
  const data = (await res.json()) as {
    crate?: { max_stable_version?: string; max_version?: string };
  };
  const version = data.crate?.max_stable_version || data.crate?.max_version;
  if (!version) {
    throw new Error("crates.io API response did not include a Polars version");
  }
  return version;
}

function parseArgs(argv: string[]) {
  let version: string | undefined;
  let rev: string | undefined;
  let apply = false;
  let githubOutput = false;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--version") {
      version = argv[++i];
    } else if (arg === "--rev") {
      rev = argv[++i];
    } else if (arg === "--apply") {
      apply = true;
    } else if (arg === "--github-output") {
      githubOutput = true;
    } else if (arg === "--help" || arg === "-h") {
      console.log(
        "Usage: bun scripts/check-polars-update.ts [--version <ver> | --rev <tag-or-sha>] [--apply] [--github-output]",
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }

  if (version && rev) {
    throw new Error("Specify either --version or --rev, not both.");
  }

  return { version, rev, apply, githubOutput };
}

async function main() {
  const { version, rev, apply, githubOutput } = parseArgs(process.argv.slice(2));

  let target: TargetSpec;
  if (rev) {
    target = { kind: isGitSha(rev) ? "git-rev" : "git-tag", value: rev };
  } else if (version) {
    target = { kind: "crates-io", value: version };
  } else {
    const latestTag = await fetchLatestPythonPolarsTag();
    target = { kind: "git-tag", value: latestTag };
  }

  const cargoTomlPath = resolve(import.meta.dir, "../Cargo.toml");
  const currentContent = readFileSync(cargoTomlPath, "utf8");
  const plan = planCargoTomlUpdate(currentContent, target);

  if (apply && plan.needsUpdate) {
    writeFileSync(cargoTomlPath, plan.updatedCargoToml, "utf8");
    const readmePath = resolve(import.meta.dir, "../README.md");
    try {
      const readme = readFileSync(readmePath, "utf8");
      const updatedReadme = updateReadmePolarsBadge(readme, plan.targetLabel);
      if (updatedReadme !== readme) {
        writeFileSync(readmePath, updatedReadme, "utf8");
      }
    } catch {
      // README.md is optional
    }
  }

  console.log(
    JSON.stringify(
      {
        needsUpdate: plan.needsUpdate,
        applied: apply && plan.needsUpdate,
        currentSpec: plan.currentSpec,
        target: plan.target,
        branchName: plan.branchName,
        releaseUrl: plan.releaseUrl,
      },
      null,
      2,
    ),
  );

  if (githubOutput && process.env.GITHUB_OUTPUT) {
    const lines = [
      `needs_update=${plan.needsUpdate}`,
      `current_spec=${plan.currentSpec}`,
      `target_label=${plan.targetLabel}`,
      `target_kind=${plan.target.kind}`,
      `branch_name=${plan.branchName}`,
      `release_url=${plan.releaseUrl}`,
    ];
    appendFileSync(process.env.GITHUB_OUTPUT, `${lines.join("\n")}\n`, "utf8");
  }
}

if (import.meta.main) {
  main().catch((err) => {
    console.error(err instanceof Error ? err.message : String(err));
    process.exit(1);
  });
}
