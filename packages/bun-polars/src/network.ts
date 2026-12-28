import {
  bufPtr,
  checkHandle,
  encodeJson,
  encodeUtf8,
  getNativeLib,
  readOwnedBytes,
  readOwnedString,
} from "./ffi.js";
import { NativeHandle } from "./handle.js";
import { DataFrame } from "./data-frame.js";
import type {
  AccumulateFlowOptions,
  NetworkFromEdgesOptions,
  NetworkFromWkbOptions,
  NetworkTraceOptions,
  ShortestPathResult,
} from "./types.js";

interface ShortestPathJson {
  found: boolean;
  nodeIds: number[];
  edgeIndices: number[];
  totalCost: number;
}

/**
 * Topological or spatially-snapped network graph backed by `cosmkiwi-spatial-core`.
 * Supports connected components, switch-aware tracing, flow accumulation, Dijkstra routing,
 * and compact binary CSR `.graph.bin` export for edge WASM runtimes.
 */
export class NetworkGraph extends NativeHandle {
  /** Builds a `NetworkGraph` from explicit `fromCol` / `toCol` / `lengthCol` columns. */
  static fromEdges(df: DataFrame, opts: NetworkFromEdgesOptions): NetworkGraph {
    const lib = getNativeLib();
    const payload = encodeJson(opts);
    const h = lib.symbols.bp_network_from_edges(
      df.rawHandle,
      bufPtr(payload),
      BigInt(payload.byteLength),
    );
    return new NetworkGraph(checkHandle(h, "NetworkGraph.fromEdges"));
  }

  /** Builds a `NetworkGraph` by spatially snapping WKB `LineString` endpoints. */
  static fromWkb(df: DataFrame, opts: NetworkFromWkbOptions): NetworkGraph {
    const lib = getNativeLib();
    const payload = encodeJson(opts);
    const h = lib.symbols.bp_network_from_wkb(
      df.rawHandle,
      bufPtr(payload),
      BigInt(payload.byteLength),
    );
    return new NetworkGraph(checkHandle(h, "NetworkGraph.fromWkb"));
  }

  /** Deserializes a compact binary CSR `.graph.bin` buffer into a `NetworkGraph`. */
  static fromCsr(bytes: Uint8Array): NetworkGraph {
    const lib = getNativeLib();
    const h = lib.symbols.bp_network_from_csr(bufPtr(bytes), BigInt(bytes.byteLength));
    return new NetworkGraph(checkHandle(h, "NetworkGraph.fromCsr"));
  }

  /** Computes connected components (`edge_idx, component_id, component_size, is_isolated`). */
  connectedComponents(): DataFrame {
    const lib = getNativeLib();
    const h = lib.symbols.bp_network_connected_components(this.handle);
    return DataFrame.fromHandle(checkHandle(h, "NetworkGraph.connectedComponents"));
  }

  /** Traces upstream/downstream/both reachability respecting open/closed edge status. */
  trace(opts: NetworkTraceOptions): DataFrame {
    const lib = getNativeLib();
    const payload = encodeJson(opts);
    const h = lib.symbols.bp_network_trace(
      this.handle,
      bufPtr(payload),
      BigInt(payload.byteLength),
    );
    return DataFrame.fromHandle(checkHandle(h, "NetworkGraph.trace"));
  }

  /**
   * Accumulates per-edge demand downstream in topological order (requires `directed: true`).
   * Returns `DataFrame` with columns `edge_idx`, `cumulative_<demandCol>`, `upstream_edge_count`.
   */
  accumulateFlow(df: DataFrame, opts: AccumulateFlowOptions): DataFrame {
    const lib = getNativeLib();
    const payload = encodeJson(opts);
    const h = lib.symbols.bp_network_accumulate_flow(
      this.handle,
      df.rawHandle,
      bufPtr(payload),
      BigInt(payload.byteLength),
    );
    return DataFrame.fromHandle(checkHandle(h, "NetworkGraph.accumulateFlow"));
  }

  /**
   * Computes least-cost shortest path via Dijkstra, returning `null` if unreachable.
   * Optionally routes using a custom numeric `costCol` from `df` instead of edge `length_m`.
   */
  shortestPath(
    fromNode: number,
    toNode: number,
    cost?: { df: DataFrame; costCol: string },
  ): ShortestPathResult | null {
    const lib = getNativeLib();
    const dfHandle = cost ? cost.df.rawHandle : 0n;
    const costBytes = cost ? encodeUtf8(cost.costCol) : new Uint8Array(0);
    const json = readOwnedString((outPtr, outLen) =>
      lib.symbols.bp_network_shortest_path(
        this.handle,
        fromNode,
        toNode,
        dfHandle,
        bufPtr(costBytes),
        BigInt(costBytes.byteLength),
        outPtr,
        outLen,
      ),
    );
    const parsed = JSON.parse(json) as ShortestPathJson;
    if (!parsed.found) {
      return null;
    }
    return {
      nodeIds: parsed.nodeIds,
      edgeIndices: parsed.edgeIndices,
      totalCost: parsed.totalCost,
    };
  }

  /** Exports this graph to a compact binary CSR `.graph.bin` artifact for edge WASM. */
  toCsr(): Uint8Array {
    const lib = getNativeLib();
    return readOwnedBytes((outPtr, outLen) =>
      lib.symbols.bp_network_to_csr(this.handle, outPtr, outLen),
    );
  }
}
