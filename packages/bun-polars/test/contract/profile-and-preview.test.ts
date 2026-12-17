import { describe, expect, test } from "bun:test";
import { DataFrame, LazyFrame, liveHandleCount } from "../../src/index.js";

describe("Phase 2 Sub-milestone 1: df.profile(), df.describe(), and LazyFrame previews", () => {
  test("df.profile() separates measured facts (stats) from heuristic recommendations (advisory)", () => {
    const before = liveHandleCount();
    const n = 20;
    const ids = new Int32Array(Array.from({ length: n }, (_, i) => i + 1));
    const regions = Array.from({ length: n }, (_, i) => (i % 2 === 0 ? "NI" : "SI"));
    const lats = new Float64Array(Array.from({ length: n }, (_, i) => -41.28 + i * 0.01));
    const lons = new Float64Array(Array.from({ length: n }, (_, i) => 174.77 + i * 0.01));
    const prices = new Float64Array(Array.from({ length: n }, (_, i) => (i === 0 ? Number.NaN : i === 1 ? Number.POSITIVE_INFINITY : 100 + i)));
    const notes = Array.from({ length: n }, (_, i) => (i === 0 ? "" : i === 1 ? null : `note-${i}`));
    const geom = Array.from({ length: n }, () => new Uint8Array([1, 2, 3, 4]));

    using df = DataFrame.fromColumns({
      asset_id: ids,
      region: regions,
      latitude: lats,
      longitude: lons,
      price: prices,
      notes,
      geom_wkb: geom,
    });

    const prof = df.profile({ topK: 3 });
    expect(prof.schemaVersion).toBe("1.0");
    expect(prof.metadata).toEqual({
      totalRows: 20,
      profiledRows: 20,
      columnCount: 7,
      sampled: false,
      method: "exact",
    });

    const byName = new Map(prof.columns.map((c) => [c.name, c]));

    // Identifier
    const cId = byName.get("asset_id")!;
    expect(cId.stats.uniqueCount).toBe(20);
    expect(cId.stats.uniquenessRatio).toBe(1);
    expect(cId.advisory.suggestedRole).toBe("identifier");
    expect(cId.advisory.reasons.length).toBeGreaterThan(0);

    // Uniform 2-class category -> exact entropyBits = 1.0, entropyNorm = 1.0, deterministic topK tie-break ("NI" < "SI")
    const cReg = byName.get("region")!;
    expect(cReg.stats.uniqueCount).toBe(2);
    expect(cReg.stats.entropyBits).toBeCloseTo(1.0, 6);
    expect(cReg.stats.entropyNorm).toBeCloseTo(1.0, 6);
    expect(cReg.stats.topK?.map((t) => t.value)).toEqual(["NI", "SI"]);
    expect(cReg.advisory.suggestedRole).toBe("category");

    // Geographic coordinate candidates strictly in advisory with min/max evidence
    const cLat = byName.get("latitude")!;
    expect(cLat.advisory.suggestedRole).toBe("measure");
    expect(cLat.advisory.edgeHints).toContain("geographic_coordinate_candidate:latitude");
    expect(cLat.advisory.reasons.some((r) => r.includes("[-90, 90]"))).toBe(true);

    const cLon = byName.get("longitude")!;
    expect(cLon.advisory.edgeHints).toContain("geographic_coordinate_candidate:longitude");
    expect(cLon.advisory.reasons.some((r) => r.includes("[-180, 180]"))).toBe(true);

    // Anomalies strictly in stats (nanCount, infCount) with finite min/max/mean unaffected
    const cPrice = byName.get("price")!;
    expect(cPrice.stats.nanCount).toBe(1);
    expect(cPrice.stats.infCount).toBe(1);
    expect(cPrice.stats.min).toBe(102);
    expect(cPrice.stats.max).toBe(119);
    expect(Number.isFinite(cPrice.stats.mean as number)).toBe(true);
    expect(cPrice.advisory.edgeHints.some((h) => h.startsWith("contains_nan_values"))).toBe(true);
    expect(cPrice.advisory.edgeHints.some((h) => h.startsWith("contains_infinite_values"))).toBe(true);

    // Empty strings strictly in stats
    const cNotes = byName.get("notes")!;
    expect(cNotes.stats.nullCount).toBe(1);
    expect(cNotes.stats.emptyStringCount).toBe(1);

    // Binary skipped by default
    const cGeom = byName.get("geom_wkb")!;
    expect(cGeom.stats.skipped).toBe(true);
    expect(cGeom.advisory.suggestedRole).toBe("geometry");

    // Deterministic sampling
    const sampledA = df.profile({ sampleRows: 10 });
    const sampledB = df.profile({ sampleRows: 10 });
    expect(sampledA.metadata.sampled).toBe(true);
    expect(sampledA.metadata.method).toBe("sampled");
    expect(sampledA.metadata.profiledRows).toBe(10);
    expect(sampledA).toEqual(sampledB);

    df.dispose();
    expect(liveHandleCount()).toBe(before);
  });

  test("df.profile() handles empty DataFrame and all-null columns cleanly", () => {
    using emptyDf = DataFrame.fromColumns({
      a: new Int32Array([]),
      b: [] as (string | null)[],
    });
    const ep = emptyDf.profile();
    expect(ep.metadata.totalRows).toBe(0);
    expect(ep.columns[0].stats.nonNullCount).toBe(0);
    expect(ep.columns[0].advisory.suggestedRole).toBe("empty");

    using allNull = DataFrame.fromColumns({
      x: [null, null, null],
    });
    const np = allNull.profile();
    expect(np.columns[0].stats.nullCount).toBe(3);
    expect(np.columns[0].stats.nullPct).toBe(1);
    expect(np.columns[0].advisory.suggestedRole).toBe("empty");
  });

  test("df.describe() returns a disposable summary DataFrame", () => {
    const before = liveHandleCount();
    using df = DataFrame.fromColumns({
      id: new Int32Array([1, 2, 3, 4]),
      val: new Float64Array([10, 20, 30, 40]),
      cat: ["a", "a", "b", "b"],
    });
    using summary = df.describe();
    expect(summary.height).toBe(3);
    expect(summary.columns).toEqual([
      "column",
      "dtype",
      "role",
      "non_null",
      "null_pct",
      "unique",
      "min",
      "max",
      "mean",
    ]);
    expect(summary.toString()).toContain("shape: (3, 9)");
    summary.dispose();
    df.dispose();
    expect(liveHandleCount()).toBe(before);
  });

  test("lf.head(n) stays lazy, lf.collectPreview() executes bounded preview, and lf.show() disposes preview", () => {
    const before = liveHandleCount();
    using df = DataFrame.fromColumns({
      id: new Int32Array(Array.from({ length: 50 }, (_, i) => i)),
      label: Array.from({ length: 50 }, (_, i) => `item-${i}`),
    });
    using lf = df.lazy();

    // head() stays lazy
    using headed = lf.head(4);
    expect(headed).toBeInstanceOf(LazyFrame);
    expect(headed.explain(false)).toContain("SLICE");
    using headedDf = headed.collect({ engine: "in-memory" });
    expect(headedDf.height).toBe(4);

    // collectPreview() executes bounded preview
    using preview = lf.collectPreview({ limit: 3 });
    expect(preview.height).toBe(3);
    expect(preview.getColumn("id").get(2)).toBe(2);

    // show() prints, disposes temporary preview, and returns `this`
    const origLog = console.log;
    let printed = "";
    console.log = (msg?: unknown) => {
      printed = String(msg ?? "");
    };
    try {
      const chained = lf.show(5);
      expect(chained).toBe(lf);
      expect(printed).toContain("shape: (5, 2)");
    } finally {
      console.log = origLog;
    }

    headedDf.dispose();
    preview.dispose();
    headed.dispose();
    lf.dispose();
    df.dispose();
    expect(liveHandleCount()).toBe(before);
  });
});
