#!/usr/bin/env python3
"""
Generates reproducible TPC-H (via DuckDB dbgen) and synthetic WKB spatial/network
Parquet datasets in benchmarks/data/ for 4-engine parity and performance benchmarks.
"""

import argparse
import math
import random
import struct
import time
from pathlib import Path

import duckdb
import pyarrow as pa
import pyarrow.parquet as pq

DATA_DIR = Path(__file__).parent / "data"


def wkb_point(x: float, y: float) -> bytes:
    return struct.pack("<BIdd", 1, 1, x, y)


def wkb_linestring(coords: list[tuple[float, float]]) -> bytes:
    parts = [struct.pack("<BII", 1, 2, len(coords))]
    for x, y in coords:
        parts.append(struct.pack("<dd", x, y))
    return b"".join(parts)


def wkb_polygon(ring: list[tuple[float, float]]) -> bytes:
    parts = [struct.pack("<BIII", 1, 3, 1, len(ring))]
    for x, y in ring:
        parts.append(struct.pack("<dd", x, y))
    return b"".join(parts)


def generate_tpch(sf: float) -> None:
    t0 = time.perf_counter()
    print(f"[tpch] Generating TPC-H SF={sf} via DuckDB...")
    con = duckdb.connect(":memory:")
    con.execute("INSTALL tpch; LOAD tpch;")
    con.execute(f"CALL dbgen(sf={sf});")

    # Cast DECIMAL -> DOUBLE so all 4 engines (including older nodejs-polars) share identical f64 semantics.
    con.execute(
        f"""
        COPY (
            SELECT
                l_orderkey::BIGINT AS l_orderkey,
                l_partkey::BIGINT AS l_partkey,
                l_suppkey::BIGINT AS l_suppkey,
                l_linenumber::INTEGER AS l_linenumber,
                l_quantity::DOUBLE AS l_quantity,
                l_extendedprice::DOUBLE AS l_extendedprice,
                l_discount::DOUBLE AS l_discount,
                l_tax::DOUBLE AS l_tax,
                l_returnflag::VARCHAR AS l_returnflag,
                l_linestatus::VARCHAR AS l_linestatus,
                l_shipdate::VARCHAR AS l_shipdate,
                l_shipmode::VARCHAR AS l_shipmode
            FROM lineitem
        ) TO '{(DATA_DIR / 'lineitem.parquet').as_posix()}' (FORMAT PARQUET, COMPRESSION ZSTD);
        """
    )

    con.execute(
        f"""
        COPY (
            SELECT
                o_orderkey::BIGINT AS o_orderkey,
                o_custkey::BIGINT AS o_custkey,
                o_orderstatus::VARCHAR AS o_orderstatus,
                o_totalprice::DOUBLE AS o_totalprice,
                o_orderdate::VARCHAR AS o_orderdate,
                o_orderpriority::VARCHAR AS o_orderpriority
            FROM orders
        ) TO '{(DATA_DIR / 'orders.parquet').as_posix()}' (FORMAT PARQUET, COMPRESSION ZSTD);
        """
    )

    con.execute(
        f"""
        COPY (
            SELECT
                c_custkey::BIGINT AS c_custkey,
                c_name::VARCHAR AS c_name,
                c_nationkey::INTEGER AS c_nationkey,
                c_mktsegment::VARCHAR AS c_mktsegment,
                c_acctbal::DOUBLE AS c_acctbal
            FROM customer
        ) TO '{(DATA_DIR / 'customer.parquet').as_posix()}' (FORMAT PARQUET, COMPRESSION ZSTD);
        """
    )

    counts = con.execute(
        "SELECT (SELECT count(*) FROM lineitem), (SELECT count(*) FROM orders), (SELECT count(*) FROM customer)"
    ).fetchone()
    con.close()
    dt = time.perf_counter() - t0
    print(
        f"[tpch] Done in {dt:.2f}s — lineitem={counts[0]:,}, orders={counts[1]:,}, customer={counts[2]:,}"
    )


