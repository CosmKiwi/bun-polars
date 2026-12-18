import { HELP_ITEMS, HELP_SCHEMA_VERSION } from "./help-data.generated.js";
import { traceCall } from "./trace.js";
import type { HelpItem, HelpOptions, HelpResult } from "./types.js";

function matchesTopic(item: HelpItem, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  const fullName = item.owner ? `${item.owner}.${item.name}`.toLowerCase() : item.name.toLowerCase();
  const nameLower = item.name.toLowerCase();
  const ownerLower = item.owner?.toLowerCase() ?? "";

  if (q.includes(".")) {
    return fullName === q || fullName.includes(q);
  }
  return (
    nameLower === q ||
    ownerLower === q ||
    fullName.includes(q) ||
    item.description.toLowerCase().includes(q)
  );
}

function formatHelpText(result: HelpResult): string {
  const header = result.topic
    ? `@cosmkiwi/bun-polars help("${result.topic}") — ${result.items.length} item(s) [schema v${result.version}]`
    : `@cosmkiwi/bun-polars API help — ${result.items.length} item(s) [schema v${result.version}]`;

  if (result.items.length === 0) {
    return `${header}\nNo matching API items found. Try help("DataFrame"), help("LazyFrame"), help("sql"), or help("toRows").`;
  }

  const lines: string[] = [header, ""];
  for (const item of result.items) {
    const qualified = item.owner ? `${item.owner}.${item.name}` : item.name;
    const sig = item.signature ? ` — ${item.signature}` : "";
    lines.push(`[${item.kind}] ${qualified}${sig}`);
    if (item.description) {
      lines.push(`  ${item.description}`);
    }
    if (item.examples && item.examples.length > 0) {
      lines.push(`  Example: ${item.examples[0]}`);
    }
  }
  return lines.join("\n");
}

/**
 * Interactive API discovery for both humans (`format: "text"`, default) and coding agents /
 * tooling (`format: "json"` returning a versioned `HelpResult` object).
 *
 * Works deterministically without loading the native Rust FFI binary.
 */
export function help(topic?: string, opts?: { format?: "text" }): string;
export function help(topic: string | undefined, opts: { format: "json" }): HelpResult;
export function help(topic?: string, opts?: HelpOptions): string | HelpResult;
export function help(topic?: string, opts?: HelpOptions): string | HelpResult {
  const normalizedTopic = topic?.trim() || undefined;
  return traceCall(
    "discovery",
    "help",
    () => {
      const items: HelpItem[] = normalizedTopic
        ? HELP_ITEMS.filter((item) => matchesTopic(item, normalizedTopic))
        : [...HELP_ITEMS];

      const result: HelpResult = {
        version: HELP_SCHEMA_VERSION,
        ...(normalizedTopic ? { topic: normalizedTopic } : {}),
        items,
      };

      if (opts?.format === "json") {
        return result;
      }
      return formatHelpText(result);
    },
    { topic: normalizedTopic, format: opts?.format ?? "text" },
  );
}
