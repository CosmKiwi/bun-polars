#!/usr/bin/env bun
/**
 * Generates LLM-friendly plain-Markdown documentation artifacts into `docs-site/`:
 *   - `docs-site/llms.txt`          (curated llmstxt.org index)
 *   - `docs-site/llms-full.txt`     (single concatenated Markdown reference + .d.ts signatures)
 *   - `docs-site/guides/*.md`       (raw Markdown copies of each topic guide)
 */

import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dir, "..");
const OUT_DIR = join(ROOT, "docs-site");
const GUIDES_OUT_DIR = join(OUT_DIR, "guides");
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

// 2. Write docs-site/llms.txt (llmstxt.org format)
const llmsTxt = `# @cosmkiwi/bun-polars (v${pkg.version})

> Native Rust Polars SQL / LazyFrame, geospatial (rstar R-Tree, clipping, triangulation), and network connectivity engine for Bun (bun:ffi) and Edge/Browser runtimes (@cosmkiwi/edge-spatial-wasm, wasm32).

## Guides (Raw Markdown)

${GUIDES.map((g) => `- [${g.title}](${BASE_URL}/guides/${g.file}): ${g.summary}`).join("\n")}

## Complete Single-File Reference

- [llms-full.txt](${BASE_URL}/llms-full.txt): Full concatenated Markdown reference (README, all topic guides, and public TypeScript declarations) for one-shot LLM ingestion.

## Project Documentation

- [README](https://raw.githubusercontent.com/CosmKiwi/bun-polars/main/README.md): Overview, installation, quickstart, and use-case comparison.
- [ARCHITECTURE](https://raw.githubusercontent.com/CosmKiwi/bun-polars/main/ARCHITECTURE.md): Crate boundaries, FFI copy-and-free contract, Arc handle registry, and SQL AST policy.
- [BENCHMARKS](https://raw.githubusercontent.com/CosmKiwi/bun-polars/main/BENCHMARKS.md): Reproducible timing and isolated peak RSS benchmarks.

## API References (HTML)

- [TypeScript API (TypeDoc)](${BASE_URL}/modules.html)
- [Rust Docs: cosmkiwi-spatial-core](${BASE_URL}/rust/cosmkiwi_spatial_core/index.html)
- [Rust Docs: bun-polars-ffi](${BASE_URL}/rust/bun_polars_ffi/index.html)
- [Rust Docs: edge-spatial-wasm](${BASE_URL}/rust/edge_spatial_wasm/index.html)
`;

writeFileSync(join(OUT_DIR, "llms.txt"), llmsTxt, "utf8");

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
  `Generated docs-site/llms.txt (${llmsTxt.length} bytes), docs-site/llms-full.txt (${fullText.length} bytes), and ${GUIDES.length} raw guides.`,
);
