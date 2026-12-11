import { join } from "node:path";
import { DataFrame, liveHandleCount } from "../../packages/bun-polars/src/index";
import pl from "nodejs-polars";
import { DATA_DIR, timeBench, type BenchResult } from "./common";

const ordersPath = join(DATA_DIR, "orders.parquet");
const pointsPath = join(DATA_DIR, "points.parquet");

export function runBoundaryFfiSuite(): BenchResult[] {
  const results: BenchResult[] = [];
  const baselineHandles = liveHandleCount();

  // B1: Extract 1.5M numeric + UTF-8 string rows into JS/TS memory
  results.push(
    timeBench("boundary", "B1: Extract 1.5M f64 + UTF-8 to JS", "bun-polars", () => {
      using df = DataFrame.readParquet(ordersPath, {
        columns: ["o_totalprice", "o_orderpriority"],
      });
      const prices = df.getColumn("o_totalprice").toTypedArray().data as Float64Array;
      const strBufs = df.getColumn("o_orderpriority").toBinaryBuffers();
      let sum = 0;
      for (let i = 0; i < prices.length; i++) sum += prices[i];
      return { rows: prices.length, checksum: sum + strBufs.data.byteLength };
    }),
  );

  results.push(
    timeBench("boundary", "B1: Extract 1.5M f64 + UTF-8 to JS", "nodejs-polars (toArray)", () => {
      const df = pl.readParquet(ordersPath, {
        columns: ["o_totalprice", "o_orderpriority"],
      });
      const prices = df.getColumn("o_totalprice").toArray() as number[];
      const strs = df.getColumn("o_orderpriority").toArray() as string[];
      let sum = 0;
      let byteLen = 0;
      for (let i = 0; i < prices.length; i++) {
        sum += prices[i];
        byteLen += strs[i].length;
      }
      return { rows: prices.length, checksum: sum + byteLen };
    }),
  );

  results.push(
    timeBench("boundary", "B1: Extract 1.5M f64 + UTF-8 to JS", "nodejs-polars (toRecords)", () => {
      const df = pl.readParquet(ordersPath, {
        columns: ["o_totalprice", "o_orderpriority"],
      });
      const records = df.toRecords() as { o_totalprice: number; o_orderpriority: string }[];
      let sum = 0;
      let byteLen = 0;
      for (let i = 0; i < records.length; i++) {
        sum += records[i].o_totalprice;
        byteLen += records[i].o_orderpriority.length;
      }
      return { rows: records.length, checksum: sum + byteLen };
    }, 0, 1),
  );

  // B2: Extract 250k WKB binary + numeric rows to JS
  results.push(
    timeBench("boundary", "B2: Extract 250k f64 + WKB Binary", "bun-polars", () => {
      using df = DataFrame.readParquet(pointsPath, { columns: ["lon", "lat", "geom"] });
      const lon = df.getColumn("lon").toTypedArray().data as Float64Array;
      const wkb = df.getColumn("geom").toBinaryBuffers();
      let sum = 0;
      for (let i = 0; i < lon.length; i++) sum += lon[i];
      return { rows: lon.length, checksum: sum + wkb.data.byteLength };
    }),
  );

  try {
    results.push(
      timeBench("boundary", "B2: Extract 250k f64 + WKB Binary", "nodejs-polars (toArray)", () => {
        const df = pl.readParquet(pointsPath, { columns: ["lon", "lat", "geom"] });
        const lon = df.getColumn("lon").toArray() as number[];
        const geoms = df.getColumn("geom").toArray() as unknown as Uint8Array[];
        let sum = 0;
        let byteLen = 0;
        for (let i = 0; i < lon.length; i++) {
          sum += lon[i];
          byteLen += geoms[i].byteLength;
        }
        return { rows: lon.length, checksum: sum + byteLen };
      }),
    );
  } catch (err) {
    console.warn(
      `  [note] nodejs-polars failed B2 (Binary WKB column): ${err instanceof Error ? err.message : String(err)}`,
    );
  }

  // B3: 1,000 repeated parameterized queries (FFI call + handle lifecycle overhead)
  {
    const ids = new Int32Array(100);
    const vals = new Float64Array(100);
    for (let i = 0; i < 100; i++) {
      ids[i] = i;
      vals[i] = i * 1.5;
    }

    using bunSmall = DataFrame.fromColumns({ id: ids, v: vals });
    results.push(
      timeBench("boundary", "B3: 1,000x small query dispatch", "bun-polars", () => {
        let totalRows = 0;
        let sum = 0;
        for (let i = 0; i < 1000; i++) {
          const thresh = i % 50;
          using filtered = bunSmall.sql(`SELECT v FROM self WHERE id >= ${thresh}`);
          const arr = filtered.getColumn("v").toTypedArray().data as Float64Array;
          totalRows += arr.length;
          sum += arr[0];
        }
        return { rows: totalRows, checksum: sum };
      }),
    );

    const nodeSmall = pl.DataFrame({ id: Array.from(ids), v: Array.from(vals) });
    results.push(
      timeBench("boundary", "B3: 1,000x small query dispatch", "nodejs-polars", () => {
        let totalRows = 0;
        let sum = 0;
        for (let i = 0; i < 1000; i++) {
          const thresh = i % 50;
          const filtered = nodeSmall.filter(pl.col("id").gtEq(thresh)).select("v");
          const arr = filtered.getColumn("v").toArray() as number[];
          totalRows += arr.length;
          sum += arr[0];
        }
        return { rows: totalRows, checksum: sum };
      }),
    );
  }

  if (liveHandleCount() !== baselineHandles) {
    throw new Error(`Handle leak in 02-boundary-ffi: expected ${baselineHandles}, got ${liveHandleCount()}`);
  }

  return results;
}

if (import.meta.main) {
  console.log(JSON.stringify(runBoundaryFfiSuite(), null, 2));
}
