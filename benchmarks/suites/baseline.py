#!/usr/bin/env python3
"""
Python Polars + DuckDB (including DuckDB Spatial) benchmark baselines.
Outputs JSON matching suites/common.ts BenchResult schema.
"""

import json
import math
import os
import sys
import time
from pathlib import Path
from typing import Callable

try:
    import resource
except ImportError:
    resource = None  # type: ignore[assignment]

import duckdb
import polars as pl

DATA_DIR = Path(__file__).resolve().parent.parent / "data"
DEFAULT_RUNS = int(os.environ.get("BENCH_RUNS", "10"))
DEFAULT_WARMUP = int(os.environ.get("BENCH_WARMUP", "2"))
LINEITEM = (DATA_DIR / "lineitem.parquet").as_posix()
ORDERS = (DATA_DIR / "orders.parquet").as_posix()
CUSTOMER = (DATA_DIR / "customer.parquet").as_posix()
ZONES = (DATA_DIR / "zones.parquet").as_posix()
POINTS = (DATA_DIR / "points.parquet").as_posix()
SINK_PL = (DATA_DIR / "_sink_pypolars.parquet").as_posix()
SINK_DDB = (DATA_DIR / "_sink_duckdb.parquet").as_posix()


def _rss_mb() -> float:
    if resource is None:
        return 0.0
    ru = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    # macOS reports bytes; Linux reports kilobytes
    return ru / (1024.0 * 1024.0) if sys.platform == "darwin" else ru / 1024.0


def _percentile(sorted_vals: list[float], p: float) -> float:
    if not sorted_vals:
        return 0.0
    idx = min(len(sorted_vals) - 1, max(0, math.ceil((p / 100.0) * len(sorted_vals)) - 1))
    return sorted_vals[idx]


def time_bench(
    suite: str,
    benchmark: str,
    engine: str,
    fn: Callable[[], tuple[int, float]],
    warmup: int = DEFAULT_WARMUP,
    runs: int = DEFAULT_RUNS,
) -> dict:
    cold_ms = 0.0
    rows, checksum = 0, 0.0
    for i in range(warmup):
        t0 = time.perf_counter()
        rows, checksum = fn()
        dt = (time.perf_counter() - t0) * 1000.0
        if i == 0:
            cold_ms = dt
    times: list[float] = []
    for i in range(runs):
        t0 = time.perf_counter()
        rows, checksum = fn()
        dt = (time.perf_counter() - t0) * 1000.0
        if warmup == 0 and i == 0:
            cold_ms = dt
        times.append(dt)
    times.sort()
    mean_ms = sum(times) / max(1, len(times))
    return {
        "suite": suite,
        "benchmark": benchmark,
        "engine": engine,
        "medianMs": round(_percentile(times, 50), 2),
        "meanMs": round(mean_ms, 2),
        "minMs": round(times[0], 2),
        "p95Ms": round(_percentile(times, 95), 2),
        "maxMs": round(times[-1], 2),
        "coldMs": round(cold_ms, 2),
        "rssMb": round(_rss_mb(), 1),
        "rows": int(rows),
        "checksum": round(float(checksum), 4),
    }


