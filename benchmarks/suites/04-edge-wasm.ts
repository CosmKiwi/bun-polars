import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { DataFrame, NetworkGraph } from "../../packages/bun-polars/src/index";
import { BENCH_DIR, DATA_DIR, timeBench, type BenchResult } from "./common";

interface WasmSpatialModule {
  initSync(opts: { module: Uint8Array }): unknown;
  SpatialIndex: {
    fromWkb(ids: string[], wkbData: Uint8Array, offsets: Uint32Array): {
      queryPointsJson(xs: Float64Array, ys: Float64Array): string;
      free(): void;
    };
  };
  LineIndex?: {
    fromWkb(ids: string[], wkbData: Uint8Array, offsets: Uint32Array): {
      nearestJson(
        xs: Float64Array,
        ys: Float64Array,
        maxDistanceMeters?: number,
        crsMode?: string,
      ): string;
      free(): void;
    };
  };
  NetworkGraph: {
    fromBytes(bytes: Uint8Array): {
      traceJson(
        seeds: Uint32Array,
        direction: string,
        maxDistanceMeters?: number,
        maxHops?: number,
      ): string;
      free(): void;
    };
  };
}

/**
 * Independent `@cosmkiwi/edge-spatial-wasm` (wasm32 single-threaded) benchmarks:
 *   - W1: CSR `.graph.bin` deserialization (100k edges)
 *   - W2: Network trace (100k edges)
 *   - W3: Point-in-Polygon (50k points x 100 zones)
 */
export async function runEdgeWasmSuite(): Promise<BenchResult[]> {
  const pkgWebDir = join(BENCH_DIR, "node_modules/@cosmkiwi/edge-spatial-wasm/web");
  const jsPath = join(pkgWebDir, "edge_spatial_wasm.js");
  const wasmPath = join(pkgWebDir, "edge_spatial_wasm_bg.wasm");

  if (!existsSync(jsPath) || !existsSync(wasmPath)) {
    console.log(
      "  [skip] @cosmkiwi/edge-spatial-wasm not installed in benchmarks/ " +
        "(run `bun add --cwd benchmarks @cosmkiwi/edge-spatial-wasm@next` to enable WASM benchmarks)",
    );
    return [];
  }

  const wasmBytes = readFileSync(wasmPath);
  const wasmMod = (await import(jsPath)) as unknown as WasmSpatialModule;
  wasmMod.initSync({ module: wasmBytes });

  const results: BenchResult[] = [];

  // Build 100k-edge CSR .graph.bin artifact via native NetworkGraph
  let csrBytes: Uint8Array;
  {
    using edges = DataFrame.readParquet(join(DATA_DIR, "network_edges.parquet"));
    using net = NetworkGraph.fromEdges(edges, {
      fromCol: "from_node",
      toCol: "to_node",
      lengthCol: "length_m",
      openCol: "is_open",
      directed: true,
    });
    csrBytes = net.toCsr();
  }

  // W1: WASM CSR .graph.bin deserialization (100k edges)
  results.push(
    timeBench("wasm", "W1: WASM CSR Deserialize (100k edges)", "edge-spatial-wasm", () => {
      const g = wasmMod.NetworkGraph.fromBytes(csrBytes);
      g.free();
      return { rows: csrBytes.byteLength, checksum: csrBytes.byteLength };
    }),
  );

  // W2: WASM Network trace (100k edges)
  const wasmGraph = wasmMod.NetworkGraph.fromBytes(csrBytes);
  try {
    const seeds = new Uint32Array([0]);
    results.push(
      timeBench("wasm", "W2: WASM Network Trace (100k edges)", "edge-spatial-wasm", () => {
        const json = wasmGraph.traceJson(seeds, "downstream");
        const parsed = JSON.parse(json) as { isReachable: boolean[] };
        let reachable = 0;
        for (let i = 0; i < parsed.isReachable.length; i++) {
          if (parsed.isReachable[i]) reachable++;
        }
        return { rows: reachable, checksum: reachable };
      }),
    );
  } finally {
    wasmGraph.free();
  }

  // W3: WASM Point-in-Polygon (50k points x 100 zones)
  using zonesDf = DataFrame.readParquet(join(DATA_DIR, "zones.parquet"));
  using ptsDf = DataFrame.readParquet(join(DATA_DIR, "points.parquet"), { nRows: 50_000 });
  const zoneIds = zonesDf.rows().map((r) => String(r.zone_id));
  const zoneWkb = zonesDf.getColumn("geom").toBinaryBuffers();
  const offsets32 =
    zoneWkb.offsets instanceof Uint32Array
      ? zoneWkb.offsets
      : Uint32Array.from(zoneWkb.offsets, Number);
  const xs = ptsDf.getColumn("lon").toTypedArray().data as Float64Array;
  const ys = ptsDf.getColumn("lat").toTypedArray().data as Float64Array;

  const wasmIdx = wasmMod.SpatialIndex.fromWkb(zoneIds, zoneWkb.data, offsets32);
  try {
    results.push(
      timeBench("wasm", "W3: WASM Point-in-Polygon (50k x 100)", "edge-spatial-wasm", () => {
        const matched = JSON.parse(wasmIdx.queryPointsJson(xs, ys)) as (string | null)[];
        let hits = 0;
        for (let i = 0; i < matched.length; i++) {
          if (matched[i] !== null) hits++;
        }
        return { rows: matched.length, checksum: hits };
      }),
    );
  } finally {
    wasmIdx.free();
  }

  // W4: WASM LineIndex Snap (10k points x 10k lines, requires edge-spatial-wasm >= 0.2.6)
  if (typeof wasmMod.LineIndex?.fromWkb === "function") {
    using linesDf = DataFrame.readParquet(join(DATA_DIR, "lines.parquet"), {
      columns: ["id", "geom"],
      nRows: 10_000,
    });
    const lineIds = linesDf.rows().map((r) => String(r.id));
    const lineWkb = linesDf.getColumn("geom").toBinaryBuffers();
    const lineOffsets =
      lineWkb.offsets instanceof Uint32Array
        ? lineWkb.offsets
        : Uint32Array.from(lineWkb.offsets, Number);
    const xs10k = xs.subarray(0, 10_000);
    const ys10k = ys.subarray(0, 10_000);

    const wasmLineIdx = wasmMod.LineIndex.fromWkb(lineIds, lineWkb.data, lineOffsets);
    try {
      results.push(
        timeBench("wasm", "W4: WASM LineIndex Snap (10k x 10k)", "edge-spatial-wasm", () => {
          const parsed = JSON.parse(
            wasmLineIdx.nearestJson(xs10k, ys10k, 5_000, "geographic"),
          ) as { lineIds: (string | null)[] };
          let hits = 0;
          for (let i = 0; i < parsed.lineIds.length; i++) {
            if (parsed.lineIds[i] !== null) hits++;
          }
          return { rows: parsed.lineIds.length, checksum: hits };
        }),
      );
    } finally {
      wasmLineIdx.free();
    }
  }

  return results;
}
