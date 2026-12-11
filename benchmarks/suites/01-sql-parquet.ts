import { join } from "node:path";
import { rmSync } from "node:fs";
import { DataFrame, LazyFrame, liveHandleCount } from "../../packages/bun-polars/src/index";
import pl from "nodejs-polars";
import { DATA_DIR, timeBench, type BenchResult } from "./common";

const lineitemPath = join(DATA_DIR, "lineitem.parquet");
const ordersPath = join(DATA_DIR, "orders.parquet");
const customerPath = join(DATA_DIR, "customer.parquet");
const sinkBunPath = join(DATA_DIR, "_sink_bun.parquet");
const sinkNodePath = join(DATA_DIR, "_sink_node.parquet");

export function runSqlParquetSuite(): BenchResult[] {
  const results: BenchResult[] = [];
  const baselineHandles = liveHandleCount();

  // Q1: Scan + Filter + Aggregation
  results.push(
    timeBench("sql", "Q1: Scan + Filter + Agg (lineitem)", "bun-polars", () => {
      using lf = LazyFrame.scanParquet(lineitemPath);
      using q = lf.sql(`
        SELECT
          COUNT(*) AS n,
          SUM(l_extendedprice) AS total_price
        FROM self
        WHERE l_quantity > 25 AND l_returnflag = 'R'
      `);
      using df = q.collect({ streaming: true });
      const row = df.row(0);
      return { rows: Number(row.n), checksum: Number(row.total_price) };
    }),
  );

  results.push(
    timeBench("sql", "Q1: Scan + Filter + Agg (lineitem)", "nodejs-polars", () => {
      const df = pl
        .scanParquet(lineitemPath)
        .filter(pl.col("l_quantity").gt(25).and(pl.col("l_returnflag").eq(pl.lit("R"))))
        .select(pl.len().alias("n"), pl.col("l_extendedprice").sum().alias("total_price"))
        .collectSync();
      const row = df.toRecords()[0] as { n: number | bigint; total_price: number };
      return { rows: Number(row.n), checksum: Number(row.total_price) };
    }),
  );

  // Q2: High-Cardinality GroupBy (~200k distinct partkeys at SF1)
  results.push(
    timeBench("sql", "Q2: High-Card GroupBy (l_partkey)", "bun-polars", () => {
      using lf = LazyFrame.scanParquet(lineitemPath);
      using q = lf.sql(`
        SELECT
          l_partkey,
          COUNT(*) AS cnt,
          SUM(l_extendedprice) AS rev,
          AVG(l_discount) AS avg_disc
        FROM self
        GROUP BY l_partkey
      `);
      using df = q.collect({ streaming: true });
      const rev = df.getColumn("rev").toTypedArray().data as Float64Array;
      let sum = 0;
      for (let i = 0; i < rev.length; i++) sum += rev[i];
      return { rows: df.height, checksum: sum };
    }),
  );

  results.push(
    timeBench("sql", "Q2: High-Card GroupBy (l_partkey)", "nodejs-polars", () => {
      const df = pl
        .scanParquet(lineitemPath)
        .groupBy("l_partkey")
        .agg(
          pl.len().alias("cnt"),
          pl.col("l_extendedprice").sum().alias("rev"),
          pl.col("l_discount").mean().alias("avg_disc"),
        )
        .collectSync();
      const total = Number(df.getColumn("rev").sum());
      return { rows: df.height, checksum: total };
    }),
  );

  // Q3: 3-Way Hash Join + Agg
  results.push(
    timeBench("sql", "Q3: 3-Way Join + GroupBy (TPC-H)", "bun-polars", () => {
      using l = LazyFrame.scanParquet(lineitemPath);
      using o = LazyFrame.scanParquet(ordersPath);
      using c = LazyFrame.scanParquet(customerPath);
      using q = l.sql(
        `
        SELECT
          o.o_orderpriority,
          COUNT(*) AS n,
          SUM(l.l_extendedprice * (1.0 - l.l_discount)) AS revenue
        FROM self AS l
        INNER JOIN orders AS o ON l.l_orderkey = o.o_orderkey
        INNER JOIN customer AS c ON o.o_custkey = c.c_custkey
        WHERE c.c_mktsegment = 'BUILDING'
        GROUP BY o.o_orderpriority
        ORDER BY o.o_orderpriority
        `,
        { orders: o, customer: c },
      );
      using df = q.collect({ streaming: true });
      const rows = df.rows() as { n: number; revenue: number }[];
      return {
        rows: rows.reduce((a, r) => a + Number(r.n), 0),
        checksum: rows.reduce((a, r) => a + Number(r.revenue), 0),
      };
    }),
  );

  results.push(
    timeBench("sql", "Q3: 3-Way Join + GroupBy (TPC-H)", "nodejs-polars", () => {
      const l = pl.scanParquet(lineitemPath);
      const o = pl.scanParquet(ordersPath);
      const c = pl
        .scanParquet(customerPath)
        .filter(pl.col("c_mktsegment").eq(pl.lit("BUILDING")));
      const df = l
        .join(o, { leftOn: "l_orderkey", rightOn: "o_orderkey", how: "inner" })
        .join(c, { leftOn: "o_custkey", rightOn: "c_custkey", how: "inner" })
        .groupBy("o_orderpriority")
        .agg(
          pl.len().alias("n"),
          pl
            .col("l_extendedprice")
            .mul(pl.lit(1.0).minus(pl.col("l_discount")))
            .sum()
            .alias("revenue"),
        )
        .collectSync();
      const rows = df.toRecords() as { n: number | bigint; revenue: number }[];
      return {
        rows: rows.reduce((a, r) => a + Number(r.n), 0),
        checksum: rows.reduce((a, r) => a + Number(r.revenue), 0),
      };
    }),
  );

  // Q4: Streaming Zstd Parquet Sink
  results.push(
    timeBench("sql", "Q4: Filter -> Zstd Parquet Sink", "bun-polars", () => {
      using lf = LazyFrame.scanParquet(lineitemPath);
      using filtered = lf.sql(
        `SELECT l_orderkey, l_partkey, l_extendedprice, l_shipmode FROM self WHERE l_shipmode IN ('AIR', 'RAIL')`,
      );
      filtered.sinkParquet(sinkBunPath, { compression: "zstd" });
      using check = DataFrame.readParquet(sinkBunPath, { columns: ["l_extendedprice"] });
      const prices = check.getColumn("l_extendedprice").toTypedArray().data as Float64Array;
      let sum = 0;
      for (let i = 0; i < prices.length; i++) sum += prices[i];
      return { rows: check.height, checksum: sum };
    }),
  );

  results.push(
    timeBench("sql", "Q4: Filter -> Zstd Parquet Sink", "nodejs-polars", () => {
      const df = pl
        .scanParquet(lineitemPath)
        .filter(pl.col("l_shipmode").isIn(["AIR", "RAIL"]))
        .select("l_orderkey", "l_partkey", "l_extendedprice", "l_shipmode")
        .collectSync();
      df.writeParquet(sinkNodePath, { compression: "zstd" });
      const check = pl.readParquet(sinkNodePath, { columns: ["l_extendedprice"] });
      return { rows: check.height, checksum: Number(check.getColumn("l_extendedprice").sum()) };
    }),
  );

  // Cross-compatibility check: verify nodejs-polars can read bun-polars' Zstd sink cleanly
  const crossCheck = pl.readParquet(sinkBunPath, { columns: ["l_orderkey"] });
  if (crossCheck.height === 0) {
    throw new Error("Cross-compatibility check failed: nodejs-polars read 0 rows from bun-polars sink");
  }

  rmSync(sinkBunPath, { force: true });
  rmSync(sinkNodePath, { force: true });

  if (liveHandleCount() !== baselineHandles) {
    throw new Error(`Handle leak in 01-sql-parquet: expected ${baselineHandles}, got ${liveHandleCount()}`);
  }

  return results;
}

if (import.meta.main) {
  console.log(JSON.stringify(runSqlParquetSuite(), null, 2));
}
