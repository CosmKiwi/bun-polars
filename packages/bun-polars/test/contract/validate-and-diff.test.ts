import { describe, expect, test } from "bun:test";
import { DataFrame, diffProfile, liveHandleCount } from "../../src/index.js";

describe("Phase 2 Sub-milestone 2: df.validate(contract) and diffProfile()", () => {
  test("df.validate() evaluates structural, statistical, and restricted-SQL row checks cleanly", () => {
    const before = liveHandleCount();
    using df = DataFrame.fromColumns({
      id: new Int32Array([1, 2, 3, 4]),
      region: ["NI", "SI", "NI", "SI"],
      valid_from: new Int32Array([20250101, 20250201, 20250301, 20250401]),
      valid_to: new Int32Array([20251231, 20251231, 20250201, 20251231]), // row 2 fails valid_to >= valid_from
      amount: new Float64Array([10.5, 25.0, 5.0, 100.0]),
    });

    // 1. Passing contract
    const passReport = df.validate({
      name: "orders-basic",
      minRows: 1,
      maxRows: 100,
      columns: [
        { column: "id", dtype: "Int32", nullable: false, unique: true },
        { column: "region", dtype: "String", allowedValues: ["NI", "SI"] },
        { column: "amount", dtype: "Float64", min: 0, max: 1000, noNaN: true, noInf: true },
      ],
      rowChecks: [
        { name: "positive_amount", expr: "amount > 0" },
        { name: "min_threshold", expr: "amount >= $min_amt", params: { min_amt: 5 } },
      ],
    });
    expect(passReport.valid).toBe(true);
    expect(passReport.contractName).toBe("orders-basic");
    expect(passReport.rowCount).toBe(4);
    expect(passReport.checks.every((c) => c.passed)).toBe(true);

    // 2. Failing contract with structural, statistical, and row checks + sampleRows
    const failReport = df.validate({
      columns: [
        { column: "missing_col", required: true },
        { column: "id", dtype: "Float64" },
        { column: "region", allowedValues: ["NI"] }, // 2 rows ("SI") fail
      ],
      rowChecks: [
        { name: "date_order", expr: "valid_to >= valid_from", sampleLimit: 3 },
      ],
    });
    expect(failReport.valid).toBe(false);
    const byName = new Map(failReport.checks.map((c) => [c.name, c]));

    expect(byName.get("missing_col.exists")?.kind).toBe("structural");
    expect(byName.get("missing_col.exists")?.passed).toBe(false);

    expect(byName.get("id.dtype")?.kind).toBe("structural");
    expect(byName.get("id.dtype")?.passed).toBe(false);

    expect(byName.get("region.allowedValues")?.kind).toBe("row");
    expect(byName.get("region.allowedValues")?.failureCount).toBe(2);
    expect(byName.get("region.allowedValues")?.sampleRows?.length).toBe(2);

    const dateCheck = byName.get("date_order")!;
    expect(dateCheck.kind).toBe("row");
    expect(dateCheck.passed).toBe(false);
    expect(dateCheck.failureCount).toBe(1);
    expect(dateCheck.sampleRows?.length).toBe(1);
    expect(dateCheck.sampleRows?.[0].id).toBe(3);

    df.dispose();
    expect(liveHandleCount()).toBe(before);
  });

  test("df.validate() rejects unsafe SQL constructs in rowCheck predicates", () => {
    using df = DataFrame.fromColumns({
      id: new Int32Array([1, 2]),
      tag: ["SELECT", "ok"],
    });

    expect(() =>
      df.validate({ rowChecks: [{ name: "bad1", expr: "id > 0; DROP TABLE self" }] }),
    ).toThrow(/disallowed SQL syntax/);

    expect(() =>
      df.validate({ rowChecks: [{ name: "bad2", expr: "id > 0 -- comment" }] }),
    ).toThrow(/disallowed SQL syntax/);

    expect(() =>
      df.validate({ rowChecks: [{ name: "bad3", expr: "EXISTS (SELECT * FROM read_parquet('a.parquet'))" }] }),
    ).toThrow(/disallowed SQL keyword/);

    // Quoted string literal containing keyword is allowed
    const ok = df.validate({
      rowChecks: [{ name: "quoted_ok", expr: "tag = 'SELECT' OR tag = 'ok'" }],
    });
    expect(ok.valid).toBe(true);
  });

  test("diffProfile() detects schema, row count, null rate, uniqueness, and configurable sentinel flooding", () => {
    using baseDf = DataFrame.fromColumns({
      id: new Int32Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
      status: ["OK", "OK", "OK", "OK", "OK", "OK", "OK", "OK", "OK", "UNKNOWN"],
      extra: new Float64Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
    });
    using currDf = DataFrame.fromColumns({
      id: new Int32Array([1, 1, 1, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]),
      status: [
        "UNKNOWN", "UNKNOWN", "UNKNOWN", "UNKNOWN", "UNKNOWN",
        "UNKNOWN", "UNKNOWN", "UNKNOWN", "UNKNOWN", "UNKNOWN",
        "OK", "OK", "OK", "OK", "OK",
        null, null, null, null, null,
      ],
      added_col: Array.from({ length: 20 }, () => "new"),
    });

    const baseProf = baseDf.profile({ topK: 5 });
    const currProf = currDf.profile({ topK: 5 });

    const diff = diffProfile(baseProf, currProf, {
      maxRowCountDeltaPct: 0.25,
      maxNullPctDelta: 0.1,
      maxUniquenessDelta: 0.1,
      sentinels: ["UNKNOWN", "N/A"],
      maxSentinelPctDelta: 0.1,
    });

    expect(diff.drifted).toBe(true);
    expect(diff.severity).toBe("warn"); // default severity
    const kinds = new Set(diff.findings.map((f) => f.kind));
    expect(kinds.has("row_count_drift")).toBe(true);
    expect(kinds.has("schema_missing_column")).toBe(true); // extra
    expect(kinds.has("schema_added_column")).toBe(true); // added_col
    expect(kinds.has("null_rate_drift")).toBe(true); // status 0% -> 25%
    expect(kinds.has("uniqueness_drift")).toBe(true); // id 1.0 -> 0.8
    expect(kinds.has("sentinel_flooding")).toBe(true); // UNKNOWN 10% -> 66.7%

    // Identical profiles -> no drift
    const clean = diffProfile(baseProf, baseProf, {
      maxRowCountDeltaPct: 0.1,
      maxNullPctDelta: 0.05,
      sentinels: ["UNKNOWN"],
    });
    expect(clean.drifted).toBe(false);
    expect(clean.findings).toEqual([]);
  });
});
