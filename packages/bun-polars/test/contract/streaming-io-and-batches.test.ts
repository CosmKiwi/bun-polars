import { describe, expect, test } from "bun:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DataFrame, LazyFrame, liveHandleCount } from "../../src/index.js";

describe("Phase 2 Sub-milestones 5 & 6: scanNdjson, sinkCsv, sinkNdjson, and out-of-core LazyFrame.iterBatches()", () => {
  test("LazyFrame.sinkCsv() and LazyFrame.sinkNdjson() -> LazyFrame.scanNdjson() round-trip cleanly", () => {
    const before = liveHandleCount();
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "bp-sinks-"));
    try {
      const csvPath = path.join(tmpDir, "out.psv");
      const ndjsonPath = path.join(tmpDir, "out.ndjson");

      using df = DataFrame.fromColumns({
        id: new Int32Array([1, 2, 3, 4]),
        name: ["alpha", "beta", "gamma", "delta"],
        score: new Float64Array([10.5, 20.0, 30.5, 40.0]),
      });
      using lf = df.lazy();

      // 1. sinkCsv with custom pipe separator -> scanCsv round-trip
      lf.sinkCsv(csvPath, { separator: "|", includeHeader: true });
      using csvLf = LazyFrame.scanCsv(csvPath, { separator: "|" });
      using csvBack = csvLf.collect({ engine: "in-memory" });
      expect(csvBack.height).toBe(4);
      expect(csvBack.getColumn("name").get(2)).toBe("gamma");

      // 2. sinkNdjson -> scanNdjson round-trip + lazy schema + SQL filter
      lf.sinkNdjson(ndjsonPath);
      using ndLf = LazyFrame.scanNdjson(ndjsonPath);
      expect(ndLf.columns).toEqual(["id", "name", "score"]);
      using ndSql = ndLf.sql("SELECT id, name FROM self WHERE score >= 25 ORDER BY id");
      using ndFiltered = ndSql.collect({ engine: "in-memory" });
      expect(ndFiltered.toRows()).toEqual([
        { id: "3", name: "gamma" },
        { id: "4", name: "delta" },
      ]);

      ndFiltered.dispose();
      ndSql.dispose();
      ndLf.dispose();
      csvBack.dispose();
      csvLf.dispose();
      lf.dispose();
      df.dispose();
      expect(liveHandleCount()).toBe(before);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  test("LazyFrame.iterBatches() streams out-of-core with exact parity, early break cancellation, and exception cleanup", () => {
    const before = liveHandleCount();
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "bp-batches-"));
    try {
      const pqPath = path.join(tmpDir, "rows.parquet");
      const n = 5_500;
      const ids = new Int32Array(Array.from({ length: n }, (_, i) => i + 1));
      const expectedSum = (n * (n + 1)) / 2;

      {
        using df = DataFrame.fromColumns({ id: ids });
        df.writeParquet(pqPath, { rowGroupSize: 1_000 });
      }

      using lf = LazyFrame.scanParquet(pqPath);

      // 1. Full iteration -> exact row count & sum parity
      let totalRows = 0;
      let totalSum = 0;
      let batchCount = 0;
      for (const batch of lf.iterBatches({ batchSize: 1_000 })) {
        batchCount++;
        totalRows += batch.height;
        const arr = batch.getTypedArray("id").data as Int32Array;
        for (let i = 0; i < arr.length; i++) totalSum += arr[i];
      }
      expect(totalRows).toBe(n);
      expect(totalSum).toBe(expectedSum);
      expect(batchCount).toBeGreaterThanOrEqual(2);

      // 2. Early break termination -> immediately cancels worker and leaks zero handles
      let earlyBatches = 0;
      for (const batch of lf.iterBatches({ batchSize: 500 })) {
        earlyBatches++;
        expect(batch.height).toBeGreaterThan(0);
        if (earlyBatches === 2) break;
      }
      expect(earlyBatches).toBe(2);

      // 3. Exception thrown inside loop body -> cleans up batch and stream handle
      expect(() => {
        for (const batch of lf.iterBatches({ batchSize: 500 })) {
          expect(batch.height).toBeGreaterThan(0);
          throw new Error("boom-mid-stream");
        }
      }).toThrow("boom-mid-stream");

      // 4. Repeated iteration on the same LazyFrame still works cleanly
      let secondPassRows = 0;
      for (const batch of lf.iterBatches({ batchSize: 2_000 })) {
        secondPassRows += batch.height;
      }
      expect(secondPassRows).toBe(n);

      lf.dispose();
      expect(liveHandleCount()).toBe(before);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
