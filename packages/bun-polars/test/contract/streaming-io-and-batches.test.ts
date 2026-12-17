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

  test("LazyFrame.iterBatches() adversarial lifecycle: rapid early-break shutdown, parent dispose, interleaved generators, manual batch dispose, and mid-stream SQL error", () => {
    const before = liveHandleCount();
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "bp-batches-adv-"));
    try {
      const pqPath = path.join(tmpDir, "big.parquet");
      const n = 20_000;
      {
        using df = DataFrame.fromColumns({
          id: new Int32Array(Array.from({ length: n }, (_, i) => i)),
          raw: Array.from({ length: n }, (_, i) => (i === 15_000 ? "NOT_AN_INT" : String(i))),
        });
        df.writeParquet(pqPath, { rowGroupSize: 2_000 });
      }

      // 1. 20x rapid early-break streams -> verifies worker threads shut down cleanly every time
      {
        using lf = LazyFrame.scanParquet(pqPath);
        for (let iter = 0; iter < 20; iter++) {
          for (const batch of lf.iterBatches({ batchSize: 1_000 })) {
            expect(batch.height).toBeGreaterThan(0);
            break;
          }
        }
      }
      expect(liveHandleCount()).toBe(before);

      // 2. Disposing parent LazyFrame mid-stream + manual batch.dispose() inside loop body
      {
        const lf = LazyFrame.scanParquet(pqPath);
        const gen = lf.iterBatches({ batchSize: 2_000 });
        const first = gen.next();
        expect(first.done).toBe(false);
        expect(first.value!.height).toBeGreaterThan(0);
        first.value!.dispose(); // manual dispose; generator's next/finally double-dispose must be a no-op
        lf.dispose(); // dispose parent while stream is still live!

        const second = gen.next();
        expect(second.done).toBe(false);
        expect(second.value!.height).toBeGreaterThan(0);
        gen.return(); // early close via generator.return()
      }
      expect(liveHandleCount()).toBe(before);

      // 3. Interleaved concurrent generators stepping out of order
      {
        using lf = LazyFrame.scanParquet(pqPath);
        const g1 = lf.iterBatches({ batchSize: 2_000 });
        const g2 = lf.iterBatches({ batchSize: 2_000 });
        try {
          expect(g1.next().done).toBe(false);
          expect(g2.next().done).toBe(false);
          g1.return();
          expect(g2.next().done).toBe(false);
        } finally {
          g1.return();
          g2.return();
        }
      }
      expect(liveHandleCount()).toBe(before);

      // 4. Mid-stream native SQL error (CAST failure on row 15,000) propagates cleanly with zero handle leaks
      {
        using lf = LazyFrame.scanParquet(pqPath);
        using badSql = lf.sql("SELECT CAST(raw AS INTEGER) AS num FROM self");
        expect(() => {
          for (const _batch of badSql.iterBatches({ batchSize: 2_000 })) {
            // consume until native cast fails
          }
        }).toThrow();
      }
      expect(liveHandleCount()).toBe(before);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