def run_all() -> list[dict]:
    results: list[dict] = []
    con = duckdb.connect(":memory:")

    # Q1: Scan + Filter + Agg
    def pl_q1():
        df = (
            pl.scan_parquet(LINEITEM)
            .filter((pl.col("l_quantity") > 25) & (pl.col("l_returnflag") == "R"))
            .select(pl.len().alias("n"), pl.col("l_extendedprice").sum().alias("total"))
            .collect(engine="streaming")
        )
        return int(df["n"][0]), float(df["total"][0])

    def ddb_q1():
        row = con.execute(
            f"SELECT COUNT(*), SUM(l_extendedprice) FROM '{LINEITEM}' WHERE l_quantity > 25 AND l_returnflag = 'R'"
        ).fetchone()
        return int(row[0]), float(row[1])

    results.append(time_bench("sql", "Q1: Scan + Filter + Agg (lineitem)", "python-polars", pl_q1))
    results.append(time_bench("sql", "Q1: Scan + Filter + Agg (lineitem)", "duckdb", ddb_q1))

    # Q2: High-Card GroupBy
    def pl_q2():
        df = (
            pl.scan_parquet(LINEITEM)
            .group_by("l_partkey")
            .agg(
                pl.len().alias("cnt"),
                pl.col("l_extendedprice").sum().alias("rev"),
                pl.col("l_discount").mean().alias("avg_disc"),
            )
            .collect(engine="streaming")
        )
        return df.height, float(df["rev"].sum())

    def ddb_q2():
        row = con.execute(
            f"""
            SELECT COUNT(*), SUM(rev) FROM (
                SELECT l_partkey, COUNT(*) AS cnt, SUM(l_extendedprice) AS rev, AVG(l_discount) AS avg_disc
                FROM '{LINEITEM}'
                GROUP BY l_partkey
            )
            """
        ).fetchone()
        return int(row[0]), float(row[1])

    results.append(time_bench("sql", "Q2: High-Card GroupBy (l_partkey)", "python-polars", pl_q2))
    results.append(time_bench("sql", "Q2: High-Card GroupBy (l_partkey)", "duckdb", ddb_q2))

    # Q3: 3-Way Join + GroupBy
    def pl_q3():
        l = pl.scan_parquet(LINEITEM)
        o = pl.scan_parquet(ORDERS)
        c = pl.scan_parquet(CUSTOMER).filter(pl.col("c_mktsegment") == "BUILDING")
        df = (
            l.join(o, left_on="l_orderkey", right_on="o_orderkey", how="inner")
            .join(c, left_on="o_custkey", right_on="c_custkey", how="inner")
            .group_by("o_orderpriority")
            .agg(
                pl.len().alias("n"),
                (pl.col("l_extendedprice") * (1.0 - pl.col("l_discount"))).sum().alias("rev"),
            )
            .collect(engine="streaming")
        )
        return int(df["n"].sum()), float(df["rev"].sum())

    def ddb_q3():
        row = con.execute(
            f"""
            SELECT SUM(n), SUM(rev) FROM (
                SELECT o.o_orderpriority, COUNT(*) AS n, SUM(l.l_extendedprice * (1.0 - l.l_discount)) AS rev
                FROM '{LINEITEM}' l
                INNER JOIN '{ORDERS}' o ON l.l_orderkey = o.o_orderkey
                INNER JOIN '{CUSTOMER}' c ON o.o_custkey = c.c_custkey
                WHERE c.c_mktsegment = 'BUILDING'
                GROUP BY o.o_orderpriority
            )
            """
        ).fetchone()
        return int(row[0]), float(row[1])

    results.append(time_bench("sql", "Q3: 3-Way Join + GroupBy (TPC-H)", "python-polars", pl_q3))
    results.append(time_bench("sql", "Q3: 3-Way Join + GroupBy (TPC-H)", "duckdb", ddb_q3))

    # Q4: Streaming Zstd Parquet Sink
    def pl_q4():
        (
            pl.scan_parquet(LINEITEM)
            .filter(pl.col("l_shipmode").is_in(["AIR", "RAIL"]))
            .select("l_orderkey", "l_partkey", "l_extendedprice", "l_shipmode")
            .sink_parquet(SINK_PL, compression="zstd")
        )
        chk = pl.read_parquet(SINK_PL, columns=["l_extendedprice"])
        return chk.height, float(chk["l_extendedprice"].sum())

    def ddb_q4():
        con.execute(
            f"""
            COPY (
                SELECT l_orderkey, l_partkey, l_extendedprice, l_shipmode
                FROM '{LINEITEM}'
                WHERE l_shipmode IN ('AIR', 'RAIL')
            ) TO '{SINK_DDB}' (FORMAT PARQUET, COMPRESSION ZSTD)
            """
        )
        row = con.execute(f"SELECT COUNT(*), SUM(l_extendedprice) FROM '{SINK_DDB}'").fetchone()
        return int(row[0]), float(row[1])

    results.append(time_bench("sql", "Q4: Filter -> Zstd Parquet Sink", "python-polars", pl_q4))
    results.append(time_bench("sql", "Q4: Filter -> Zstd Parquet Sink", "duckdb", ddb_q4))

    # S1: Point-in-Polygon in DuckDB Spatial
    try:
        con.execute("INSTALL spatial; LOAD spatial;")

        def ddb_s1():
            row = con.execute(
                f"""
                SELECT COUNT(*)
                FROM (SELECT ST_Point(lon, lat) AS pt FROM '{POINTS}') p
                JOIN (SELECT zone_id, ST_GeomFromWKB(geom) AS poly FROM '{ZONES}') z
                  ON ST_Within(p.pt, z.poly)
                """
            ).fetchone()
            return int(row[0]), float(row[0])

        results.append(
            time_bench("spatial", "S1: Point-in-Polygon (250k x 100)", "duckdb-spatial", ddb_s1, warmup=1, runs=2)
        )
    except Exception as exc:
        print(f"Skipping duckdb-spatial S1: {exc}", file=os.sys.stderr)

    for p in (SINK_PL, SINK_DDB):
        if os.path.exists(p):
            os.remove(p)

    con.close()
    return results


if __name__ == "__main__":
    print(
        json.dumps(
            {
                "versions": {
                    "python-polars": pl.__version__,
                    "duckdb": duckdb.__version__,
                },
                "results": run_all(),
            },
            indent=2,
        )
    )
