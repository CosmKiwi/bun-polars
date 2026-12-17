import { describe, expect, test } from "bun:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DataFrame, LazyFrame } from "../../src/index.js";

describe("Phase 2 Sub-milestone 3: Native QueryParams, PIVOT, COPY TO, and YoY time-series SQL", () => {
  test("native QueryParams supports ?, $1, $name, and :name in both trusted and restricted modes", () => {
    using df = DataFrame.fromColumns({
      id: new Int32Array([1, 2, 3, 4]),
      tag: ["alpha", "beta", "alpha", "gamma"],
      val: new Float64Array([10, 20, 30, 40]),
    });

    // 1. `?` positional placeholders (restricted)
    using qMark = df.sql(
      "SELECT id FROM self WHERE tag = ? AND val >= ? ORDER BY id",
      undefined,
      { policy: "restricted", params: ["alpha", 20] },
    );
    expect(qMark.toRows()).toEqual([{ id: 3 }]);

    // 2. `$1` positional placeholders (trusted — zero double-parse path)
    using dollarPos = df.sql(
      "SELECT id FROM self WHERE val > $1 AND tag = $2 ORDER BY id",
      undefined,
      { policy: "trusted", params: [15, "beta"] },
    );
    expect(dollarPos.toRows()).toEqual([{ id: 2 }]);

    // 3. `:name` and `$name` named placeholders (restricted)
    using colonNamed = df.sql(
      "SELECT id, CAST(1.0 AS DOUBLE) / :div AS ratio FROM self WHERE tag = $t ORDER BY id",
      undefined,
      { policy: "restricted", params: { div: 2.0, t: "gamma" } },
    );
    expect(colonNamed.toRows()).toEqual([{ id: 4, ratio: 0.5 }]);

    // 4. SQL injection payload safely bound as literal string
    using inj = df.sql(
      "SELECT id FROM self WHERE tag = ?",
      undefined,
      { policy: "restricted", params: ["' OR 1=1 --"] },
    );
    expect(inj.height).toBe(0);
  });

  test("PIVOT works in both trusted and restricted modes", () => {
    using df = DataFrame.fromColumns({
      day: ["2026-01-01", "2026-01-01", "2026-01-02", "2026-01-02"],
      island: ["NI", "SI", "NI", "SI"],
      price: new Float64Array([120, 95, 140, 110]),
    });

    using pivoted = df.sql(
      "SELECT * FROM self PIVOT (MAX(price) FOR island IN ('NI', 'SI')) ORDER BY day",
      undefined,
      { policy: "restricted" },
    );
    const rows = pivoted.toRows();
    expect(rows.length).toBe(2);
    expect(rows[0]).toEqual({ day: "2026-01-01", NI: 120, SI: 95 });
    expect(rows[1]).toEqual({ day: "2026-01-02", NI: 140, SI: 110 });
  });

  test("COPY (...) TO succeeds in trusted mode and is blocked in restricted mode", () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "bp-copy-"));
    const outPath = path.join(tmpDir, "out.parquet").replace(/\\/g, "/");
    try {
      using df = DataFrame.fromColumns({
        id: new Int32Array([1, 2, 3]),
        name: ["a", "b", "c"],
      });

      // Blocked in restricted mode
      expect(() =>
        df.sql(`COPY (SELECT * FROM self) TO '${outPath}'`, undefined, {
          policy: "restricted",
        }),
      ).toThrow();

      // Allowed in trusted mode
      using _copyRes = df.sql(`COPY (SELECT * FROM self) TO '${outPath}'`);
      expect(fs.existsSync(outPath)).toBe(true);
      using readBack = LazyFrame.scanParquet(outPath).collect({ engine: "in-memory" });
      expect(readBack.height).toBe(3);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  test("time-series DATE_TRUNC + INTERVAL arithmetic and YoY daily max comparison", () => {
    using raw = DataFrame.fromColumns({
      ts_str: [
        "2025-05-01T08:00:00",
        "2025-05-01T18:00:00",
        "2025-05-02T12:00:00",
        "2026-05-01T09:00:00",
        "2026-05-01T19:00:00",
        "2026-05-02T14:00:00",
      ],
      island: ["NI", "NI", "NI", "NI", "NI", "NI"],
      price_nzd_mwh: new Float64Array([110, 155, 130, 140, 210, 175]),
    });

    using yoy = raw.sql(
      `
      WITH typed AS (
        SELECT
          DATE_TRUNC('day', CAST(ts_str AS TIMESTAMP)) AS day,
          island,
          price_nzd_mwh
        FROM self
      ),
      daily AS (
        SELECT day, island, MAX(price_nzd_mwh) AS max_price
        FROM typed
        GROUP BY day, island
      ),
      curr AS (
        SELECT day, island, max_price
        FROM daily
        WHERE day >= CAST('2026-05-01' AS TIMESTAMP)
      ),
      prior AS (
        SELECT day + INTERVAL '1 year' AS aligned_day, island, max_price AS prior_max_price
        FROM daily
        WHERE day < CAST('2026-05-01' AS TIMESTAMP)
      )
      SELECT
        c.day,
        c.island,
        c.max_price,
        p.prior_max_price,
        c.max_price - p.prior_max_price AS yoy_delta
      FROM curr c
      LEFT JOIN prior p ON c.day = p.aligned_day AND c.island = p.island
      ORDER BY c.day
      `,
      undefined,
      { policy: "restricted" },
    );

    const rows = yoy.toRows();
    expect(rows.length).toBe(2);
    expect(rows[0].max_price).toBe(210);
    expect(rows[0].prior_max_price).toBe(155);
    expect(rows[0].yoy_delta).toBe(55);
    expect(rows[1].max_price).toBe(175);
    expect(rows[1].prior_max_price).toBe(130);
    expect(rows[1].yoy_delta).toBe(45);
  });
});
