import { afterAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DataFrame, LazyFrame, liveHandleCount } from "../../src/index";

const tempDir = mkdtempSync(join(tmpdir(), "bun-polars-io-"));

afterAll(() => {
  rmSync(tempDir, { recursive: true, force: true });
});

describe("Polars contract: I/O and streaming", () => {
  test("Parquet write (zstd), eager read (nRows/columns), lazy scan, and streaming sink", () => {
    const baseline = liveHandleCount();
    const srcPath = join(tempDir, "assets.parquet");
    const sinkPath = join(tempDir, "active_assets.parquet");

    {
      using df = DataFrame.fromColumns({
        id: new Uint32Array([1, 2, 3, 4]),
        status: ["ACTIVE", "RETIRED", "ACTIVE", null],
        length_m: [12.5, 4.0, 99.25, 0.5],
        wkb: [
          new Uint8Array([1, 1, 0, 0, 0]),
          null,
          new Uint8Array([1, 2, 0, 0, 0]),
          new Uint8Array([1, 3, 0, 0, 0]),
        ],
      });

      df.writeParquet(srcPath, { compression: "zstd" });

      using preview = DataFrame.readParquet(srcPath, { nRows: 2, columns: ["id", "status"] });
      expect(preview.height).toBe(2);
      expect(preview.columns).toEqual(["id", "status"]);
      expect(preview.row(0)).toEqual({ id: 1, status: "ACTIVE" });

      using scanned = DataFrame.scanParquet(srcPath);
      using filtered = scanned.sql(`SELECT id, length_m FROM self WHERE status = 'ACTIVE'`);
      filtered.sinkParquet(sinkPath, { compression: "zstd" });

      using sinkScan = LazyFrame.scanParquet(sinkPath);
      using streamed = sinkScan.collect({ engine: "streaming" });
      using inMemory = sinkScan.collect({ engine: "in-memory" });
      expect(streamed.height).toBe(2);
      expect(streamed.rows()).toEqual([
        { id: 1, length_m: 12.5 },
        { id: 3, length_m: 99.25 },
      ]);
      expect(inMemory.rows()).toEqual(streamed.rows());
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("CSV eager read and lazy scan with custom separator", () => {
    const baseline = liveHandleCount();
    const csvPath = join(tempDir, "pipes.tsv");
    writeFileSync(csvPath, "id\tmaterial\tdiameter\n10\tPVC\t150\n20\tPE\t200\n30\tAC\t100\n", "utf8");

    {
      using eager = DataFrame.readCsv(csvPath, { separator: "\t", nRows: 2 });
      expect(eager.height).toBe(2);
      expect(eager.columns).toEqual(["id", "material", "diameter"]);

      using lazy = DataFrame.scanCsv(csvPath, { separator: "\t" });
      using filtered = lazy.sql(`SELECT material, diameter FROM self WHERE diameter >= 150 ORDER BY diameter`);
      using collected = filtered.collect();
      expect(collected.rows()).toEqual([
        { material: "PVC", diameter: 150 },
        { material: "PE", diameter: 200 },
      ]);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("NDJSON and Arrow IPC in-memory round-trip", () => {
    const baseline = liveHandleCount();
    const ndjson = [
      JSON.stringify({ id: 1, name: "Kea", active: true }),
      JSON.stringify({ id: 2, name: "Tui", active: false }),
      JSON.stringify({ id: 3, name: null, active: true }),
    ].join("\n");

    {
      using fromNdjson = DataFrame.readNdjson(ndjson);
      expect(fromNdjson.height).toBe(3);

      const ipcBytes = fromNdjson.writeIpc();
      expect(ipcBytes.byteLength).toBeGreaterThan(0);

      using fromIpc = DataFrame.readIpc(ipcBytes);
      expect(fromIpc.height).toBe(3);
      expect(fromIpc.rows()).toEqual(fromNdjson.rows());
    }

    expect(liveHandleCount()).toBe(baseline);
  });
});
