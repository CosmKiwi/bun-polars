#!/usr/bin/env bun
/**
 * Extracts fenced TypeScript (` ```ts `) code blocks from `packages/bun-polars/skills/bun-polars/SKILL.md`
 * and typechecks every snippet against the local `@cosmkiwi/bun-polars` source via `tsc --noEmit`.
 * Ensures packaged agent skill examples never drift from the public TypeScript API.
 */

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const repoRoot = path.resolve(import.meta.dir, "..");
const skillPath = path.join(repoRoot, "packages/bun-polars/skills/bun-polars/SKILL.md");

if (!fs.existsSync(skillPath)) {
  console.error(`Missing packaged skill: ${skillPath}`);
  process.exit(1);
}

const content = fs.readFileSync(skillPath, "utf8");
const fenceRe = /```ts\r?\n([\s\S]*?)```/g;
const blocks: string[] = [];
for (const match of content.matchAll(fenceRe)) {
  blocks.push(match[1]);
}

if (blocks.length === 0) {
  console.error(`No fenced \`\`\`ts blocks found in ${skillPath}`);
  process.exit(1);
}

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "bp-skill-check-"));
try {
  const pkgIndex = path.join(repoRoot, "packages/bun-polars/src/index.ts").replace(/\\/g, "/");
  const typeRoots = [path.join(repoRoot, "node_modules/@types").replace(/\\/g, "/")];

  const files: string[] = [];
  blocks.forEach((code, idx) => {
    // Wrap top-level `await` / `using` inside an async function if needed, keeping imports top-level.
    const lines = code.split(/\r?\n/);
    const importLines: string[] = [];
    const bodyLines: string[] = [];
    let inImport = false;
    for (const line of lines) {
      if (inImport || /^\s*import\b/.test(line)) {
        importLines.push(line);
        inImport = !line.includes(";");
      } else {
        bodyLines.push(line);
      }
    }
    const wrapped = [
      ...importLines,
      "async function _skillExample() {",
      ...bodyLines.map((l) => `  ${l}`),
      "}",
      "void _skillExample;",
      "",
    ].join("\n");
    const filePath = path.join(tmpDir, `snippet_${idx + 1}.ts`);
    fs.writeFileSync(filePath, wrapped, "utf8");
    files.push(filePath.replace(/\\/g, "/"));
  });

  const tsconfig = {
    compilerOptions: {
      target: "ESNext",
      module: "ESNext",
      moduleResolution: "Bundler",
      lib: ["ESNext", "ESNext.Disposable"],
      strict: true,
      noEmit: true,
      skipLibCheck: true,
      typeRoots,
      types: ["bun"],
      paths: {
        "@cosmkiwi/bun-polars": [pkgIndex],
      },
    },
    files,
  };

  const tsconfigPath = path.join(tmpDir, "tsconfig.json");
  fs.writeFileSync(tsconfigPath, JSON.stringify(tsconfig, null, 2), "utf8");

  const proc = Bun.spawnSync(["bunx", "tsc", "-p", tsconfigPath, "--noEmit"], {
    cwd: repoRoot,
    stdout: "inherit",
    stderr: "inherit",
  });

  if (proc.exitCode !== 0) {
    console.error(`Skill TypeScript validation FAILED (${blocks.length} snippet(s) checked).`);
    process.exit(proc.exitCode ?? 1);
  }

  console.log(
    `Skill TypeScript validation PASS: ${blocks.length} fenced \`ts\` snippet(s) in skills/bun-polars/SKILL.md compiled cleanly.`,
  );
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
