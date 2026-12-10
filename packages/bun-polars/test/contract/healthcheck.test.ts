import { describe, expect, test } from "bun:test";
import { liveHandleCount, nativeVersion, polarsVersion, smokeTest } from "../../src/index";

describe("Polars FFI contract: Phase 0 healthcheck", () => {
  test("loads native library and reports versions", () => {
    const ffiVer = nativeVersion();
    const pVer = polarsVersion();

    expect(ffiVer).toMatch(/^\d+\.\d+\.\d+/);
    expect(pVer.length).toBeGreaterThan(0);
    expect(pVer).not.toBe("unknown");
  }, 15_000);

  test("passes Polars + spatial-core smoke check with zero leaked handles", () => {
    const before = liveHandleCount();
    expect(() => smokeTest()).not.toThrow();
    expect(liveHandleCount()).toBe(before);
  });
});
