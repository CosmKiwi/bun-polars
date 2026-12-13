import { describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  BinaryView,
  DataFrame,
  LazyFrame,
  StringView,
  liveHandleCount,
} from "../../src/index";

describe("Polars contract: native scalar helpers and columnar export", () => {
  test("withHash64 matches FNV-1a 64-bit golden vectors", () => {
    const baseline = liveHandleCount();

    {
      using df = DataFrame.fromColumns({
        a: ["", "foo", "hello"],
        b: ["", "bar", null],
      });

      using hashed = df.withHash64(["a", "b"], "h64");
      const { data, dtype, validity } = hashed.getColumn("h64").toTypedArray();

      expect(dtype).toBe("u64");
      expect(validity).toBeUndefined();
      expect(data).toBeInstanceOf(BigUint64Array);
      const vals = data as BigUint64Array;
      // FNV-1a 64-bit("") == 0xcbf29ce484222325
      expect(vals[0]).toBe(0xcbf29ce484222325n);
      // FNV-1a 64-bit("foobar") == 0x85944171f73967e8
      expect(vals[1]).toBe(0x85944171f73967e8n);
      expect(vals[2]).not.toBe(0n);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("withUnixDate encodes YYYYMMDD and (year << 4) | month across epoch and ISO inputs", () => {
    const baseline = liveHandleCount();

    {
      using df = DataFrame.fromColumns({
        ts_sec: [0n, 1709208000n, 1709208000000n, null],
        iso: ["1970-01-01", "2024-02-29T12:00:00Z", "2026-12-10", null],
      });

      using d1 = df.withUnixDate("ts_sec", "ymd", "yyyymmdd");
      using d2 = d1.withUnixDate("iso", "ym", "year_month");

      const ymd = d2.getColumn("ymd").toTypedArray();
      expect(ymd.dtype).toBe("u32");
      expect(Array.from(ymd.data as Uint32Array)).toEqual([19700101, 20240229, 20240229, 0]);
      expect(Array.from(ymd.validity!)).toEqual([1, 1, 1, 0]);

      const ym = d2.getColumn("ym").toTypedArray({ fillNull: 0 });
      expect(ym.validity).toBeUndefined();
      expect(Array.from(ym.data as Uint32Array)).toEqual([
        (1970 << 4) | 1,
        (2024 << 4) | 2,
        (2026 << 4) | 12,
        0,
      ]);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("toTypedArray and toBinaryBuffers rechunk concatenated frames cleanly", () => {
    const baseline = liveHandleCount();

    {
      using part1 = DataFrame.fromColumns({
        v: [1.5, null],
        flag: [true, null],
        name: ["alpha", null],
        wkb: [new Uint8Array([0x01, 0x02]), null],
      });
      using part2 = DataFrame.fromColumns({
        v: [3.25, 4.0],
        flag: [false, true],
        name: ["beta", "gamma"],
        wkb: [new Uint8Array([0xaa, 0xbb, 0xcc]), new Uint8Array([0xff])],
      });

      using combined = DataFrame.concat([part1, part2], { how: "vertical" });

      const vCol = combined.getColumn("v").toTypedArray();
      expect(Array.from(vCol.data as Float64Array)).toEqual([1.5, 0, 3.25, 4.0]);
      expect(Array.from(vCol.validity!)).toEqual([1, 0, 1, 1]);

      const vFilled = combined.getColumn("v").toTypedArray({ fillNull: -1 });
      expect(vFilled.validity).toBeUndefined();
      expect(Array.from(vFilled.data as Float64Array)).toEqual([1.5, -1, 3.25, 4.0]);

      const flagCol = combined.getColumn("flag").toTypedArray();
      expect(flagCol.dtype).toBe("bool");
      expect(Array.from(flagCol.data as Uint8Array)).toEqual([1, 0, 0, 1]);
      expect(Array.from(flagCol.validity!)).toEqual([1, 0, 1, 1]);

      const nameBufs = combined.getColumn("name").toBinaryBuffers();
      expect(nameBufs.isUtf8).toBe(true);
      expect(Array.from(nameBufs.offsets as Uint32Array)).toEqual([0, 5, 5, 9, 14]);
      expect(new TextDecoder().decode(nameBufs.data)).toBe("alphabetagamma");
      expect(Array.from(nameBufs.validity!)).toEqual([1, 0, 1, 1]);

      const wkbBufs = combined.getColumn("wkb").toBinaryBuffers();
      expect(wkbBufs.isUtf8).toBe(false);
      expect(Array.from(wkbBufs.offsets as Uint32Array)).toEqual([0, 2, 2, 5, 6]);
      expect(Array.from(wkbBufs.data)).toEqual([0x01, 0x02, 0xaa, 0xbb, 0xcc, 0xff]);
      expect(Array.from(wkbBufs.validity!)).toEqual([1, 0, 1, 1]);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("iterBatches streams slices with automatic handle disposal", () => {
    const baseline = liveHandleCount();

    {
      using df = DataFrame.fromColumns({
        id: new Uint32Array([0, 1, 2, 3, 4, 5, 6]),
      });

      const batchSizes: number[] = [];
      const seen: number[] = [];
      for (const batch of df.iterBatches(3)) {
        batchSizes.push(batch.height);
        const col = batch.getColumn("id").toTypedArray();
        seen.push(...Array.from(col.data as Uint32Array));
      }

      expect(batchSizes).toEqual([3, 3, 1]);
      expect(seen).toEqual([0, 1, 2, 3, 4, 5, 6]);
      // Only `df` itself should remain live inside this block
      expect(liveHandleCount()).toBe(baseline + 1);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("StringView, BinaryView, df.toColumnar(), CsvOptions.allStrings, and LazyFrame.columns/schema", () => {
    const baseline = liveHandleCount();
    const dir = mkdtempSync(join(tmpdir(), "bun-polars-dx-"));
    const csvPath = join(dir, "mixed.csv");

    try {
      // Mixed alphanumeric column (`unit`: "1", "2", "G02") would fail numeric inference without allStrings
      writeFileSync(csvPath, "id,unit,label\n1,10,alpha\n2,,beta\n3,G02,gamma\n", "utf8");

      const cols = (() => {
        using lf = LazyFrame.scanCsv(csvPath, { allStrings: true });
        expect(lf.columns).toEqual(["id", "unit", "label"]);
        expect(lf.schema).toEqual({ id: "String", unit: "String", label: "String" });

        using df = lf.collect();
        return df.toColumnar();
      })();

      // Native handles are already freed while extracted views stay valid
      expect(liveHandleCount()).toBe(baseline);

      const unitView = cols.unit as StringView;
      expect(unitView).toBeInstanceOf(StringView);
      expect(unitView.length).toBe(3);
      expect(unitView.get(0)).toBe("10");
      expect(unitView.get(1)).toBeNull();
      expect(unitView.getOrEmpty(1)).toBe("");
      expect(unitView.get(2)).toBe("G02");
      expect(new TextDecoder().decode(unitView.bytes(2)!)).toBe("G02");
      expect(unitView.bytes(1)).toBeNull();
      expect(unitView.equals(0, 0)).toBe(true);
      expect(unitView.equals(0, 2)).toBe(false);
      expect(unitView.equals(1, 1)).toBe(true);
      expect(unitView.equals(0, 1)).toBe(false);
      expect(unitView.byteAt(2, 0)).toBe("G".charCodeAt(0));
      expect(unitView.byteAt(1, 0)).toBe(-1);
      expect(unitView.byteAt(2, 99)).toBe(-1);

      // Mixed numeric + Binary + String in toColumnar()
      {
        using df = DataFrame.fromColumns({
          n: new Int32Array([7, 8]),
          b: [new Uint8Array([1, 2]), null],
          s: ["hi", "there"],
        });
        const c = df.toColumnar(["n", "b"]);
        expect(Object.keys(c)).toEqual(["n", "b"]);
        expect(c.b).toBeInstanceOf(BinaryView);
        expect(Array.from((c.b as BinaryView).bytes(0)!)).toEqual([1, 2]);
        expect((c.b as BinaryView).bytes(1)).toBeNull();
      }

      expect(liveHandleCount()).toBe(baseline);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
