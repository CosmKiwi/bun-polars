import { DataFrame, NetworkGraph, SpatialIndex, liveHandleCount } from "../../src/index";

declare var self: Worker;

function encodeSquareWkb(minX: number, minY: number, maxX: number, maxY: number): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 4 + 4 + 5 * 16);
  const view = new DataView(buf);
  let off = 0;
  view.setUint8(off, 1); // little-endian
  off += 1;
  view.setUint32(off, 3, true); // Polygon
  off += 4;
  view.setUint32(off, 1, true); // 1 ring
  off += 4;
  view.setUint32(off, 5, true); // 5 points
  off += 4;
  const pts: [number, number][] = [
    [minX, minY],
    [maxX, minY],
    [maxX, maxY],
    [minX, maxY],
    [minX, minY],
  ];
  for (const [x, y] of pts) {
    view.setFloat64(off, x, true);
    off += 8;
    view.setFloat64(off, y, true);
    off += 8;
  }
  return new Uint8Array(buf);
}

self.onmessage = (event: MessageEvent<{ workerId: number; iterations: number }>) => {
  const { workerId, iterations } = event.data;

  try {
    let checksum = 0;

    for (let i = 0; i < iterations; i++) {
      // 1. Tabular SQL + TypedArray extraction
      {
        using df = DataFrame.fromColumns({
          id: new Int32Array([1, 2, 3, 4, 5]),
          val: new Float64Array([10, 20, 30, 40, 50 + workerId]),
        });
        using agg = df.sql("SELECT SUM(val) AS total FROM self WHERE id >= 2");
        const { data } = agg.getColumn("total").toTypedArray();
        checksum += Number(data[0]);
      }

      // 2. SpatialIndex point-in-polygon
      {
        using polys = DataFrame.fromColumns({
          zone_id: new Int32Array([101, 102]),
          geom: [encodeSquareWkb(0, 0, 10, 10), encodeSquareWkb(10, 0, 20, 10)],
        });
        using idx = SpatialIndex.fromDataFrame(polys, { idCol: "zone_id", geomCol: "geom" });
        using pts = DataFrame.fromColumns({
          x: new Float64Array([5, 15, 25]),
          y: new Float64Array([5, 5, 5]),
        });
        using matched = idx.matchPoints(pts, "x", "y", "z");
        if (
          matched.row(0).z !== "101" ||
          matched.row(1).z !== "102" ||
          matched.row(2).z !== null
        ) {
          throw new Error(`unexpected spatial match in worker ${workerId}`);
        }
      }

      // 3. NetworkGraph trace + CSR round-trip
      {
        using edges = DataFrame.fromColumns({
          from_node: new Int32Array([1, 2]),
          to_node: new Int32Array([2, 3]),
          length_m: new Float64Array([100, 200]),
        });
        using net = NetworkGraph.fromEdges(edges, {
          fromCol: "from_node",
          toCol: "to_node",
          lengthCol: "length_m",
        });
        using traced = net.trace({ seeds: [1], direction: "downstream" });
        if (traced.height !== 2) {
          throw new Error(`unexpected trace height ${traced.height} in worker ${workerId}`);
        }
      }
    }

    self.postMessage({
      ok: true,
      workerId,
      checksum,
      liveHandles: liveHandleCount(),
    });
  } catch (err) {
    self.postMessage({
      ok: false,
      workerId,
      error: err instanceof Error ? err.message : String(err),
    });
  }
};
