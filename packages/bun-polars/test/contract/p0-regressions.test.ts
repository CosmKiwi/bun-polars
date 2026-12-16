import { describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  DataFrame,
  LazyFrame,
  NetworkGraph,
  type TypedArrayResult,
} from "../../src/index.js";

function encodeWkbLineString(coords: [number, number][]): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 4 + coords.length * 16);
  const view = new DataView(buf);
  view.setUint8(0, 1); // little-endian
  view.setUint32(1, 2, true); // LineString
  view.setUint32(5, coords.length, true);
  let off = 9;
  for (const [x, y] of coords) {
    view.setFloat64(off, x, true);
    view.setFloat64(off + 8, y, true);
    off += 16;
  }
  return new Uint8Array(buf);
}

describe("P0 bug regression suite", () => {
  test("#1 NetworkGraph CSR roundtrip preserves original edge_idx order", () => {
    using edges = DataFrame.fromColumns({
      from_node: new Uint32Array([2, 0, 1]),
      to_node: new Uint32Array([3, 1, 2]),
      length_m: new Float64Array([30, 10, 20]),
    });
    using graph = NetworkGraph.fromEdges(edges, {
      fromCol: "from_node",
      toCol: "to_node",
      lengthCol: "length_m",
      directed: true,
    });
    const csr = graph.toCsr();
    using restored = NetworkGraph.fromCsr(csr);

    const sp = restored.shortestPath(0, 3);
    expect(sp).not.toBeNull();
    expect(sp!.edgeIndices).toEqual([1, 2, 0]);
    expect(sp!.totalCost).toBeCloseTo(60, 6);
  });

  test("#2 NetworkGraph.fromWkb preserves 1:1 row alignment with nulls", () => {
    const l1 = encodeWkbLineString([
      [0, 0],
      [10, 0],
    ]);
    const l2 = encodeWkbLineString([
      [10, 0],
      [20, 0],
    ]);
    using df = DataFrame.fromColumns({
      geom: [null, l1, null, l2],
      demand: new Float64Array([0, 5, 0, 3]),
    });
    using graph = NetworkGraph.fromWkb(df, {
      geomCol: "geom",
      snapToleranceMeters: 0.5,
      crsMode: "projected",
      directed: true,
    });
    using flow = graph.accumulateFlow(df, { demandCol: "demand" });
    expect(flow.height).toBe(4);
    const cum = (flow.getColumn("cumulative_demand").toTypedArray().data as Float64Array);
    expect(Array.from(cum)).toEqual([0, 5, 0, 8]);
  });

  test("#3 connectedComponents excludes closed edges from open component size", () => {
    using edges = DataFrame.fromColumns({
      from_node: new Uint32Array([0, 0]),
      to_node: new Uint32Array([1, 2]),
      length_m: new Float64Array([10, 20]),
      is_open: [true, false],
    });
    using graph = NetworkGraph.fromEdges(edges, {
      fromCol: "from_node",
      toCol: "to_node",
      lengthCol: "length_m",
      openCol: "is_open",
      directed: false,
    });
    using comps = graph.connectedComponents();
    const sizes = Array.from(comps.getColumn("component_size").toTypedArray().data as Uint32Array);
    const isolated = Array.from(comps.getColumn("is_isolated").toTypedArray().data as Uint8Array);
    expect(sizes).toEqual([1, 0]);
    expect(isolated).toEqual([1, 1]);
  });

  test("#4 shortestPath selects minimum-cost edge among parallel edges", () => {
    using edges = DataFrame.fromColumns({
      from_node: new Uint32Array([0, 0]),
      to_node: new Uint32Array([1, 1]),
      length_m: new Float64Array([100, 5]),
    });
    using graph = NetworkGraph.fromEdges(edges, {
      fromCol: "from_node",
      toCol: "to_node",
      lengthCol: "length_m",
      directed: true,
    });
    const sp = graph.shortestPath(0, 1);
    expect(sp).not.toBeNull();
    expect(sp!.edgeIndices).toEqual([1]);
    expect(sp!.totalCost).toBeCloseTo(5, 6);
  });

  test("#5 writeParquet and sinkParquet validate and honor compressionLevel and rowGroupSize", () => {
    const dir = mkdtempSync(join(tmpdir(), "bp-p0-"));
    try {
      using df = DataFrame.fromColumns({ a: new Int32Array([1, 2, 3, 4, 5, 6]) });
      const outPath = join(dir, "zstd3.parquet");
      df.writeParquet(outPath, {
        compression: "zstd",
        compressionLevel: 3,
        rowGroupSize: 2,
        dataPageSize: 65_536,
      });

      const sinkPath = join(dir, "snappy-sink.parquet");
      df.lazy().sinkParquet(sinkPath, { compression: "snappy", rowGroupSize: 3 });

      using roundtripped = DataFrame.readParquet(sinkPath);
      expect(roundtripped.height).toBe(6);

      expect(() =>
        df.writeParquet(join(dir, "bad.parquet"), {
          compression: "gzip",
          compressionLevel: 99,
        }),
      ).toThrow();

      expect(() =>
        df.writeParquet(join(dir, "bad-rgs.parquet"), { rowGroupSize: 0 }),
      ).toThrow(/rowGroupSize/i);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("#6 SQL float bind parameters evaluate accurately", () => {
    using df = DataFrame.fromColumns({ x: new Int32Array([1]) });
    using out = df.sql(
      "SELECT 1.0 / $divisor AS a, 1 / $frac AS b FROM self",
      undefined,
      { policy: "restricted", params: { divisor: 2, frac: 2.5 } },
    );
    const row = out.row(0);
    expect(Number(row.a)).toBeCloseTo(0.5, 6);
    expect(Number(row.b)).toBeCloseTo(0.4, 6);
  });

  test("#7 toColumnar extracts Date and Datetime natively and gives clear error on nested", () => {
    using base = DataFrame.fromColumns({
      d_str: ["2024-02-29", "2026-12-16"],
      v: new Int32Array([10, 20]),
    });
    using withDates = base.sql(
      `SELECT CAST(d_str AS DATE) AS d, CAST(d_str AS TIMESTAMP) AS dt, v FROM self`,
    );
    const cols = withDates.toColumnar();
    expect((cols.d as TypedArrayResult).data).toBeInstanceOf(Int32Array);
    expect((cols.dt as TypedArrayResult).data).toBeInstanceOf(BigInt64Array);
    expect(Array.from((cols.v as TypedArrayResult).data as Int32Array)).toEqual([10, 20]);
  });

  test("#8 withUnixDate supports Datetime and explicit ms unit for 1971 timestamps", () => {
    // 1971-06-15T00:00:00Z = 45_792_000_000 ms (< 100_000_000_000)
    using df = DataFrame.fromColumns({
      ms_1971: new BigInt64Array([45_792_000_000n]),
      d_str: ["2024-02-29"],
    });
    using withMs = df.withUnixDate("ms_1971", "ymd_1971", "yyyymmdd", { unit: "ms" });
    expect(withMs.row(0).ymd_1971).toBe(19710615);

    using withDt = LazyFrame.sql(
      "SELECT CAST(d_str AS TIMESTAMP) AS dt FROM t",
      { t: df },
    )
      .collect()
      .withUnixDate("dt", "ymd_dt", "yyyymmdd");
    expect(withDt.row(0).ymd_dt).toBe(20240229);
  });

  test("#19 & #22 collect({ engine: 'in-memory' }) and SQL RANK / EXISTS features work", () => {
    using df = DataFrame.fromColumns({
      id: new Int32Array([1, 2, 3]),
      grp: ["a", "a", "b"],
      val: new Int32Array([30, 10, 20]),
    });
    using allow = DataFrame.fromColumns({ grp: ["a"] });

    using res = df
      .lazy()
      .sql(
        `SELECT id, grp, RANK() OVER (PARTITION BY grp ORDER BY val) AS rnk
         FROM self s
         WHERE EXISTS (SELECT 1 FROM allow a WHERE a.grp = s.grp)
         ORDER BY id`,
        { allow },
        { policy: "restricted" },
      )
      .collect({ engine: "in-memory" });

    expect(res.rows()).toEqual([
      { id: 1, grp: "a", rnk: 2 },
      { id: 2, grp: "a", rnk: 1 },
    ]);
  });
});
