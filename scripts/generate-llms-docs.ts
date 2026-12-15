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

const ROOT = resolve(import.meta.dir, "..");
const OUT_DIR = join(ROOT, "docs-site");
const GUIDES_OUT_DIR = join(OUT_DIR, "guides");
const PKG_LLMS_PATH = join(ROOT, "packages/bun-polars/llms.txt");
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
const llmsTxt = `# @cosmkiwi/bun-polars (v${pkg.version})

> Native Rust Polars 2.x SQL / LazyFrame, geospatial (rstar R-Tree, geo clipping, earcutr triangulation), and network connectivity (petgraph + .graph.bin CSR) engine for Bun (\`bun:ffi\`, Bun >= 1.2) and Edge/Browser runtimes (\`@cosmkiwi/edge-spatial-wasm\`, single-threaded \`wasm32\`).

---

## Choosing the Right API

| Goal | Recommended API | Notes |
| :--- | :--- | :--- |
| Multi-file ETL / large output | \`LazyFrame.scanParquet(...).sql(...).sinkParquet(out, { compression: "zstd" })\` | Streams in Rust; never materializes full table in JS |
| Multi-table SQL query | \`LazyFrame.sql(query, { orders, customers }, { policy, params })\` | No separate \`SQLContext\` class to import |
| Single scalar / 1-row summary | \`df.row(0)\` | Returns \`Record<string, unknown>\` immediately |
| Small summary table (< 1,000 rows) | \`df.rows(0, 50)\` | Convenience \`Record<string, unknown>[]\` for logs/tables |
| Millions of rows → JS / binary packer | \`df.toColumnar(cols?)\` + \`StringView.equals(i, j)\` | Bulk columnar buffers (single memcpy, zero row objects); dispose \`df\` right after |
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
  `# @cosmkiwi/bun-polars v${pkg.version} — Complete Documentation & Type Reference\n`,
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
