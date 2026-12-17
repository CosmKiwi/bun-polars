#!/usr/bin/env bun
/**
 * Generates LLM/AX-friendly plain-Markdown documentation artifacts:
 *   - `docs-site/llms.txt`           (concise AX cheat-sheet + llmstxt.org index)
 *   - `packages/bun-polars/llms.txt` (same concise AX guide shipped inside the npm tarball)
 *   - `docs-site/llms-full.txt`      (single concatenated Markdown reference + .d.ts signatures)
 *   - `docs-site/guides/*.md`        (raw Markdown copies of each topic guide)
 */

import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import ts from "typescript";

const ROOT = resolve(import.meta.dir, "..");
const OUT_DIR = join(ROOT, "docs-site");
const GUIDES_OUT_DIR = join(OUT_DIR, "guides");
const PKG_LLMS_PATH = join(ROOT, "packages/bun-polars/llms.txt");
const HELP_DATA_PATH = join(ROOT, "packages/bun-polars/src/help-data.generated.ts");
const BASE_URL = "https://cosmkiwi.github.io/bun-polars";

interface GuideMeta {
  file: string;
  title: string;
  summary: string;
}

const GUIDES: GuideMeta[] = [
  {
    file: "tabular-and-sql.md",
    title: "Tabular Analytics, SQL & Zero-Row-Object Extraction",
    summary:
      "LazyFrame/DataFrame scanning, Polars SQL, policy: 'restricted', bind params, toColumnar(), StringView, and using disposal.",
  },
  {
    file: "spatial.md",
    title: "Geospatial Indexing, Line-to-Polygon Allocation & Triangulation",
    summary:
      "SpatialIndex (rstar R-Tree), matchPoints/matchGeometries, geometryLength, non-destructive allocateLineToPolygons, clipToBounds, and triangulatePolygons.",
  },
  {
    file: "network-graphs.md",
    title: "Network Connectivity, Tracing, Flow & .graph.bin Export",
    summary:
      "NetworkGraph.fromEdges/fromWkb, connectedComponents, switch-aware trace, accumulateFlow, A* shortestPath, and binary CSR export.",
  },
  {
    file: "edge-wasm.md",
    title: "Edge & Browser WASM (@cosmkiwi/edge-spatial-wasm)",
    summary:
      "Single-threaded wasm32 NetworkGraph (.graph.bin), SpatialIndex, clipping, length, and triangulation for browsers and Cloudflare Workers.",
  },
];

const pkg = JSON.parse(
  readFileSync(join(ROOT, "packages/bun-polars/package.json"), "utf8"),
) as { version: string };

function resolveDocVersion(): string {
  const fromEnv = process.env.RELEASE_VERSION?.replace(/^v(?=\d)/, "").trim();
  if (fromEnv) return fromEnv;
  try {
    const proc = Bun.spawnSync(["git", "describe", "--tags", "--abbrev=0"], {
      cwd: ROOT,
      stdout: "pipe",
      stderr: "pipe",
    });
    if (proc.exitCode === 0) {
      const tag = new TextDecoder().decode(proc.stdout).trim().replace(/^v(?=\d)/, "");
      if (tag) return tag;
    }
  } catch {
    // fallback to package.json
  }
  return pkg.version;
}

const docVersion = resolveDocVersion();

mkdirSync(GUIDES_OUT_DIR, { recursive: true });

// 1. Copy raw Markdown guides into docs-site/guides/
const guideContents: { meta: GuideMeta; content: string }[] = [];
for (const meta of GUIDES) {
  const srcPath = join(ROOT, "docs", meta.file);
  const content = readFileSync(srcPath, "utf8").trim();
  writeFileSync(join(GUIDES_OUT_DIR, meta.file), `${content}\n`, "utf8");
  guideContents.push({ meta, content });
}

