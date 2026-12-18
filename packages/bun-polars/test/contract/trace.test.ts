import { describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DataFrame, help, liveHandleCount, PointIndex } from "../../src/index.js";
import type { TraceEvent } from "../../src/trace.js";

describe("Phase 4: Opt-in BUN_POLARS_TRACE local JSONL AX call-trace", () => {
  test("disabled by default; when enabled, records discovery + execution + errorClass with zero data values", () => {
    const before = liveHandleCount();
    const dir = mkdtempSync(join(tmpdir(), "bp-trace-"));
    const traceFile = join(dir, "trace.jsonl");
    const prevEnv = process.env.BUN_POLARS_TRACE;

    try {
      // Disabled -> writes nothing
      delete process.env.BUN_POLARS_TRACE;
      help("PointIndex", { format: "json" });
      expect(existsSync(traceFile)).toBe(false);

      // Enabled -> logs discovery, execution success, and execution error
      process.env.BUN_POLARS_TRACE = traceFile;
      help("PointIndex", { format: "json" });

      using df = DataFrame.fromColumns({
        id: ["SECRET_ID_123"],
        x: new Float64Array([174.77]),
        y: new Float64Array([-41.29]),
      });
      using idx = PointIndex.fromCoords(df, { idCol: "id", xCol: "x", yCol: "y" });
      idx.nearest(new Float64Array([174.77]), new Float64Array([-41.29]));

      expect(() =>
        idx.nearest(new Float64Array([174.77, 174.78]), new Float64Array([-41.29])),
      ).toThrow();

      const raw = readFileSync(traceFile, "utf8");
      // Must never leak dataset values
      expect(raw).not.toContain("SECRET_ID_123");

      const events = raw
        .trim()
        .split("\n")
        .map((line) => JSON.parse(line) as TraceEvent);
      expect(events.length).toBe(3);
      expect(events[0].category).toBe("discovery");
      expect(events[0].api).toBe("help");
      expect(events[0].ok).toBe(true);
      expect(events[0].meta?.topic).toBe("PointIndex");

      expect(events[1].category).toBe("execution");
      expect(events[1].api).toBe("PointIndex.nearest");
      expect(events[1].ok).toBe(true);

      expect(events[2].category).toBe("execution");
      expect(events[2].api).toBe("PointIndex.nearest");
      expect(events[2].ok).toBe(false);
      expect(events[2].errorClass).toBe("Error");
      expect(events[0].sessionId).toBe(events[1].sessionId);
    } finally {
      if (prevEnv === undefined) {
        delete process.env.BUN_POLARS_TRACE;
      } else {
        process.env.BUN_POLARS_TRACE = prevEnv;
      }
      rmSync(dir, { recursive: true, force: true });
    }
    expect(liveHandleCount()).toBe(before);
  });
});