def generate_spatial_and_network(num_points: int, num_lines: int, num_edges: int) -> None:
    t0 = time.perf_counter()
    print(
        f"[spatial] Generating 100 zones, {num_points:,} points, {num_lines:,} lines, {num_edges:,} network edges..."
    )
    rng = random.Random(42)

    # 1. 10x10 grid of Wellington-region polygons [174.0..175.0] x [-42.0..-41.0]
    zone_ids: list[str] = []
    zone_wkbs: list[bytes] = []
    for gx in range(10):
        for gy in range(10):
            x0 = 174.0 + gx * 0.1
            y0 = -42.0 + gy * 0.1
            x1 = x0 + 0.1
            y1 = y0 + 0.1
            zone_ids.append(f"ZONE_{gx}_{gy}")
            zone_wkbs.append(wkb_polygon([(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]))

    pq.write_table(
        pa.table({"zone_id": pa.array(zone_ids, type=pa.string()), "geom": pa.array(zone_wkbs, type=pa.binary())}),
        DATA_DIR / "zones.parquet",
        compression="zstd",
    )

    # 2. Points (lon, lat, wkb)
    pt_ids = list(range(num_points))
    lons = [174.0 + rng.random() * 1.0 for _ in range(num_points)]
    lats = [-42.0 + rng.random() * 1.0 for _ in range(num_points)]
    pt_wkbs = [wkb_point(x, y) for x, y in zip(lons, lats)]
    pq.write_table(
        pa.table(
            {
                "id": pa.array(pt_ids, type=pa.uint32()),
                "lon": pa.array(lons, type=pa.float64()),
                "lat": pa.array(lats, type=pa.float64()),
                "geom": pa.array(pt_wkbs, type=pa.binary()),
            }
        ),
        DATA_DIR / "points.parquet",
        compression="zstd",
    )

    # 3. LineStrings (mix of wholly-contained and zone-boundary-crossing segments)
    line_ids = list(range(num_lines))
    line_wkbs: list[bytes] = []
    line_demands: list[float] = []
    for i in range(num_lines):
        x0 = 174.0 + rng.random() * 0.92
        y0 = -42.0 + rng.random() * 0.92
        # ~20% cross boundaries (0.08 deg), ~80% stay inside a single zone (0.015 deg)
        step = 0.08 if (i % 5 == 0) else 0.015
        angle = rng.random() * math.tau
        x1 = x0 + math.cos(angle) * step
        y1 = y0 + math.sin(angle) * step
        line_wkbs.append(wkb_linestring([(x0, y0), (x1, y1)]))
        line_demands.append(round(1.0 + rng.random() * 100.0, 2))

    pq.write_table(
        pa.table(
            {
                "id": pa.array(line_ids, type=pa.uint32()),
                "geom": pa.array(line_wkbs, type=pa.binary()),
                "demand": pa.array(line_demands, type=pa.float64()),
            }
        ),
        DATA_DIR / "lines.parquet",
        compression="zstd",
    )

    # 4. Directed acyclic tree/mesh network edges (0 is root/substation)
    from_nodes: list[int] = []
    to_nodes: list[int] = []
    lengths_m: list[float] = []
    is_open: list[bool] = []
    demands: list[float] = []
    for i in range(1, num_edges + 1):
        parent = (i - 1) // 3
        from_nodes.append(parent)
        to_nodes.append(i)
        lengths_m.append(round(5.0 + rng.random() * 95.0, 2))
        is_open.append((i % 250) != 0)  # 0.4% closed valves/switches
        demands.append(round(rng.random() * 10.0, 2))

    pq.write_table(
        pa.table(
            {
                "from_node": pa.array(from_nodes, type=pa.uint32()),
                "to_node": pa.array(to_nodes, type=pa.uint32()),
                "length_m": pa.array(lengths_m, type=pa.float64()),
                "is_open": pa.array(is_open, type=pa.bool_()),
                "demand": pa.array(demands, type=pa.float64()),
            }
        ),
        DATA_DIR / "network_edges.parquet",
        compression="zstd",
    )

    dt = time.perf_counter() - t0
    print(f"[spatial] Done in {dt:.2f}s")


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate benchmark Parquet datasets")
    parser.add_argument("--sf", type=float, default=1.0, help="TPC-H scale factor (default: 1.0)")
    parser.add_argument("--points", type=int, default=250_000, help="Synthetic spatial points (default: 250000)")
    parser.add_argument("--lines", type=int, default=50_000, help="Synthetic spatial lines (default: 50000)")
    parser.add_argument("--edges", type=int, default=100_000, help="Synthetic network edges (default: 100000)")
    args = parser.parse_args()

    DATA_DIR.mkdir(parents=True, exist_ok=True)
    generate_tpch(args.sf)
    generate_spatial_and_network(args.points, args.lines, args.edges)


if __name__ == "__main__":
    main()