// 2. Write concise AX-focused llms.txt to docs-site/llms.txt and packages/bun-polars/llms.txt
const llmsTxt = `# @cosmkiwi/bun-polars (v${docVersion})

> Native Rust Polars 2.x SQL / LazyFrame, geospatial (rstar R-Tree, geo clipping, earcut triangulation), and network connectivity (native CSR + .graph.bin) engine for Bun (\`bun:ffi\`, Bun >= 1.2) and Edge/Browser runtimes (\`@cosmkiwi/edge-spatial-wasm\`, single-threaded \`wasm32\`).

---

## Choosing the Right API

| Goal | Recommended API | Notes |
| :--- | :--- | :--- |
| Multi-file ETL / large output | \`LazyFrame.scanParquet(...).sql(...).sinkParquet(out, { compression: "zstd" })\` | Streams in Rust; never materializes full table in JS |
| Multi-table SQL query | \`LazyFrame.sql(query, { orders, customers }, { policy, params })\` | No separate \`SQLContext\` class to import |
| Single scalar / 1-row summary | \`df.row(0)\` / \`col.get(i)\` | Returns \`Record<string, unknown>\` or typed scalar immediately (O(1) slice) |
| Small summary / JSON / REPL preview | \`df.toRows({ limit: 20 })\` / \`df.show()\` | \`toRows()\` defaults to \`jsonSafe: true\` (safe for \`JSON.stringify\`, MCP, tables); \`show()\` prints aligned ASCII table |
| Millions of rows → JS / binary packer | \`df.toColumnar(cols?)\` / \`df.getStringView()\` / \`df.getTypedArray()\` | Bulk columnar buffers (single memcpy, zero row objects); dispose \`df\` right after |
| Interactive API discovery | \`help(topic?, { format: "json" })\` / \`df.help()\` / \`lf.help()\` | Versioned JSON metadata generated from TS/JSDoc; works without loading native binary |
| Point-in-polygon / line allocation | \`SpatialIndex.fromParquetCached(...)\` + \`df.allocateLineToPolygons(...)\` | Parallel Rust \`rstar\` / \`geo\`; supports \`weights\` & \`clipped\` modes |
| Network tracing / edge WASM | \`NetworkGraph.fromWkb(...).toCsr()\` → \`@cosmkiwi/edge-spatial-wasm\` | ~16 B/edge \`.graph.bin\`; loads 100k edges in ~1.3 ms in Workers/browsers |

---

## Critical Gotchas (Read Before Writing Code)

1. **Always dispose native handles with \`using\` (or \`.dispose()\`):** \`LazyFrame\`, \`DataFrame\`, \`SpatialIndex\`, and \`NetworkGraph\` hold Rust generational handles. \`df.toColumnar()\` returns independently owned JS buffers, so you can dispose \`df\` immediately after extracting.
2. **There is no \`SQLContext\` import:** Use \`LazyFrame.sql(query, tables?, opts?)\` for standalone/multi-table SQL, or \`lf.sql(query, extraTables?, opts?)\` / \`df.sql(...)\` where \`self\` refers to the receiver frame.
3. **Dirty / sparse CSV columns:** Pass \`{ allStrings: true }\` to \`LazyFrame.scanCsv()\` / \`DataFrame.readCsv()\` (alias for \`inferSchemaLength: 0\`) and cast explicitly in SQL with \`TRY_CAST(col AS UINTEGER)\`. Inspect headers without scanning rows via \`lf.columns\` / \`lf.schema\`.
4. **Deterministic row order under Polars 2.x streaming:** Streaming \`JOIN\`, \`GROUP BY\`, and \`ORDER BY\` ties do not preserve input order across threads. Add an explicit \`ORDER BY\` including a unique tie-breaker column when deterministic output is required.
5. **Tiny latency-sensitive queries:** Polars 2.x defaults to the streaming engine (~250 µs setup). Pass \`lf.collect({ engine: "in-memory" })\` for small, sub-millisecond queries.
6. **Untrusted / LLM-generated SQL:** Pass \`{ policy: "restricted", params }\` to enforce the fail-closed \`sqlparser\` AST gate (blocks \`read_parquet\`, \`read_csv\`, \`COPY\`, DDL/DML, stacked queries) and safe \`$1\` / \`$name\` AST bind parameters. Pair with OS/container isolation for untrusted workloads.
7. **Synchronous \`bun:ffi\` in HTTP servers:** Offload multi-second \`.collect()\` / \`.sinkParquet()\` calls to a Bun \`Worker\` thread; in Vite/SvelteKit on Bun, add \`"@cosmkiwi/bun-polars"\` to \`ssr.external\`.

---

## Canonical Recipes

### 1. Zero-Row-Object Sorted-Run Packing

\`\`\`ts
import { LazyFrame, type StringView, type TypedArrayResult } from "@cosmkiwi/bun-polars";

const { n, key, val } = (() => {
  using raw = LazyFrame.scanCsv("data.csv", { allStrings: true });
  using df = raw
    .sql(\`SELECT group_key, TRY_CAST(amount AS DOUBLE) AS amount FROM self ORDER BY group_key, amount\`)
    .collect();
  const cols = df.toColumnar(["group_key", "amount"]);
  return {
    n: df.height,
    key: cols.group_key as StringView,
    val: (cols.amount as TypedArrayResult).data as Float64Array,
  };
})(); // Rust DataFrame freed here

for (let i = 0; i < n; i++) {
  if (i === 0 || !key.equals(i, i - 1)) {
    const label = key.getOrEmpty(i); // decode only at group boundaries
  }
  const v = val[i];
}
\`\`\`

### 2. Multi-Table Restricted SQL with Bind Parameters

\`\`\`ts
using orders = LazyFrame.scanParquet("orders.parquet");
using customers = LazyFrame.scanParquet("customers.parquet");
using summary = LazyFrame.sql(
  \`SELECT c.region, COUNT(*) AS n, SUM(o.total) AS revenue
   FROM orders o JOIN customers c ON o.cust_id = c.id
   WHERE o.total >= $min_total
   GROUP BY c.region ORDER BY c.region\`,
  { orders, customers },
  { policy: "restricted", params: { min_total: 100 } },
).collect();

console.log(summary.rows()); // small summary table
\`\`\`

---

## Guides (Raw Markdown)

${GUIDES.map((g) => `- [${g.title}](${BASE_URL}/guides/${g.file}): ${g.summary}`).join("\n")}

## Complete Single-File Reference

- [llms-full.txt](${BASE_URL}/llms-full.txt): Full concatenated Markdown reference (README, all topic guides, and public TypeScript declarations) for one-shot LLM ingestion.

## Project Documentation & API References

- [README](https://raw.githubusercontent.com/CosmKiwi/bun-polars/main/README.md) · [ARCHITECTURE](https://raw.githubusercontent.com/CosmKiwi/bun-polars/main/ARCHITECTURE.md) · [BENCHMARKS](https://raw.githubusercontent.com/CosmKiwi/bun-polars/main/BENCHMARKS.md)
- [TypeScript API (TypeDoc)](${BASE_URL}/modules.html) · [Rust: spatial-core](${BASE_URL}/rust/cosmkiwi_spatial_core/index.html) · [Rust: FFI](${BASE_URL}/rust/bun_polars_ffi/index.html) · [Rust: edge-wasm](${BASE_URL}/rust/edge_spatial_wasm/index.html)
`;

