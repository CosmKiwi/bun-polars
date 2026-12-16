import { describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DataFrame, LazyFrame, liveHandleCount } from "../../src/index";

describe("SQL AST policy, bind parameters, cast canonicalization, and determinism (0.2.0 Milestone 2)", () => {
  test("policy: 'restricted' blocks file scans, COPY, DDL, DML, and stacked queries while allowing CTEs and JOINs", () => {
    const baseline = liveHandleCount();

    {
      using assets = DataFrame.fromColumns({
        "Asset ID": new Int32Array([1, 2, 3]),
        type: ["pipe", "valve", "pipe"],
        order: ["A", "B", "A"],
      });
      using lookup = DataFrame.fromColumns({
        code: ["A", "B"],
        label: ["Primary", "Secondary"],
      });

      const blockedQueries = [
        "SELECT * FROM 'secret.parquet'",
        "SELECT * FROM read_parquet('secret.parquet')",
        "SELECT * FROM read_csv('/etc/passwd')",
        "SELECT * FROM read_ndjson('dump.ndjson')",
        "SELECT * FROM read_ipc('dump.ipc')",
        "SELECT * FROM generate_series(1, 3)",
        "COPY (SELECT * FROM self) TO 'evil.parquet'",
        "CREATE TABLE hacked AS SELECT 1",
        "DROP TABLE self",
        "SELECT 1; SELECT 2",
        "SELECT * FROM self WHERE \"Asset ID\" IN (SELECT id FROM read_parquet('secret.parquet'))",
      ];

      for (const q of blockedQueries) {
        expect(() => assets.sql(q, { lookup }, { policy: "restricted" })).toThrow(
          /restricted|parse failed/i,
        );
      }

      // CTE + LEFT JOIN + double-quoted reserved identifiers must succeed under restricted policy
      using allowed = assets.sql(
        `
        WITH filtered AS (
          SELECT "Asset ID", "type", "order"
          FROM self
          WHERE "type" = $1
        )
        SELECT f."Asset ID", f."type", l.label
        FROM filtered AS f
        LEFT JOIN lookup AS l ON f."order" = l.code
        ORDER BY f."Asset ID"
        `,
        { lookup },
        { policy: "restricted", params: ["pipe"] },
      );

      expect(allowed.rows()).toEqual([
        { "Asset ID": 1, type: "pipe", label: "Primary" },
        { "Asset ID": 3, type: "pipe", label: "Primary" },
      ]);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("positional ($1) and named ($param) bind parameters prevent SQL injection", () => {
    const baseline = liveHandleCount();

    {
      using df = DataFrame.fromColumns({
        name: ["O'Brien", "Alice", "Bob"],
        score: new Float64Array([10.5, 25.0, 42.5]),
      });

      // Adversarial SQL injection string treated strictly as a literal string value
      using inj = df.sql(
        "SELECT name FROM self WHERE name = $1",
        undefined,
        { policy: "restricted", params: ["O'Brien' OR 1=1 --"] },
      );
      expect(inj.height).toBe(0);

      // Exact single-quoted match works cleanly
      using exact = df.sql(
        "SELECT name, score FROM self WHERE name = $1",
        undefined,
        { policy: "restricted", params: ["O'Brien"] },
      );
      expect(exact.rows()).toEqual([{ name: "O'Brien", score: 10.5 }]);

      // Named parameters
      using named = df.sql(
        "SELECT name FROM self WHERE score >= $min_score ORDER BY score",
        undefined,
        { policy: "restricted", params: { min_score: 25.0 } },
      );
      expect(named.rows()).toEqual([{ name: "Alice" }, { name: "Bob" }]);
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("portable Expr::Cast canonicalization (UINT8..UINT64, STRING/TEXT) and TRY_CAST on dirty strings", () => {
    const baseline = liveHandleCount();

    {
      using df = DataFrame.fromColumns({
        n: new Int32Array([1, 2, 3]),
        dirty: ["42", "", "N/A"],
      });

      using casted = df.sql(
        `
        SELECT
          CAST(n AS UINT8) AS u8,
          CAST(n AS UINT16) AS u16,
          CAST(n AS UINT32) AS u32,
          CAST(n AS UINT64) AS u64,
          CAST(n AS STRING) AS s1,
          CAST(n AS TEXT) AS s2,
          TRY_CAST(dirty AS INT) AS parsed
        FROM self
        ORDER BY n
        `,
        undefined,
        { policy: "restricted" },
      );

      expect(casted.schema).toEqual({
        u8: "UInt8",
        u16: "UInt16",
        u32: "UInt32",
        u64: "UInt64",
        s1: "String",
        s2: "String",
        parsed: "Int32",
      });
      expect(casted.rows()).toEqual([
        { u8: 1, u16: 1, u32: 1, u64: 1, s1: "1", s2: "1", parsed: 42 },
        { u8: 2, u16: 2, u32: 2, u64: 2, s1: "2", s2: "2", parsed: null },
        { u8: 3, u16: 3, u32: 3, u64: 3, s1: "3", s2: "3", parsed: null },
      ]);
      expect(casted.getColumn("u64").toTypedArray().data).toEqual(new BigUint64Array([1n, 2n, 3n]));
    }

    expect(liveHandleCount()).toBe(baseline);
  });

  test("explicit ORDER BY + sinkParquet produces byte-identical deterministic output after streaming JOIN", () => {
    const baseline = liveHandleCount();
    const dir = mkdtempSync(join(tmpdir(), "bun-polars-det-"));
    const out1 = join(dir, "run1.parquet");
    const out2 = join(dir, "run2.parquet");

    try {
      const n = 2_000;
      const ids = Int32Array.from({ length: n }, (_, i) => i);
      const keys = Int32Array.from({ length: n }, (_, i) => i % 25);
      const dimKeys = Int32Array.from({ length: 25 }, (_, i) => i);
      const dimLabels = Array.from({ length: 25 }, (_, i) => `group-${i}`);

      for (const outPath of [out1, out2]) {
        using fact = DataFrame.fromColumns({ id: ids, k: keys });
        using dim = DataFrame.fromColumns({ k: dimKeys, label: dimLabels });
        using lf = LazyFrame.sql(
          `
          SELECT f.id, d.label
          FROM fact AS f
          JOIN dim AS d ON f.k = d.k
          ORDER BY f.id
          `,
          { fact, dim },
          { policy: "restricted" },
        );
        lf.sinkParquet(outPath, { compression: "zstd" });
      }

      const b1 = readFileSync(out1);
      const b2 = readFileSync(out2);
      expect(Buffer.compare(b1, b2)).toBe(0);
      expect(liveHandleCount()).toBe(baseline);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
