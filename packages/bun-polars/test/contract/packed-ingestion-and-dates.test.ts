import { describe, expect, test } from "bun:test";
import { DataFrame, liveHandleCount } from "../../src/index.js";

describe("Phase 2 Sub-milestone 4: Packed binary/UTF-8 ingestion and expanded withUnixDate()", () => {
  test("DataFrame.fromColumns() ingests packed UTF-8 and packed Binary buffers with zero per-row JS objects", () => {
    const before = liveHandleCount();
    const enc = new TextEncoder();
    const s0 = enc.encode("Ōhāriu");
    const s2 = enc.encode("Wānaka");
    const strData = new Uint8Array(s0.byteLength + s2.byteLength);
    strData.set(s0, 0);
    strData.set(s2, s0.byteLength);
    const strOffsets = new Uint32Array([0, s0.byteLength, s0.byteLength, strData.byteLength]);
    const strValidity = new Uint8Array([1, 0, 1]);

    const binData = new Uint8Array([0x01, 0x02, 0xaa, 0xbb, 0xcc]);
    const binOffsets = new Uint32Array([0, 2, 2, 5]);
    const binValidity = new Uint8Array([1, 0, 1]);

    using df = DataFrame.fromColumns({
      place: { offsets: strOffsets, data: strData, validity: strValidity, isUtf8: true },
      wkb: { offsets: binOffsets, data: binData, validity: binValidity, isUtf8: false },
    });

    expect(df.schema).toEqual({ place: "String", wkb: "Binary" });
    const sv = df.getStringView("place");
    expect(sv.get(0)).toBe("Ōhāriu");
    expect(sv.get(1)).toBeNull();
    expect(sv.get(2)).toBe("Wānaka");

    const bv = df.getBinaryView("wkb");
    expect(Array.from(bv.bytes(0)!)).toEqual([0x01, 0x02]);
    expect(bv.bytes(1)).toBeNull();
    expect(Array.from(bv.bytes(2)!)).toEqual([0xaa, 0xbb, 0xcc]);

    df.dispose();
    expect(liveHandleCount()).toBe(before);
  });

  test("DataFrame.fromColumns() packed ingestion rejects malformed offsets, validity mismatch, and invalid UTF-8", () => {
    // Non-zero first offset
    expect(() =>
      DataFrame.fromColumns({
        a: { offsets: new Uint32Array([1, 2]), data: new Uint8Array([65, 66]), isUtf8: true },
      }),
    ).toThrow(/offsets\[0\] must be 0/);

    // Non-monotonic offsets (even on a null row)
    expect(() =>
      DataFrame.fromColumns({
        a: {
          offsets: new Uint32Array([0, 2, 1]),
          data: new Uint8Array([65, 66]),
          validity: new Uint8Array([1, 0]),
          isUtf8: false,
        },
      }),
    ).toThrow(/invalid slice offsets/);

    // Out-of-bounds offset
    expect(() =>
      DataFrame.fromColumns({
        a: { offsets: new Uint32Array([0, 10]), data: new Uint8Array([1, 2]), isUtf8: false },
      }),
    ).toThrow(/invalid slice offsets/);

    // Invalid UTF-8 when isUtf8: true
    expect(() =>
      DataFrame.fromColumns({
        a: { offsets: new Uint32Array([0, 2]), data: new Uint8Array([0xff, 0xfe]), isUtf8: true },
      }),
    ).toThrow(/invalid UTF-8/);

    // Validity length mismatch
    expect(() =>
      DataFrame.fromColumns({
        a: {
          offsets: new Uint32Array([0, 1, 2]),
          data: new Uint8Array([65, 66]),
          validity: new Uint8Array([1]),
          isUtf8: true,
        },
      }),
    ).toThrow(RangeError);
  });

  test("withUnixDate() supports yyyymmdd_str, year_month_u16, year, epoch 0, blanks, and explicit inputFormat", () => {
    using df = DataFrame.fromColumns({
      raw: [
        "0",
        "20240101",
        "2026-12-10T18:10:55Z",
        "1709208000000",
        "",
        "   ",
        null,
      ],
    });

    using dStr = df.withUnixDate("raw", "ymd_str", "yyyymmdd_str");
    expect(dStr.schema.ymd_str).toBe("String");
    expect(dStr.getColumn("ymd_str").get(0)).toBe("19700101");
    expect(dStr.getColumn("ymd_str").get(1)).toBe("20240101");
    expect(dStr.getColumn("ymd_str").get(2)).toBe("20261210");
    expect(dStr.getColumn("ymd_str").get(3)).toBe("20240229");
    expect(dStr.getColumn("ymd_str").get(4)).toBeNull();
    expect(dStr.getColumn("ymd_str").get(5)).toBeNull();
    expect(dStr.getColumn("ymd_str").get(6)).toBeNull();

    using dYr = df.withUnixDate("raw", "yr", "year");
    expect(dYr.schema.yr).toBe("UInt16");
    expect(dYr.getColumn("yr").get(0)).toBe(1970);
    expect(dYr.getColumn("yr").get(1)).toBe(2024);
    expect(dYr.getColumn("yr").get(2)).toBe(2026);
    expect(dYr.getColumn("yr").get(4)).toBeNull();

    using dYm16 = df.withUnixDate("raw", "ym16", "year_month_u16");
    expect(dYm16.schema.ym16).toBe("UInt16");
    expect(dYm16.getColumn("ym16").get(1)).toBe((2024 << 4) | 1);

    // Explicit inputFormat disambiguates "20240101" as Unix epoch seconds (1970-08-23) vs calendar YYYYMMDD
    using asEpoch = df.withUnixDate("raw", "ymd", "yyyymmdd", {
      unit: "s",
      inputFormat: "epoch",
    });
    expect(asEpoch.getColumn("ymd").get(0)).toBe(19700101);
    expect(asEpoch.getColumn("ymd").get(1)).toBe(19700823);
    expect(asEpoch.getColumn("ymd").get(2)).toBeNull(); // ISO rejected under inputFormat: "epoch"
  });
});