writeFileSync(join(OUT_DIR, "llms.txt"), llmsTxt, "utf8");
writeFileSync(PKG_LLMS_PATH, llmsTxt, "utf8");

// 3. Write docs-site/llms-full.txt
const sections: string[] = [
  `# @cosmkiwi/bun-polars v${docVersion} — Complete Documentation & Type Reference\n`,
  readFileSync(join(ROOT, "README.md"), "utf8").trim(),
  ...guideContents.map(({ content }) => content),
];

// Append emitted .d.ts files if `bun run build:ts` has been run
const distDir = join(ROOT, "packages/bun-polars/dist");
if (existsSync(distDir)) {
  const dtsFiles = readdirSync(distDir)
    .filter((f) => f.endsWith(".d.ts") && f !== "ffi.d.ts")
    .sort();
  if (dtsFiles.length > 0) {
    const typeBlocks = dtsFiles.map((file) => {
      const text = readFileSync(join(distDir, file), "utf8").trim();
      return `### \`${file}\`\n\n\`\`\`ts\n${text}\n\`\`\``;
    });
    sections.push(`# Public TypeScript Declarations (\`@cosmkiwi/bun-polars\`)\n\n${typeBlocks.join("\n\n")}`);
  }
}

const fullText = `${sections.join("\n\n---\n\n")}\n`;
writeFileSync(join(OUT_DIR, "llms-full.txt"), fullText, "utf8");

console.log(
  `Generated docs-site/llms.txt & packages/bun-polars/llms.txt (${llmsTxt.length} bytes), docs-site/llms-full.txt (${fullText.length} bytes), and ${GUIDES.length} raw guides.`,
);

// 4. Generate packages/bun-polars/src/help-data.generated.ts from TypeScript/JSDoc AST
interface GeneratedHelpParameter {
  name: string;
  type?: string;
  optional?: boolean;
}

interface GeneratedHelpItem {
  name: string;
  owner?: string;
  kind: "class" | "method" | "property" | "function";
  description: string;
  signature?: string;
  parameters?: GeneratedHelpParameter[];
  returns?: string;
  examples?: string[];
}

