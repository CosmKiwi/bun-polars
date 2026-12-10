import { describe, expect, test } from "bun:test";
import { DataFrame, liveHandleCount } from "../../src/index";

describe("FFI memory safety and handle lifecycle", () => {
  test("double-dispose is a no-op and use-after-dispose throws", () => {
    const baseline = liveHandleCount();
    const df = DataFrame.fromColumns({ x: new Int32Array([1, 2, 3]) });
    expect(liveHandleCount()).toBe(baseline + 1);

    df.dispose();
    expect(df.disposed).toBe(true);
    expect(liveHandleCount()).toBe(baseline);

    // Second dispose is safe
    expect(() => df.dispose()).not.toThrow();
    expect(liveHandleCount()).toBe(baseline);

    // Accessing disposed handle throws cleanly in JS before crossing FFI
    expect(() => df.height).toThrow(/already been disposed/i);
  });

  test("malformed SQL propagates descriptive Rust error via bp_last_error without leaking handles", () => {
    const baseline = liveHandleCount();

    {
      using df = DataFrame.fromColumns({ a: new Int32Array([1, 2]) });
      expect(() => df.sql("SELECT nonexistent_col FROM self")).toThrow();
      expect(() => df.sql("THIS IS NOT VALID SQL !!!")).toThrow();
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("repeated allocate/sql/dispose loop leaks zero handles", () => {
    const baseline = liveHandleCount();

    for (let i = 0; i < 50; i++) {
      using df = DataFrame.fromColumns({
        n: new Int32Array([i, i + 1, i + 2]),
      });
      using filtered = df.sql(`SELECT n * 2 AS doubled FROM self WHERE n >= ${i + 1}`);
      expect(filtered.height).toBe(2);
    }

    expect(liveHandleCount()).toBe(baseline);
  });
});
