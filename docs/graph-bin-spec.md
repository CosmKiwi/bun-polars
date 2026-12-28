# `.graph.bin` (`CKGR` v1) Binary Format Specification

This document defines the normative byte-level binary layout for `.graph.bin` Compressed Sparse Row (CSR) network graph artifacts emitted by `NetworkGraph.toCsr()` (`@cosmkiwi/bun-polars`) and consumed by `NetworkGraph.fromCsr()` / `NetworkGraph.fromBytes()` (`@cosmkiwi/edge-spatial-wasm`).

---

## 1. Encoding & Byte Order

- All multi-byte integers (`u16`, `u32`) and IEEE-754 floating-point values (`f64`) are **little-endian**.
- Buffers are tightly packed with **zero padding** and **no trailing bytes** (`bytes.len() == expected_len`).

---

## 2. 16-Byte Header

| Offset | Size | Type | Field | Description |
| ---: | ---: | :--- | :--- | :--- |
| `0` | 4 | `[u8; 4]` | `magic` | ASCII magic bytes `"CKGR"` (`0x43, 0x4B, 0x47, 0x52`). |
| `4` | 2 | `u16` | `version` | Format version. Must be `1` for `CKGR` v1. |
| `6` | 2 | `u16` | `flags` | Bitmask of graph flags (see below). Unknown bits **must** be `0`. |
| `8` | 4 | `u32` | `num_nodes` | Total node count `N` (`0 <= N <= 50_000_000`). |
| `12` | 4 | `u32` | `num_edges` | Total edge count `M`. |

### `flags` Bitmask

| Bit | Mask | Constant | Meaning |
| ---: | :--- | :--- | :--- |
| `0` | `0x0001` | `CSR_FLAG_DIRECTED` | `1` = directed graph, `0` = undirected graph. |
| `1` | `0x0002` | `CSR_FLAG_EDGE_IDS` | `1` = `orig_edge_idx` array is appended after `edge_open` so original input `edge_idx` ordering is preserved across CSR round-trips. Always set by v0.2.2+ writers. |
| `2..15` | `0xFFFC` | *(reserved)* | Must be `0` in v1. Parsers reject any non-zero reserved bit. |

---

## 3. Payload Arrays (Immediately Following Header at Offset `16`)

Let `N = num_nodes` and `M = num_edges`.

| Order | Element Type | Count | Byte Size | Field | Semantics |
| ---: | :--- | :--- | :--- | :--- | :--- |
| 1 | `u32` | `N + 1` | `4 * (N + 1)` | `row_ptr` | CSR row pointers. Edges originating at node `u` occupy slots `row_ptr[u]..row_ptr[u + 1]`. |
| 2 | `u32` | `M` | `4 * M` | `col_idx` | Destination node `v` for each CSR edge slot. |
| 3 | `f64` | `M` | `8 * M` | `edge_len` | Edge length/weight in meters (`>= 0.0`, finite). |
| 4 | `u8` | `M` | `1 * M` | `edge_open` | Valve/switch state (`0` = closed/blocked, non-zero = open). |
| 5 | `u32` | `M` *(if `CSR_FLAG_EDGE_IDS`)* | `4 * M` | `orig_edge_idx` | Permutation mapping each CSR slot back to its original 0-based `edge_idx` (`0..M`). |

**Exact expected byte length:**
- Without `CSR_FLAG_EDGE_IDS`: `16 + 4 * (N + 1) + 13 * M`
- With `CSR_FLAG_EDGE_IDS`: `16 + 4 * (N + 1) + 17 * M`

---

## 4. Strict Validation Invariants

Conformant v1 parsers (`NetworkGraph::from_csr_bytes`) **must** enforce all of the following before allocating or returning a graph:

1. **Magic & Version:** `magic == b"CKGR"` and `version == 1`.
2. **Reserved Flags:** `(flags & !0x0003) == 0`.
3. **Node Ceiling & Overflow Safety:** `num_nodes <= 50_000_000` (`MAX_GRAPH_NODES`); all size arithmetic uses checked math (safe on 32-bit `wasm32`).
4. **Exact Buffer Length:** `bytes.len() == expected_len` (rejects both truncated buffers and trailing garbage bytes).
5. **Monotonic `row_ptr`:** `row_ptr[0] == 0`, `row_ptr[N] == M`, and `row_ptr[u] <= row_ptr[u + 1]` for every `0 <= u < N`.
6. **Valid Targets & Weights:** Every `col_idx[k] < num_nodes` and every `edge_len[k].is_finite() && edge_len[k] >= 0.0`.
7. **Valid Edge Permutation (when `CSR_FLAG_EDGE_IDS` is set):** Every `orig_edge_idx[k] < M` with zero duplicates.

---

## 5. Versioning & Compatibility Policy

- **v1 (`version == 1`):** Backwards-compatible throughout `0.3.x` and frozen for `1.0.0`.
- Any breaking layout change or new required section increments `version` to `2` (rejected cleanly by v1 parsers).
- Golden reference fixture: `packages/bun-polars/test/fixtures/golden-v1.graph.bin` (tested identically by `@cosmkiwi/bun-polars` and `@cosmkiwi/edge-spatial-wasm`).