const CANONICAL_EXAMPLES: Record<string, string[]> = {
  DataFrame: [
    'using df = DataFrame.readParquet("data.parquet"); df.show(5);',
  ],
  "DataFrame.toRows": [
    "const rows = df.toRows({ offset: 0, limit: 20 }); // jsonSafe: true by default",
  ],
  "DataFrame.show": [
    "df.show(10); // prints aligned ASCII table and returns df",
  ],
  "DataFrame.toColumnar": [
    'const cols = df.toColumnar(["id", "name"]); // dispose df right after',
  ],
  "DataFrame.sql": [
    'using out = df.sql("SELECT * FROM self WHERE id >= $min", undefined, { policy: "restricted", params: { min: 10 } });',
  ],
  LazyFrame: [
    'using lf = LazyFrame.scanParquet("data.parquet"); using df = lf.collect();',
  ],
  "LazyFrame.sql": [
    'using out = LazyFrame.sql("SELECT a.id FROM a JOIN b ON a.id = b.id", { a, b }, { policy: "restricted" }).collect();',
  ],
  "LazyFrame.collect": [
    'using df = lf.collect({ engine: "in-memory" }); // fast path for tiny queries',
  ],
  "Column.get": [
    'const first = df.getColumn("amount").get(0); const last = df.getColumn("amount").get(-1);',
  ],
  help: [
    'help("toRows", { format: "json" });',
  ],
};

function getJsDocSummary(node: ts.Node, sf: ts.SourceFile): string {
  const fullText = sf.getFullText();
  const ranges = ts.getLeadingCommentRanges(fullText, node.getFullStart());
  if (!ranges || ranges.length === 0) return "";
  const last = ranges[ranges.length - 1];
  const raw = fullText.slice(last.pos, last.end);
  if (!raw.startsWith("/**")) return "";
  const cleaned = raw
    .replace(/^\/\*\*/, "")
    .replace(/\*\/$/, "")
    .split(/\r?\n/)
    .map((line) => line.replace(/^\s*\*\s?/, "").trim())
    .filter((line) => line.length > 0 && !line.startsWith("@"))
    .join(" ");
  return cleaned.replace(/\s+/g, " ").trim();
}

function isExported(node: ts.Node): boolean {
  const mods = ts.canHaveModifiers(node) ? ts.getModifiers(node) : undefined;
  return Boolean(mods?.some((m) => m.kind === ts.SyntaxKind.ExportKeyword));
}

function isPublicMember(node: ts.ClassElement): boolean {
  const mods = ts.canHaveModifiers(node) ? ts.getModifiers(node) : undefined;
  if (mods?.some((m) => m.kind === ts.SyntaxKind.PrivateKeyword || m.kind === ts.SyntaxKind.ProtectedKeyword)) {
    return false;
  }
  if (node.name && ts.isPrivateIdentifier(node.name)) return false;
  if (node.name && ts.isComputedPropertyName(node.name)) return false;
  return true;
}

function isStaticMember(node: ts.ClassElement): boolean {
  const mods = ts.canHaveModifiers(node) ? ts.getModifiers(node) : undefined;
  return Boolean(mods?.some((m) => m.kind === ts.SyntaxKind.StaticKeyword));
}

function extractParams(
  params: ts.NodeArray<ts.ParameterDeclaration>,
  sf: ts.SourceFile,
): GeneratedHelpParameter[] {
  return params.map((p) => {
    const name = p.name.getText(sf);
    const type = p.type ? p.type.getText(sf).replace(/\s+/g, " ") : undefined;
    const optional = Boolean(p.questionToken || p.initializer);
    return {
      name,
      ...(type ? { type } : {}),
      ...(optional ? { optional: true } : {}),
    };
  });
}

function formatSignature(
  name: string,
  params: GeneratedHelpParameter[],
  returns: string | undefined,
  isStatic = false,
): string {
  const pStr = params
    .map((p) => `${p.name}${p.optional ? "?" : ""}${p.type ? `: ${p.type}` : ""}`)
    .join(", ");
  const prefix = isStatic ? "static " : "";
  return `${prefix}${name}(${pStr})${returns ? `: ${returns}` : ""}`;
}

