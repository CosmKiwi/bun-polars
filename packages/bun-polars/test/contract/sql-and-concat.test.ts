import { describe, expect, test } from "bun:test";
import { DataFrame, liveHandleCount } from "../../src/index";

describe("Polars contract: SQL dialect parity and concat", () => {
  test("Kea concat_text, unique, filter, and agg via Polars SQL", () => {
    const baseline = liveHandleCount();

    {
      using df = DataFrame.fromColumns({
        region: ["Wellington", "Wellington", "Auckland", null],
        asset_type: ["pipe", "pipe", "valve", "pipe"],
        length_m: [10.0, 25.0, 5.0, 8.0],
      });

      using withLabel = df.sql(`
        SELECT
          *,
          CONCAT_WS(':', COALESCE(CAST("region" AS VARCHAR), ''), COALESCE(CAST("asset_type" AS VARCHAR), '')) AS "label"
        FROM self
      `);
      expect(withLabel.row(0).label).toBe("Wellington:pipe");
      expect(withLabel.row(3).label).toBe(":pipe");

      using agg = df.sql(`
        SELECT region, SUM(length_m) AS total_m, COUNT(*) AS n
        FROM self
        WHERE region IS NOT NULL
        GROUP BY region
        ORDER BY total_m DESC
      `);
      expect(agg.rows()).toEqual([
        { region: "Wellington", total_m: 35, n: 2 },
        { region: "Auckland", total_m: 5, n: 1 },
      ]);

      using dedup = df.sql(`SELECT DISTINCT ON (region, asset_type) region, asset_type FROM self ORDER BY region, asset_type`);
      expect(dedup.height).toBe(3);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("Kea lookup LEFT JOIN preserving distinct [NULL] vs [BLANK] sentinel keys", () => {
    const baseline = liveHandleCount();

    {
      using assets = DataFrame.fromColumns({
        id: new Int32Array([1, 2, 3, 4]),
        code: ["PVC", "", null, "UNKNOWN"],
      });

      using lookupTbl = DataFrame.fromColumns({
        key: ["PVC", "[BLANK]", "[NULL]"],
        label: ["Polyvinyl Chloride", "Empty String Code", "Missing Code"],
      });

      using joined = assets.sql(
        `
        SELECT
          s.id,
          COALESCE(l.label, 'Unmapped') AS mapped
        FROM self AS s
        LEFT JOIN lookup_tbl AS l
          ON CASE
               WHEN s.code IS NULL THEN '[NULL]'
               WHEN s.code = '' THEN '[BLANK]'
               ELSE s.code
             END = l.key
        ORDER BY s.id
        `,
        { lookup_tbl: lookupTbl },
      );

      expect(joined.rows()).toEqual([
        { id: 1, mapped: "Polyvinyl Chloride" },
        { id: 2, mapped: "Empty String Code" },
        { id: 3, mapped: "Missing Code" },
        { id: 4, mapped: "Unmapped" },
      ]);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("vertical and diagonal DataFrame.concat and Binary schema reporting", () => {
    const baseline = liveHandleCount();

    {
      using a = DataFrame.fromColumns({
        id: new Int32Array([1, 2]),
        geom: [new Uint8Array([1, 2, 3]), new Uint8Array([4, 5])],
      });
      using b = DataFrame.fromColumns({
        id: new Int32Array([3]),
        extra: ["only-in-b"],
      });

      expect(a.schema).toEqual({ id: "Int32", geom: "Binary" });

      using diag = DataFrame.concat([a, b], { how: "diagonal" });
      expect(diag.height).toBe(3);
      expect(diag.columns).toEqual(["id", "geom", "extra"]);
      expect(diag.row(2)).toEqual({ id: 3, geom: null, extra: "only-in-b" });

      using a2 = DataFrame.fromColumns({
        id: new Int32Array([4]),
        geom: [new Uint8Array([9])],
      });
      using vert = DataFrame.concat([a, a2], { how: "vertical" });
      expect(vert.height).toBe(3);
    }

    expect(liveHandleCount()).toBe(baseline);
  });
});
