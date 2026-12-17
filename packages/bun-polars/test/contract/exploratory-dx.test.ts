import { describe, expect, test } from "bun:test";
import { DataFrame, LazyFrame, help, liveHandleCount } from "../../src/index.js";

describe("Phase 1 (0.2.3) Exploratory & AI-Native DX", () => {
  test("df.toRows() defaults to jsonSafe: true and preserves Int64 precision, ISO dates, nulls, and binary previews", () => {
    const before = liveHandleCount();
    const big = 9007199254740993n; // > Number.MAX_SAFE_INTEGER
    const rawBin = new Uint8Array([0xde, 0xad, 0xbe, 0xef]);

    using base = DataFrame.fromColumns({
      id: new BigInt64Array([big, -42n, 0n]),
      score: {
        data: new Float64Array([1.5, Number.NaN, Number.POSITIVE_INFINITY]),
        validity: new Uint8Array([1, 1, 1]),
      },
      flag: {
        data: new Uint8Array([1, 0, 0]),
        validity: new Uint8Array([1, 1, 0]),
      },
      label: ["alpha", null, "gamma"],
      payload: [rawBin, null, new Uint8Array([1, 2])],
    });

    using withDates = base.sql(`
      SELECT
        id,
        score,
        CAST(flag AS BOOLEAN) AS flag,
        label,
        payload,
        CAST('2026-03-15' AS DATE) AS dt,
        CAST('2026-03-15T12:34:56' AS TIMESTAMP) AS ts
      FROM self
    `);

    // 1. Default jsonSafe: true
    const safeRows = withDates.toRows();
    expect(safeRows.length).toBe(3);
    expect(() => JSON.stringify(safeRows)).not.toThrow();
    expect(safeRows[0].id).toBe("9007199254740993");
    expect(safeRows[1].id).toBe("-42");
    expect(safeRows[0].score).toBe(1.5);
    expect(safeRows[1].score).toBeNull(); // NaN -> null
    expect(safeRows[2].score).toBeNull(); // Infinity -> null
    expect(safeRows[0].flag).toBe(true);
    expect(safeRows[1].flag).toBe(false);
    expect(safeRows[2].flag).toBeNull();
    expect(safeRows[0].label).toBe("alpha");
    expect(safeRows[1].label).toBeNull();
    expect(safeRows[0].payload).toBe("<Binary 4 bytes>");
    expect(safeRows[1].payload).toBeNull();
    expect(safeRows[0].dt).toBe("2026-03-15");
    expect(String(safeRows[0].ts)).toStartWith("2026-03-15T12:34:56");

    // 2. Explicit jsonSafe: false preserves native bigint, NaN/Infinity, and owned Uint8Array copy
    const rawRows = withDates.toRows({ offset: 0, limit: 2, jsonSafe: false });
    expect(rawRows.length).toBe(2);
    expect(rawRows[0].id).toBe(big);
    expect(Number.isNaN(rawRows[1].score as number)).toBe(true);
    expect(rawRows[0].payload).toBeInstanceOf(Uint8Array);
    expect(Array.from(rawRows[0].payload as Uint8Array)).toEqual([0xde, 0xad, 0xbe, 0xef]);

    // 3. Slice bounds & edge cases
    expect(withDates.toRows({ offset: 1, limit: 1 }).length).toBe(1);
    expect(withDates.toRows({ offset: 1, limit: 1 })[0].id).toBe("-42");
    expect(withDates.toRows({ limit: 0 })).toEqual([]);
    expect(withDates.toRows({ offset: 99 })).toEqual([]);
    expect(() => withDates.toRows({ offset: -1 })).toThrow(RangeError);
    expect(() => withDates.toRows({ limit: -1 })).toThrow(RangeError);

    withDates.dispose();
    base.dispose();
    expect(liveHandleCount()).toBe(before);
  });

  test("df.toString(), df.show(), and Bun.inspect(df) share Polars-style formatter and respect limits", () => {
    using df = DataFrame.fromColumns({
      id: new Int32Array(Array.from({ length: 25 }, (_, i) => i)),
      text: Array.from({ length: 25 }, (_, i) =>
        i === 0 ? "a-very-long-utf8-string-with-macrons-Ōhāriu-Wānaka-1234567890" : i === 1 ? null : `row-${i}`,
      ),
      bin: Array.from({ length: 25 }, () => new Uint8Array([1, 2, 3])),
    });

    const table = df.toString({ maxRows: 4, maxColWidth: 16 });
    expect(table).toContain("shape: (25, 3)");
    expect(table).toContain("i32");
    expect(table).toContain("str");
    expect(table).toContain("binary");
    expect(table).toContain("…"); // head/tail ellipsis + UTF-8 truncation
    expect(table).toContain("null");
    expect(table).toContain("<Binary 3 bytes>");

    // show() returns `this` for chaining
    const origLog = console.log;
    let printed = "";
    console.log = (msg?: unknown) => {
      printed = String(msg ?? "");
    };
    try {
      const chained = df.show(4);
      expect(chained).toBe(df);
      expect(printed).toContain("shape: (25, 3)");
    } finally {
      console.log = origLog;
    }

    // Bun.inspect delegates to the same formatter, including disposed state
    const inspected = Bun.inspect(df);
    expect(inspected).toContain("shape: (25, 3)");
    df.dispose();
    expect(Bun.inspect(df)).toBe("DataFrame [disposed]");
  });

  test("col.get(i) and typed extractors (getStringView, getBinaryView, getTypedArray) enforce strict contracts", () => {
    const before = liveHandleCount();
    using df = DataFrame.fromColumns({
      n: { data: new Int32Array([10, 0, 30]), validity: new Uint8Array([1, 1, 0]) },
      big: new BigInt64Array([1n, 2n, 3n]),
      s: ["first", "", null],
      b: [new Uint8Array([7, 8]), null, new Uint8Array([9])],
    });

    const colN = df.getColumn("n");
    expect(colN.get(0)).toBe(10);
    expect(colN.get(1)).toBe(0); // distinct from null
    expect(colN.get(2)).toBeNull();
    expect(colN.get(-1)).toBeNull();
    expect(colN.get(-3)).toBe(10);
    expect(() => colN.get(3)).toThrow(RangeError);
    expect(() => colN.get(-4)).toThrow(RangeError);
    expect(() => colN.get(0.5)).toThrow(RangeError);

    expect(df.getColumn("big").get(2)).toBe(3n);
    expect(df.getColumn("s").get(0)).toBe("first");
    expect(df.getColumn("s").get(1)).toBe(""); // distinct from null
    expect(df.getColumn("s").get(2)).toBeNull();

    const binCopy = df.getColumn("b").get(0);
    expect(binCopy).toBeInstanceOf(Uint8Array);
    expect(Array.from(binCopy as Uint8Array)).toEqual([7, 8]);
    expect(df.getColumn("b").get(1)).toBeNull();

    // Typed extractors
    const sv = df.getStringView("s");
    expect(sv.get(0)).toBe("first");
    const bv = df.getBinaryView("b");
    expect(bv.bytes(2)?.[0]).toBe(9);
    const ta = df.getTypedArray("n");
    expect(ta.data).toBeInstanceOf(Int32Array);

    // Mismatched dtypes throw TypeError (no silent conversion)
    expect(() => df.getStringView("n")).toThrow(TypeError);
    expect(() => df.getBinaryView("s")).toThrow(TypeError);
    expect(() => df.getTypedArray("s")).toThrow(TypeError);
    expect(() => df.getTypedArray("b")).toThrow(TypeError);

    df.dispose();
    expect(liveHandleCount()).toBe(before);
  });

  test("help(), df.help(), and lf.help() return versioned JSON and human-readable text", () => {
    const all = help(undefined, { format: "json" });
    expect(all.version).toBe("1.0");
    expect(all.items.length).toBeGreaterThan(40);

    const toRowsHelp = help("DataFrame.toRows", { format: "json" });
    expect(toRowsHelp.topic).toBe("DataFrame.toRows");
    expect(toRowsHelp.items.some((i) => i.owner === "DataFrame" && i.name === "toRows")).toBe(true);

    const text = help("toRows");
    expect(text).toContain("DataFrame.toRows");
    expect(text).toContain("Example:");

    using df = DataFrame.fromColumns({ a: new Int32Array([1]) });
    const dfJson = df.help("show", { format: "json" });
    expect(dfJson.items.some((i) => i.owner === "DataFrame" && i.name === "show")).toBe(true);

    using lf = df.lazy();
    const lfJson = lf.help("collect", { format: "json" });
    expect(lfJson.items.some((i) => i.owner === "LazyFrame" && i.name === "collect")).toBe(true);
  });

  test("help.ts runs deterministically without loading the native FFI binary", () => {
    const proc = Bun.spawnSync(
      [
        "bun",
        "-e",
        'import { help } from "./packages/bun-polars/src/help.ts"; const r = help("toRows", { format: "json" }); console.log(JSON.stringify({ v: r.version, n: r.items.length }));',
      ],
      {
        env: { ...process.env, BUN_POLARS_LIB_PATH: "/nonexistent/libbun_polars_ffi.missing" },
        stdout: "pipe",
        stderr: "pipe",
      },
    );
    expect(proc.exitCode).toBe(0);
    const parsed = JSON.parse(new TextDecoder().decode(proc.stdout).trim()) as {
      v: string;
      n: number;
    };
    expect(parsed.v).toBe("1.0");
    expect(parsed.n).toBeGreaterThan(0);
  });

  test("pre-tag checks: datetime units/UTC, binary buffer ownership after dispose, disposed formatter, and all-dtype col.get()", async () => {
    const { formatDatetimeTicks, formatDateDays } = await import("../../src/scalar.js");

    // 1. Datetime serialization: ms, μs, ns, tz-aware, and pre-1970 negative ticks (always UTC, no local-time shift)
    expect(formatDateDays(0)).toBe("1970-01-01");
    expect(formatDateDays(-1)).toBe("1969-12-31");
    expect(formatDatetimeTicks(1_700_000_000_123n, "datetime[ms]")).toBe("2023-11-14T22:13:20.123Z");
    expect(formatDatetimeTicks(1_700_000_000_123_456n, "datetime[μs]")).toBe("2023-11-14T22:13:20.123Z");
    expect(formatDatetimeTicks(1_700_000_000_123_456_789n, "datetime[ns]")).toBe("2023-11-14T22:13:20.123Z");
    expect(formatDatetimeTicks(1_700_000_000_000_000n, "datetime[μs, Pacific/Auckland]")).toBe(
      "2023-11-14T22:13:20.000Z",
    );
    expect(formatDatetimeTicks(-1_000n, "datetime[μs]")).toBe("1969-12-31T23:59:59.999Z");

    // 2. Binary ownership: jsonSafe: false and col.get() return independently owned copies valid after df.dispose()
    const dfBin = DataFrame.fromColumns({
      b: [new Uint8Array([1, 2, 3]), new Uint8Array([4, 5, 6])],
    });
    const rows = dfBin.toRows({ jsonSafe: false });
    const row0Bin = rows[0].b as Uint8Array;
    const row1Bin = rows[1].b as Uint8Array;
    const col0Bin = dfBin.getColumn("b").get(0) as Uint8Array;
    // Independent ArrayBuffers (mutating one never mutates another)
    row0Bin[0] = 99;
    expect(col0Bin[0]).toBe(1);
    expect(row1Bin[0]).toBe(4);
    expect(row0Bin.buffer).not.toBe(row1Bin.buffer);
    dfBin.dispose();
    // Still readable after native DataFrame is disposed
    expect(Array.from(col0Bin)).toEqual([1, 2, 3]);
    expect(Array.from(row1Bin)).toEqual([4, 5, 6]);

    // 3. Formatter disposal: toString(), show(), and Bun.inspect() never touch native methods or throw
    expect(dfBin.toString()).toBe("DataFrame [disposed]");
    expect(Bun.inspect(dfBin)).toBe("DataFrame [disposed]");
    const origLog = console.log;
    let disposedPrint = "";
    console.log = (msg?: unknown) => {
      disposedPrint = String(msg ?? "");
    };
    try {
      expect(dfBin.show()).toBe(dfBin);
      expect(disposedPrint).toBe("DataFrame [disposed]");
    } finally {
      console.log = origLog;
    }

    // 4. Scalar extraction consistency across numeric, boolean, date, datetime, string, binary
    using allTypes = DataFrame.fromColumns({
      u8: { data: new Uint8Array([0, 255]), validity: new Uint8Array([1, 0]) },
      u32: { data: new Uint32Array([0, 42]), validity: new Uint8Array([1, 0]) },
      u64: { data: new BigUint64Array([0n, 99n]), validity: new Uint8Array([1, 0]) },
      f32: { data: new Float32Array([0.5, 1.5]), validity: new Uint8Array([1, 0]) },
      f64: { data: new Float64Array([0, 2.5]), validity: new Uint8Array([1, 0]) },
      boolSrc: { data: new Uint8Array([0, 1]), validity: new Uint8Array([1, 0]) },
    }).sql(`
      SELECT
        u8, u32, u64, f32, f64,
        CAST(boolSrc AS BOOLEAN) AS b,
        CASE WHEN u8 IS NOT NULL THEN CAST('2026-01-01' AS DATE) ELSE NULL END AS dt,
        CASE WHEN u8 IS NOT NULL THEN CAST('2026-01-01T00:00:00' AS TIMESTAMP) ELSE NULL END AS ts
      FROM self
    `);

    expect(allTypes.getColumn("u8").get(0)).toBe(0);
    expect(allTypes.getColumn("u8").get(-1)).toBeNull();
    expect(allTypes.getColumn("u32").get(0)).toBe(0);
    expect(allTypes.getColumn("u32").get(-1)).toBeNull();
    expect(allTypes.getColumn("u64").get(0)).toBe(0n);
    expect(allTypes.getColumn("u64").get(-1)).toBeNull();
    expect(allTypes.getColumn("f32").get(0)).toBe(0.5);
    expect(allTypes.getColumn("f32").get(-1)).toBeNull();
    expect(allTypes.getColumn("f64").get(0)).toBe(0);
    expect(allTypes.getColumn("f64").get(-1)).toBeNull();
    expect(allTypes.getColumn("b").get(0)).toBe(false);
    expect(allTypes.getColumn("b").get(-1)).toBeNull();
    expect(typeof allTypes.getColumn("dt").get(0)).toBe("number");
    expect(allTypes.getColumn("dt").get(-1)).toBeNull();
    expect(typeof allTypes.getColumn("ts").get(0)).toBe("bigint");
    expect(allTypes.getColumn("ts").get(-1)).toBeNull();
    expect(() => allTypes.getColumn("b").get(2)).toThrow(RangeError);
    expect(() => allTypes.getColumn("b").get(-3)).toThrow(RangeError);
  });
});