const HELP_SOURCE_FILES = [
  "index.ts",
  "lazy-frame.ts",
  "data-frame.ts",
  "column.ts",
  "views.ts",
  "spatial.ts",
  "network.ts",
  "validate.ts",
  "help.ts",
];

const helpItems: GeneratedHelpItem[] = [];
const seenKeys = new Set<string>();

for (const file of HELP_SOURCE_FILES) {
  const filePath = join(ROOT, "packages/bun-polars/src", file);
  const src = readFileSync(filePath, "utf8");
  const sf = ts.createSourceFile(filePath, src, ts.ScriptTarget.ESNext, true);

  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && isExported(stmt) && stmt.name && stmt.body) {
      const name = stmt.name.text;
      if (
        name === "registerDataFrameFactory" ||
        name === "assertSafePredicateExpr" ||
        name === "validateDataFrame"
      ) {
        continue;
      }
      if (seenKeys.has(name)) continue;
      seenKeys.add(name);
      const params = extractParams(stmt.parameters, sf);
      const returns = stmt.type ? stmt.type.getText(sf).replace(/\s+/g, " ") : undefined;
      helpItems.push({
        name,
        kind: "function",
        description: getJsDocSummary(stmt, sf) || `Top-level function ${name}.`,
        signature: formatSignature(name, params, returns),
        ...(params.length > 0 ? { parameters: params } : {}),
        ...(returns ? { returns } : {}),
        ...(CANONICAL_EXAMPLES[name] ? { examples: CANONICAL_EXAMPLES[name] } : {}),
      });
    } else if (ts.isClassDeclaration(stmt) && isExported(stmt) && stmt.name) {
      const className = stmt.name.text;
      if (!seenKeys.has(className)) {
        seenKeys.add(className);
        helpItems.push({
          name: className,
          kind: "class",
          description: getJsDocSummary(stmt, sf) || `Class ${className}.`,
          ...(CANONICAL_EXAMPLES[className] ? { examples: CANONICAL_EXAMPLES[className] } : {}),
        });
      }

      for (const member of stmt.members) {
        if (!isPublicMember(member)) continue;
        if (ts.isMethodDeclaration(member) && member.name && member.body) {
          const mName = member.name.getText(sf);
          if (mName === "fromHandle" || mName === "rawHandle") continue;
          const key = `${className}.${mName}`;
          if (seenKeys.has(key)) continue;
          seenKeys.add(key);
          const params = extractParams(member.parameters, sf);
          const returns = member.type ? member.type.getText(sf).replace(/\s+/g, " ") : undefined;
          // Prefer JSDoc on first overload if implementation has none
          let desc = getJsDocSummary(member, sf);
          if (!desc) {
            const firstOverload = stmt.members.find(
              (m) => ts.isMethodDeclaration(m) && m.name?.getText(sf) === mName && !m.body,
            );
            if (firstOverload) desc = getJsDocSummary(firstOverload, sf);
          }
          helpItems.push({
            name: mName,
            owner: className,
            kind: "method",
            description: desc || `${className}.${mName}()`,
            signature: formatSignature(mName, params, returns, isStaticMember(member)),
            ...(params.length > 0 ? { parameters: params } : {}),
            ...(returns ? { returns } : {}),
            ...(CANONICAL_EXAMPLES[key] ? { examples: CANONICAL_EXAMPLES[key] } : {}),
          });
        } else if (ts.isGetAccessorDeclaration(member) && member.name) {
          const pName = member.name.getText(sf);
          if (pName === "rawHandle") continue;
          const key = `${className}.${pName}`;
          if (seenKeys.has(key)) continue;
          seenKeys.add(key);
          const returns = member.type ? member.type.getText(sf).replace(/\s+/g, " ") : undefined;
          helpItems.push({
            name: pName,
            owner: className,
            kind: "property",
            description: getJsDocSummary(member, sf) || `Property ${className}.${pName}.`,
            ...(returns ? { returns } : {}),
          });
        }
      }
    }
  }
}

const helpModuleSrc = `// GENERATED FILE — do not edit manually. Run \`bun run docs:llms\` to regenerate.
import type { HelpItem } from "./types.js";

export const HELP_SCHEMA_VERSION = "1.0";

export const HELP_ITEMS: readonly HelpItem[] = ${JSON.stringify(helpItems, null, 2)};
`;

writeFileSync(HELP_DATA_PATH, helpModuleSrc, "utf8");
console.log(
  `Generated packages/bun-polars/src/help-data.generated.ts (${helpItems.length} API items).`,
);
