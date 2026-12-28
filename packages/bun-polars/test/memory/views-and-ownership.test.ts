import { describe, expect, test } from "bun:test";
import {
  BinaryView,
  DataFrame,
  StringView,
  liveHandleCount,
  type TypedArrayResult,
} from "../../src/index.js";

describe("v0.3.1 BinaryView / StringView bounds, negative indexing, and buffer ownership", () => {
  test("BinaryView and StringView support negative indexing and throw RangeError out of bounds", () => {
    const baseline = liveHandleCount();

    {
      using df = DataFrame.fromColumns({
        txt: ["alpha", null, "gamma"],
        bin: [new Uint8Array([1, 2]), null, new Uint8Array([9, 8, 7])],
      });

      const sv = df.getStringView("txt");
      const bv = df.getBinaryView("bin");

      expect(sv.length).toBe(3);
      expect(sv.get(0)).toBe("alpha");
      expect(sv.get(-1)).toBe("gamma");
      expect(sv.get(-2)).toBeNull();
      expect(sv.getOrEmpty(-2)).toBe("");
      expect(sv.isNull(-2)).toBe(true);
      expect(sv.isNull(-3)).toBe(false);
      expect(sv.equals(0, -3)).toBe(true);
      expect(sv.equals(1, -2)).toBe(true);
      expect(sv.equals(0, -1)).toBe(false);
      expect(sv.byteAt(-1, 0)).toBe("g".charCodeAt(0));
      expect(sv.byteAt(-1, 99)).toBe(-1);

      expect(Array.from(bv.bytes(-1)!)).toEqual([9, 8, 7]);
      expect(bv.bytes(-2)).toBeNull();

      // Out-of-bounds & non-integer indices throw RangeError
      for (const bad of [3, -4, 100, Number.NaN, 1.5]) {
        expect(() => sv.get(bad)).toThrow(RangeError);
        expect(() => sv.getOrEmpty(bad)).toThrow(RangeError);
        expect(() => sv.isNull(bad)).toThrow(RangeError);
        expect(() => sv.byteAt(bad, 0)).toThrow(RangeError);
        expect(() => bv.bytes(bad)).toThrow(RangeError);
        expect(() => bv.equals(0, bad)).toThrow(RangeError);
      }

      // Empty view throws on 0 and -1
      const emptyView = new StringView({
        offsets: new Uint32Array([0]),
        data: new Uint8Array(0),
        isUtf8: true,
      });
      expect(emptyView.length).toBe(0);
      expect(() => emptyView.get(0)).toThrow(RangeError);
      expect(() => emptyView.get(-1)).toThrow(RangeError);
    }

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });

  test("extracted buffers from toColumnar, toTypedArray, StringView, and BinaryView survive dispose and are mutation-isolated", () => {
    const baseline = liveHandleCount();

    let nums: Float64Array;
    let sv: StringView;
    let bv: BinaryView;
    let colNums: Float64Array;

    {
      using df = DataFrame.fromColumns({
        n: new Float64Array([10.5, 20.5, 30.5]),
        s: ["hello", "world", "nz"],
        b: [new Uint8Array([1, 2, 3]), new Uint8Array([4, 5]), new Uint8Array([6])],
      });

      const cols = df.toColumnar(["n", "s", "b"]);
      nums = (cols.n as TypedArrayResult).data as Float64Array;
      sv = cols.s as StringView;
      bv = cols.b as BinaryView;
      colNums = df.getTypedArray("n").data as Float64Array;

      // Mutate extracted JS buffers and confirm Rust DataFrame is completely unaffected
      nums[0] = 9999.0;
      bv.bytes(0)![0] = 255;

      expect(df.getColumn("n").get(0)).toBe(10.5);
      expect((df.getColumn("b").get(0) as Uint8Array)[0]).toBe(1);
      expect(colNums[0]).toBe(10.5);
    } // DataFrame disposed here

    // Post-dispose survival: all extracted JS buffers remain valid and intact
    expect(nums[0]).toBe(9999.0);
    expect(nums[2]).toBe(30.5);
    expect(colNums[0]).toBe(10.5);
    expect(sv.get(0)).toBe("hello");
    expect(sv.get(-1)).toBe("nz");
    expect(Array.from(bv.bytes(0)!)).toEqual([255, 2, 3]);
    expect(Array.from(bv.bytes(-1)!)).toEqual([6]);

    expect(liveHandleCount()).toBeLessThanOrEqual(baseline);
  });
});
