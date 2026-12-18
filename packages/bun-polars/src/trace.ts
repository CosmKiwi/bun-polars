import { appendFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";

export type TraceCategory = "discovery" | "execution";

export interface TraceEvent {
  ts: string;
  sessionId: string;
  category: TraceCategory;
  api: string;
  ok: boolean;
  durationMs: number;
  errorClass?: string;
  meta?: Record<string, string | number | boolean | undefined>;
}

const SESSION_ID = crypto.randomUUID();
let activeDepth = 0;

function resolveTracePath(): string | null {
  const raw = process.env.BUN_POLARS_TRACE?.trim();
  if (!raw || raw === "0" || raw.toLowerCase() === "false") {
    return null;
  }
  if (raw === "1" || raw.toLowerCase() === "true") {
    return resolve(process.cwd(), ".bun-polars-trace.jsonl");
  }
  return resolve(raw);
}

function writeTraceEvent(tracePath: string, event: TraceEvent): void {
  try {
    mkdirSync(dirname(tracePath), { recursive: true });
    appendFileSync(tracePath, `${JSON.stringify(event)}\n`, "utf8");
  } catch {
    // Tracing is best-effort and must never break application execution.
  }
}

/**
 * Opt-in local JSONL AX call-trace wrapper (`BUN_POLARS_TRACE=<path|1>`).
 *
 * - Zero overhead when `BUN_POLARS_TRACE` is unset.
 * - Suppresses nested internal calls via `activeDepth` so only top-level API calls are recorded.
 * - Never records column values, row payloads, or SQL parameter values.
 */
export function traceCall<T>(
  category: TraceCategory,
  api: string,
  fn: () => T,
  meta?: Record<string, string | number | boolean | undefined>,
): T {
  const tracePath = resolveTracePath();
  if (!tracePath || activeDepth > 0) {
    return fn();
  }

  activeDepth++;
  const start = performance.now();
  try {
    const result = fn();
    const durationMs = Math.round((performance.now() - start) * 1000) / 1000;
    writeTraceEvent(tracePath, {
      ts: new Date().toISOString(),
      sessionId: SESSION_ID,
      category,
      api,
      ok: true,
      durationMs,
      ...(meta ? { meta } : {}),
    });
    return result;
  } catch (err) {
    const durationMs = Math.round((performance.now() - start) * 1000) / 1000;
    const errorClass = err instanceof Error ? err.name : typeof err;
    writeTraceEvent(tracePath, {
      ts: new Date().toISOString(),
      sessionId: SESSION_ID,
      category,
      api,
      ok: false,
      durationMs,
      errorClass,
      ...(meta ? { meta } : {}),
    });
    throw err;
  } finally {
    activeDepth--;
  }
}
