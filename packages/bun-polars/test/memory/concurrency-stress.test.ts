import { describe, expect, test } from "bun:test";
import { DataFrame, liveHandleCount } from "../../src/index";

describe("FFI lifecycle, concurrency, and memory stress (0.2.0 Milestone 1)", () => {
  test("multi-Worker concurrent SQL, SpatialIndex, and NetworkGraph execution", async () => {
    const baseline = liveHandleCount();
    const numWorkers = 4;
    const iterationsPerWorker = 20;

    const results = await Promise.all(
      Array.from({ length: numWorkers }, (_, workerId) => {
        return new Promise<{ ok: boolean; workerId: number; checksum?: number; error?: string }>(
          (resolve, reject) => {
            const worker = new Worker(new URL("./stress-worker.ts", import.meta.url).href);
            worker.onmessage = (event) => {
              worker.terminate();
              resolve(event.data);
            };
            worker.onerror = (err) => {
              worker.terminate();
              reject(err);
            };
            worker.postMessage({ workerId, iterations: iterationsPerWorker });
          },
        );
      }),
    );

    for (const res of results) {
      if (!res.ok) {
        throw new Error(`worker ${res.workerId} failed: ${res.error}`);
      }
      expect(res.ok).toBe(true);
      // Each iteration sums [20, 30, 40, 50 + workerId] = 140 + workerId
      expect(res.checksum).toBe((140 + res.workerId) * iterationsPerWorker);
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });

  test("repeated allocate/sql/extract/dispose stress loop leaks zero handles and keeps RSS bounded", () => {
    const baseline = liveHandleCount();
    const rssBefore = process.memoryUsage().rss;

    for (let i = 0; i < 400; i++) {
      using df = DataFrame.fromColumns({
        id: new Int32Array([i, i + 1, i + 2, i + 3]),
        val: new Float64Array([1.5, 2.5, 3.5, 4.5]),
      });
      using res = df.sql("SELECT SUM(val) AS s FROM self");
      const { data } = res.getColumn("s").toTypedArray();
      expect(data[0]).toBe(12);
    }

    const rssAfter = process.memoryUsage().rss;
    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
    // Guard against runaway leaks (allow generous 128 MB ceiling for GC/allocator variance)
    expect(rssAfter - rssBefore).toBeLessThan(128 * 1024 * 1024);
  });

  test("large-payload UTF-8 toBinaryBuffers() and iterBatches() leave zero leaked handles", () => {
    const baseline = liveHandleCount();
    const rowCount = 20_000;
    const payload = "x".repeat(256);
    const texts: string[] = new Array(rowCount);
    for (let i = 0; i < rowCount; i++) {
      texts[i] = `${i.toString().padStart(6, "0")}:${payload}`;
    }

    {
      using df = DataFrame.fromColumns({
        id: Int32Array.from({ length: rowCount }, (_, i) => i),
        text: texts,
      });

      const packed = df.getColumn("text").toBinaryBuffers();
      expect(packed.isUtf8).toBe(true);
      expect(packed.offsets.length).toBe(rowCount + 1);
      const firstLen = Number(packed.offsets[1]) - Number(packed.offsets[0]);
      expect(firstLen).toBe(6 + 1 + 256);
      expect(packed.data.byteLength).toBe(rowCount * (6 + 1 + 256));

      let batchedRows = 0;
      for (const batch of df.iterBatches(4_000)) {
        const b = batch.getColumn("text").toBinaryBuffers();
        batchedRows += b.offsets.length - 1;
      }
      expect(batchedRows).toBe(rowCount);
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });

  test("interleaved error, double-dispose, and stale-handle recovery under load", () => {
    const baseline = liveHandleCount();

    for (let i = 0; i < 40; i++) {
      const df = DataFrame.fromColumns({ a: new Int32Array([1, 2, 3]) });

      // Malformed SQL must propagate a clean error and leak zero handles
      expect(() => df.sql("SELECT * FROM nonexistent_table_xyz")).toThrow();

      // Valid SQL immediately after an error must succeed
      using ok = df.sql("SELECT SUM(a) AS s FROM self");
      expect(ok.row(0).s).toBe(6);

      // Double-dispose is safe and subsequent access throws
      df.dispose();
      df.dispose();
      expect(() => df.height).toThrow(/disposed/i);
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });
});
