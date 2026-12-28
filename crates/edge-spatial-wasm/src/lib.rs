//! `wasm-bindgen` entrypoints for Cloudflare Edge Workers (R2 range reads) and browser runtimes.
//!
//! Compiles `cosmkiwi-spatial-core` single-threaded (`parallel` feature disabled) with zero
//! `SharedArrayBuffer` dependencies and clean ESM + `.d.ts` bindings via `wasm-bindgen --target bundler|web`.

use cosmkiwi_spatial_core::clipping::clip_to_bounds;
use cosmkiwi_spatial_core::geom_prep::{
    CentroidMode, SimplifyAlgorithm, geometry_bounds_single_wkb, polygon_centroid_single_wkb,
    simplify_single_wkb,
};
use cosmkiwi_spatial_core::grid::{
    ContourPolygonsResult, ContourTriangulationResult, GridPolygonWeightsResult, GridSpec,
    contour_polygons_from_grid, grid_polygon_weights, isolines_from_grid, lerp_grid_frames,
    sample_grid_bilinear, sample_grid_bilinear_batch,
};
use cosmkiwi_spatial_core::length::{CrsMode, batch_geometry_length_wkb};
use cosmkiwi_spatial_core::line_index::LineIndex as CoreLineIndex;
use cosmkiwi_spatial_core::network::{NetworkGraph, TraceDirection, TraceOpts};
use cosmkiwi_spatial_core::point_index::PointIndex as CorePointIndex;
use cosmkiwi_spatial_core::spatial_index::SpatialIndex as CoreSpatialIndex;
use cosmkiwi_spatial_core::triangulate::triangulate_polygons_wkb;
use serde::Serialize;
use wasm_bindgen::prelude::*;

/// Returns the `cosmkiwi-spatial-core` version compiled into this WASM module.
#[wasm_bindgen(js_name = spatialCoreVersion)]
pub fn spatial_core_version() -> String {
    cosmkiwi_spatial_core::core_version().to_string()
}

/// Confirms single-threaded WASM compilation (`parallel` feature disabled).
#[wasm_bindgen(js_name = isParallelEnabled)]
pub fn is_parallel_enabled() -> bool {
    cosmkiwi_spatial_core::is_parallel_enabled()
}

fn to_js_err(msg: String) -> JsValue {
    JsValue::from_str(&msg)
}

// ---------------------------------------------------------------------------
// SpatialIndex (Point-in-Polygon over R2/Browser polygon layers)
// ---------------------------------------------------------------------------

#[wasm_bindgen(js_name = SpatialIndex)]
pub struct WasmSpatialIndex {
    inner: CoreSpatialIndex,
}

#[wasm_bindgen(js_class = SpatialIndex)]
impl WasmSpatialIndex {
    /// Builds a `SpatialIndex` from polygon IDs and packed WKB buffers (`offsets` has length `ids.len() + 1`).
    #[wasm_bindgen(js_name = fromWkb)]
    pub fn from_wkb(
        ids: Vec<String>,
        wkb_data: &[u8],
        offsets: &[u32],
    ) -> Result<WasmSpatialIndex, JsValue> {
        if offsets.len() != ids.len() + 1 {
            return Err(to_js_err(format!(
                "offsets length ({}) must equal ids.len() + 1 ({})",
                offsets.len(),
                ids.len() + 1
            )));
        }

        let mut slices: Vec<Option<&[u8]>> = Vec::with_capacity(ids.len());
        for i in 0..ids.len() {
            let start = offsets[i] as usize;
            let end = offsets[i + 1] as usize;
            if end < start || end > wkb_data.len() {
                return Err(to_js_err(format!(
                    "invalid WKB slice offsets [{start}..{end}] at feature {i}"
                )));
            }
            if start == end {
                slices.push(None);
            } else {
                slices.push(Some(&wkb_data[start..end]));
            }
        }

        let inner = CoreSpatialIndex::from_wkb(ids, &slices).map_err(to_js_err)?;
        Ok(WasmSpatialIndex { inner })
    }

    /// Number of indexed polygons.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    #[wasm_bindgen(js_name = isEmpty)]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Single point-in-polygon lookup returning the matched polygon ID or `undefined`.
    #[wasm_bindgen(js_name = lookupPoint)]
    pub fn lookup_point(&self, x: f64, y: f64) -> Option<String> {
        self.inner.lookup_xy(x, y).map(str::to_string)
    }

    /// Batch point-in-polygon lookup over flat `Float64Array` coordinate slices.
    /// Returns a JSON array of `(string | null)[]`.
    #[wasm_bindgen(js_name = queryPointsJson)]
    pub fn query_points_json(&self, xs: &[f64], ys: &[f64]) -> Result<String, JsValue> {
        let matched = self.inner.query_points(xs, ys, None).map_err(to_js_err)?;
        serde_json::to_string(&matched).map_err(|e| to_js_err(e.to_string()))
    }

    /// Batch nearest-polygon lookup over flat `Float64Array` coordinate slices.
    /// Returns JSON `{ ids: (string | null)[], distances: (number | null)[] }`.
    #[wasm_bindgen(js_name = nearestJson)]
    pub fn nearest_json(
        &self,
        xs: &[f64],
        ys: &[f64],
        max_distance_meters: Option<f64>,
        crs_mode: Option<String>,
    ) -> Result<String, JsValue> {
        let crs = match crs_mode.as_deref() {
            Some(c) => CrsMode::parse(c).map_err(to_js_err)?,
            None => CrsMode::Geographic,
        };
        let res = self
            .inner
            .nearest_batch(xs, ys, None, max_distance_meters, crs)
            .map_err(to_js_err)?;
        serde_json::to_string(&WasmPointNearestJson {
            ids: res.ids,
            distances: res.distances,
        })
        .map_err(|e| to_js_err(e.to_string()))
    }
}

// ---------------------------------------------------------------------------
// PointIndex (Nearest-neighbor & within-tolerance point proximity)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WasmPointNearestJson {
    ids: Vec<Option<String>>,
    distances: Vec<Option<f64>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WasmPointWithinToleranceJson {
    query_indices: Vec<u32>,
    target_ids: Vec<String>,
    distances: Vec<f64>,
}

#[wasm_bindgen(js_name = PointIndex)]
pub struct WasmPointIndex {
    inner: CorePointIndex,
}

#[wasm_bindgen(js_class = PointIndex)]
impl WasmPointIndex {
    /// Builds a `PointIndex` from parallel IDs and `Float64Array` `(xs, ys)` coordinates.
    #[wasm_bindgen(js_name = fromCoords)]
    pub fn from_coords(
        ids: Vec<String>,
        xs: &[f64],
        ys: &[f64],
    ) -> Result<WasmPointIndex, JsValue> {
        let inner = CorePointIndex::from_coords(ids, xs, ys, None).map_err(to_js_err)?;
        Ok(WasmPointIndex { inner })
    }

    /// Builds a `PointIndex` from IDs and packed WKB `Point`/`MultiPoint` buffers (`offsets.len() == ids.len() + 1`).
    #[wasm_bindgen(js_name = fromWkb)]
    pub fn from_wkb(
        ids: Vec<String>,
        wkb_data: &[u8],
        offsets: &[u32],
    ) -> Result<WasmPointIndex, JsValue> {
        if offsets.len() != ids.len() + 1 {
            return Err(to_js_err(format!(
                "offsets length ({}) must equal ids.len() + 1 ({})",
                offsets.len(),
                ids.len() + 1
            )));
        }
        let mut slices: Vec<Option<&[u8]>> = Vec::with_capacity(ids.len());
        for i in 0..ids.len() {
            let start = offsets[i] as usize;
            let end = offsets[i + 1] as usize;
            if end < start || end > wkb_data.len() {
                return Err(to_js_err(format!(
                    "invalid WKB slice offsets [{start}..{end}] at feature {i}"
                )));
            }
            if start == end {
                slices.push(None);
            } else {
                slices.push(Some(&wkb_data[start..end]));
            }
        }
        let inner = CorePointIndex::from_wkb(ids, &slices).map_err(to_js_err)?;
        Ok(WasmPointIndex { inner })
    }

    /// Number of indexed points.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    #[wasm_bindgen(js_name = isEmpty)]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Batch nearest-point lookup over `(xs, ys)`. Returns JSON `{ ids, distances }`.
    #[wasm_bindgen(js_name = nearestJson)]
    pub fn nearest_json(
        &self,
        xs: &[f64],
        ys: &[f64],
        max_distance_meters: Option<f64>,
        crs_mode: Option<String>,
    ) -> Result<String, JsValue> {
        let crs = match crs_mode.as_deref() {
            Some(c) => CrsMode::parse(c).map_err(to_js_err)?,
            None => CrsMode::Geographic,
        };
        let res = self
            .inner
            .nearest_batch(xs, ys, None, max_distance_meters, crs)
            .map_err(to_js_err)?;
        serde_json::to_string(&WasmPointNearestJson {
            ids: res.ids,
            distances: res.distances,
        })
        .map_err(|e| to_js_err(e.to_string()))
    }

    /// Batch radius lookup returning all indexed points within `radiusMeters`.
    /// Returns JSON `{ queryIndices, targetIds, distances }`.
    #[wasm_bindgen(js_name = withinToleranceJson)]
    pub fn within_tolerance_json(
        &self,
        xs: &[f64],
        ys: &[f64],
        radius_meters: f64,
        crs_mode: Option<String>,
    ) -> Result<String, JsValue> {
        let crs = match crs_mode.as_deref() {
            Some(c) => CrsMode::parse(c).map_err(to_js_err)?,
            None => CrsMode::Geographic,
        };
        let res = self
            .inner
            .within_tolerance(xs, ys, None, radius_meters, crs)
            .map_err(to_js_err)?;
        serde_json::to_string(&WasmPointWithinToleranceJson {
            query_indices: res.query_indices,
            target_ids: res.target_ids,
            distances: res.distances,
        })
        .map_err(|e| to_js_err(e.to_string()))
    }
}

// ---------------------------------------------------------------------------
// LineIndex (Linear proximity & snapping with linear-referencing fraction)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WasmLineNearestJson {
    line_ids: Vec<Option<String>>,
    edge_indices: Vec<Option<u32>>,
    distances: Vec<Option<f64>>,
    snap_xs: Vec<Option<f64>>,
    snap_ys: Vec<Option<f64>>,
    fractions: Vec<Option<f64>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WasmLineWithinToleranceJson {
    query_indices: Vec<u32>,
    line_ids: Vec<String>,
    edge_indices: Vec<u32>,
    distances: Vec<f64>,
    snap_xs: Vec<f64>,
    snap_ys: Vec<f64>,
    fractions: Vec<f64>,
}

#[wasm_bindgen(js_name = LineIndex)]
pub struct WasmLineIndex {
    inner: CoreLineIndex,
}

#[wasm_bindgen(js_class = LineIndex)]
impl WasmLineIndex {
    /// Builds a `LineIndex` from line IDs and packed WKB `LineString`/`MultiLineString` buffers.
    #[wasm_bindgen(js_name = fromWkb)]
    pub fn from_wkb(
        ids: Vec<String>,
        wkb_data: &[u8],
        offsets: &[u32],
    ) -> Result<WasmLineIndex, JsValue> {
        if offsets.len() != ids.len() + 1 {
            return Err(to_js_err(format!(
                "offsets length ({}) must equal ids.len() + 1 ({})",
                offsets.len(),
                ids.len() + 1
            )));
        }
        let mut slices: Vec<Option<&[u8]>> = Vec::with_capacity(ids.len());
        for i in 0..ids.len() {
            let start = offsets[i] as usize;
            let end = offsets[i + 1] as usize;
            if end < start || end > wkb_data.len() {
                return Err(to_js_err(format!(
                    "invalid WKB slice offsets [{start}..{end}] at feature {i}"
                )));
            }
            if start == end {
                slices.push(None);
            } else {
                slices.push(Some(&wkb_data[start..end]));
            }
        }
        let inner = CoreLineIndex::from_wkb(ids, &slices).map_err(to_js_err)?;
        Ok(WasmLineIndex { inner })
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    #[wasm_bindgen(js_name = isEmpty)]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Batch nearest-line snapping over `(xs, ys)`. Returns JSON `{ lineIds, edgeIndices, distances, snapXs, snapYs, fractions }`.
    #[wasm_bindgen(js_name = nearestJson)]
    pub fn nearest_json(
        &self,
        xs: &[f64],
        ys: &[f64],
        max_distance_meters: Option<f64>,
        crs_mode: Option<String>,
    ) -> Result<String, JsValue> {
        let crs = match crs_mode.as_deref() {
            Some(c) => CrsMode::parse(c).map_err(to_js_err)?,
            None => CrsMode::Geographic,
        };
        let res = self
            .inner
            .nearest_batch(xs, ys, None, max_distance_meters, crs)
            .map_err(to_js_err)?;
        serde_json::to_string(&WasmLineNearestJson {
            line_ids: res.ids,
            edge_indices: res.edge_indices,
            distances: res.distances,
            snap_xs: res.snap_xs,
            snap_ys: res.snap_ys,
            fractions: res.fractions,
        })
        .map_err(|e| to_js_err(e.to_string()))
    }

    /// Batch radius snapping over `(xs, ys)`, deduplicated to the closest segment per line.
    #[wasm_bindgen(js_name = withinToleranceJson)]
    pub fn within_tolerance_json(
        &self,
        xs: &[f64],
        ys: &[f64],
        radius_meters: f64,
        crs_mode: Option<String>,
    ) -> Result<String, JsValue> {
        let crs = match crs_mode.as_deref() {
            Some(c) => CrsMode::parse(c).map_err(to_js_err)?,
            None => CrsMode::Geographic,
        };
        let res = self
            .inner
            .within_tolerance(xs, ys, None, radius_meters, crs)
            .map_err(to_js_err)?;
        serde_json::to_string(&WasmLineWithinToleranceJson {
            query_indices: res.query_indices,
            line_ids: res.line_ids,
            edge_indices: res.edge_indices,
            distances: res.distances,
            snap_xs: res.snap_xs,
            snap_ys: res.snap_ys,
            fractions: res.fractions,
        })
        .map_err(|e| to_js_err(e.to_string()))
    }
}

// ---------------------------------------------------------------------------
// NetworkGraph (CSR .graph.bin R2 range-backed outage tracing)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WasmTraceJson {
    is_reachable: Vec<bool>,
    hop_count: Vec<i32>,
    network_distance_m: Vec<Option<f64>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WasmComponentsJson {
    component_id: Vec<u32>,
    component_size: Vec<u32>,
    is_isolated: Vec<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WasmShortestPathJson {
    found: bool,
    node_ids: Vec<u32>,
    edge_indices: Vec<u32>,
    total_cost: Option<f64>,
}

#[wasm_bindgen(js_name = NetworkGraph)]
pub struct WasmNetworkGraph {
    inner: NetworkGraph,
}

#[wasm_bindgen(js_class = NetworkGraph)]
impl WasmNetworkGraph {
    /// Deserializes a compact binary CSR `.graph.bin` buffer (e.g. fetched from Cloudflare R2).
    #[wasm_bindgen(js_name = fromBytes)]
    pub fn from_bytes(csr_bytes: &[u8]) -> Result<WasmNetworkGraph, JsValue> {
        let inner = NetworkGraph::from_csr_bytes(csr_bytes).map_err(to_js_err)?;
        Ok(WasmNetworkGraph { inner })
    }

    #[wasm_bindgen(js_name = numNodes)]
    pub fn num_nodes(&self) -> u32 {
        self.inner.num_nodes
    }

    #[wasm_bindgen(js_name = numEdges)]
    pub fn num_edges(&self) -> usize {
        self.inner.edges.len()
    }

    /// Runs live upstream/downstream/both outage tracing from `seeds` and returns JSON metrics.
    #[wasm_bindgen(js_name = traceJson)]
    pub fn trace_json(
        &self,
        seeds: &[u32],
        direction: &str,
        max_distance_meters: Option<f64>,
        max_hops: Option<u32>,
    ) -> Result<String, JsValue> {
        let dir = TraceDirection::parse(direction).map_err(to_js_err)?;
        let tr = self.inner.trace(&TraceOpts {
            seeds: seeds.to_vec(),
            direction: dir,
            max_distance_m: max_distance_meters,
            max_hops,
        });
        let payload = WasmTraceJson {
            is_reachable: tr.is_reachable,
            hop_count: tr.hop_count,
            network_distance_m: tr
                .network_distance_m
                .into_iter()
                .map(|d| d.is_finite().then_some(d))
                .collect(),
        };
        serde_json::to_string(&payload).map_err(|e| to_js_err(e.to_string()))
    }

    /// Runs live upstream/downstream/both tracing and returns a flat `Uint32Array` of reachable
    /// edge indices (zero JSON serialization overhead — ideal for sparse subgraphs in Edge Workers).
    #[wasm_bindgen(js_name = traceReachableEdgeIds)]
    pub fn trace_reachable_edge_ids(
        &self,
        seeds: &[u32],
        direction: &str,
        max_distance_meters: Option<f64>,
        max_hops: Option<u32>,
    ) -> Result<Vec<u32>, JsValue> {
        let dir = TraceDirection::parse(direction).map_err(to_js_err)?;
        Ok(self.inner.trace_reachable_edge_ids(&TraceOpts {
            seeds: seeds.to_vec(),
            direction: dir,
            max_distance_m: max_distance_meters,
            max_hops,
        }))
    }

    /// Computes connected components and returns a flat `Uint32Array` of per-edge component IDs
    /// (zero JSON serialization overhead).
    #[wasm_bindgen(js_name = connectedComponentIds)]
    pub fn connected_component_ids(&self) -> Vec<u32> {
        self.inner.connected_components().component_id
    }

    /// Computes connected components and returns JSON `{ componentId, componentSize, isIsolated }`.
    #[wasm_bindgen(js_name = connectedComponentsJson)]
    pub fn connected_components_json(&self) -> Result<String, JsValue> {
        let c = self.inner.connected_components();
        let payload = WasmComponentsJson {
            component_id: c.component_id,
            component_size: c.component_size,
            is_isolated: c.is_isolated,
        };
        serde_json::to_string(&payload).map_err(|e| to_js_err(e.to_string()))
    }

    /// Computes least-cost shortest path via Dijkstra and returns JSON `{ found, nodeIds, edgeIndices, totalCost }`.
    #[wasm_bindgen(js_name = shortestPathJson)]
    pub fn shortest_path_json(&self, from_node: u32, to_node: u32) -> Result<String, JsValue> {
        let payload = match self.inner.shortest_path(from_node, to_node) {
            Some(sp) => WasmShortestPathJson {
                found: true,
                node_ids: sp.node_ids,
                edge_indices: sp.edge_indices,
                total_cost: Some(sp.total_cost),
            },
            None => WasmShortestPathJson {
                found: false,
                node_ids: Vec::new(),
                edge_indices: Vec::new(),
                total_cost: None,
            },
        };
        serde_json::to_string(&payload).map_err(|e| to_js_err(e.to_string()))
    }
}

// ---------------------------------------------------------------------------
// Standalone Tile Clipping, Length & Triangulation Helpers
// ---------------------------------------------------------------------------

/// Clips a single WKB geometry against `[minX, minY, maxX, maxY]`, returning clipped WKB or `undefined`.
#[wasm_bindgen(js_name = clipWkbToBounds)]
pub fn clip_wkb_to_bounds(
    wkb: &[u8],
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> Result<Option<Vec<u8>>, JsValue> {
    let mut res = clip_to_bounds(&[Some(wkb)], [min_x, min_y, max_x, max_y]).map_err(to_js_err)?;
    Ok(res.pop().flatten())
}

/// Computes the length of a WKB `LineString`/`MultiLineString` in meters (`"geographic"` or `"projected"`).
#[wasm_bindgen(js_name = geometryLengthWkb)]
pub fn geometry_length_wkb(wkb: &[u8], crs_mode: &str) -> Result<f64, JsValue> {
    let crs = CrsMode::parse(crs_mode).map_err(to_js_err)?;
    let res = batch_geometry_length_wkb(&[Some(wkb)], crs).map_err(to_js_err)?;
    Ok(res.first().and_then(|o| *o).unwrap_or(0.0))
}

#[wasm_bindgen(js_name = Triangulation)]
pub struct WasmTriangulation {
    vertices: Vec<f64>,
    indices: Vec<u32>,
}

#[wasm_bindgen(js_class = Triangulation)]
impl WasmTriangulation {
    #[wasm_bindgen(getter)]
    pub fn vertices(&self) -> Vec<f64> {
        self.vertices.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn indices(&self) -> Vec<u32> {
        self.indices.clone()
    }
}

/// Triangulates a single WKB `Polygon`/`MultiPolygon` using `geo` (`earcut`).
#[wasm_bindgen(js_name = triangulatePolygonWkb)]
pub fn triangulate_polygon_wkb(wkb: &[u8]) -> Result<WasmTriangulation, JsValue> {
    let res = triangulate_polygons_wkb(&[Some(wkb)]).map_err(to_js_err)?;
    Ok(WasmTriangulation {
        vertices: res.vertices,
        indices: res.indices,
    })
}

/// Computes `[minX, minY, maxX, maxY]` for a single WKB geometry, returning `undefined` if empty.
#[wasm_bindgen(js_name = geometryBoundsWkb)]
pub fn geometry_bounds_wkb(wkb: &[u8]) -> Result<Option<Vec<f64>>, JsValue> {
    let bounds = geometry_bounds_single_wkb(wkb).map_err(to_js_err)?;
    Ok(bounds.map(|b| b.to_vec()))
}

/// Simplifies a single WKB geometry in its native coordinate units (`"rdp"` or `"vw"`).
#[wasm_bindgen(js_name = simplifyWkb)]
pub fn simplify_wkb(
    wkb: &[u8],
    tolerance: f64,
    algorithm: Option<String>,
    preserve_topology: Option<bool>,
) -> Result<Vec<u8>, JsValue> {
    let alg = match algorithm.as_deref() {
        Some(a) => SimplifyAlgorithm::parse(a).map_err(to_js_err)?,
        None => SimplifyAlgorithm::Rdp,
    };
    simplify_single_wkb(wkb, tolerance, alg, preserve_topology.unwrap_or(false)).map_err(to_js_err)
}

/// Computes `[x, y]` centroid (`"centroid"`) or guaranteed interior point (`"interior_point"`)
/// for a single WKB geometry, returning `undefined` if empty/degenerate.
#[wasm_bindgen(js_name = polygonCentroidWkb)]
pub fn polygon_centroid_wkb(wkb: &[u8], mode: Option<String>) -> Result<Option<Vec<f64>>, JsValue> {
    let m = match mode.as_deref() {
        Some(s) => CentroidMode::parse(s).map_err(to_js_err)?,
        None => CentroidMode::Centroid,
    };
    let pt = polygon_centroid_single_wkb(wkb, m).map_err(to_js_err)?;
    Ok(pt.map(|p| p.to_vec()))
}

// ---------------------------------------------------------------------------
// Regular-Grid Raster Primitives (Zero-JSON TypedArray returns for 60 FPS)
// ---------------------------------------------------------------------------

#[wasm_bindgen(js_name = GridIsolines)]
pub struct WasmGridIsolines {
    vertices: Vec<f64>,
    line_offsets: Vec<u32>,
    level_values: Vec<f32>,
}

#[wasm_bindgen(js_class = GridIsolines)]
impl WasmGridIsolines {
    #[wasm_bindgen(getter)]
    pub fn vertices(&self) -> Vec<f64> {
        self.vertices.clone()
    }

    /// Half-size `Float32Array` vertex view (~1 m precision at 180° lon) for fast Canvas2D/WebGL transfer.
    #[wasm_bindgen(getter, js_name = verticesF32)]
    pub fn vertices_f32(&self) -> Vec<f32> {
        self.vertices.iter().map(|&v| v as f32).collect()
    }

    #[wasm_bindgen(getter, js_name = lineOffsets)]
    pub fn line_offsets(&self) -> Vec<u32> {
        self.line_offsets.clone()
    }

    #[wasm_bindgen(getter, js_name = levelValues)]
    pub fn level_values(&self) -> Vec<f32> {
        self.level_values.clone()
    }
}

#[wasm_bindgen(js_name = GridContourMesh)]
pub struct WasmGridContourMesh {
    inner: ContourTriangulationResult,
}

#[wasm_bindgen(js_class = GridContourMesh)]
impl WasmGridContourMesh {
    /// Interleaved 2D `Float32Array` vertices `[x0, y0, x1, y1, ...]` for direct GPU `ARRAY_BUFFER` upload.
    #[wasm_bindgen(getter, js_name = verticesF32)]
    pub fn vertices_f32(&self) -> Vec<f32> {
        self.inner.vertices_f32.clone()
    }

    /// Globally vertex-offset `Uint32Array` triangle indices for a single `ELEMENT_ARRAY_BUFFER`.
    #[wasm_bindgen(getter, js_name = triangleIndices)]
    pub fn triangle_indices(&self) -> Vec<u32> {
        self.inner.triangle_indices.clone()
    }

    /// Per-band index slice offsets (`length == bandMin.length + 1`) for one `drawElements` call per band.
    #[wasm_bindgen(getter, js_name = bandIndexOffsets)]
    pub fn band_index_offsets(&self) -> Vec<u32> {
        self.inner.band_index_offsets.clone()
    }

    #[wasm_bindgen(getter, js_name = bandMin)]
    pub fn band_min(&self) -> Vec<f32> {
        self.inner.band_min.clone()
    }

    #[wasm_bindgen(getter, js_name = bandMax)]
    pub fn band_max(&self) -> Vec<f32> {
        self.inner.band_max.clone()
    }
}

#[wasm_bindgen(js_name = GridContourPolygons)]
pub struct WasmGridContourPolygons {
    inner: ContourPolygonsResult,
}

#[wasm_bindgen(js_class = GridContourPolygons)]
impl WasmGridContourPolygons {
    #[wasm_bindgen(getter)]
    pub fn vertices(&self) -> Vec<f64> {
        self.inner.vertices.clone()
    }

    /// Half-size `Float32Array` vertex view (~1 m precision at 180° lon) for fast Canvas2D/WebGL transfer.
    #[wasm_bindgen(getter, js_name = verticesF32)]
    pub fn vertices_f32(&self) -> Vec<f32> {
        self.inner.vertices.iter().map(|&v| v as f32).collect()
    }

    #[wasm_bindgen(getter, js_name = ringOffsets)]
    pub fn ring_offsets(&self) -> Vec<u32> {
        self.inner.ring_offsets.clone()
    }

    #[wasm_bindgen(getter, js_name = bandIndices)]
    pub fn band_indices(&self) -> Vec<u32> {
        self.inner.band_indices.clone()
    }

    #[wasm_bindgen(getter, js_name = bandMin)]
    pub fn band_min(&self) -> Vec<f32> {
        self.inner.band_min.clone()
    }

    #[wasm_bindgen(getter, js_name = bandMax)]
    pub fn band_max(&self) -> Vec<f32> {
        self.inner.band_max.clone()
    }

    /// Triangulates all contour bands via `earcut` while preserving interior holes, returning
    /// GPU-ready `verticesF32`, globally vertex-offset `triangleIndices`, and `bandIndexOffsets`.
    pub fn triangulate(&self) -> WasmGridContourMesh {
        WasmGridContourMesh {
            inner: self.inner.triangulate(),
        }
    }
}

/// Bilinearly samples a single `(x, y)` coordinate from a flat row-major `Float32Array` grid.
/// Returns `NaN` for out-of-bounds coordinates or cells touching `NaN`.
#[wasm_bindgen(js_name = sampleGridBilinear)]
#[allow(clippy::too_many_arguments)]
pub fn wasm_sample_grid_bilinear(
    grid: &[f32],
    width: usize,
    height: usize,
    lon_min: f64,
    lat_min: f64,
    dx: f64,
    dy: f64,
    x: f64,
    y: f64,
) -> Result<f32, JsValue> {
    let spec = GridSpec {
        width,
        height,
        lon_min,
        lat_min,
        dx,
        dy,
    };
    spec.validate(grid.len()).map_err(to_js_err)?;
    Ok(sample_grid_bilinear(grid, &spec, x, y))
}

/// Batch bilinear sampling over `(xs, ys)` returning a `Float32Array`.
#[wasm_bindgen(js_name = sampleGridBilinearBatch)]
#[allow(clippy::too_many_arguments)]
pub fn wasm_sample_grid_bilinear_batch(
    grid: &[f32],
    width: usize,
    height: usize,
    lon_min: f64,
    lat_min: f64,
    dx: f64,
    dy: f64,
    xs: &[f64],
    ys: &[f64],
) -> Result<Vec<f32>, JsValue> {
    let spec = GridSpec {
        width,
        height,
        lon_min,
        lat_min,
        dx,
        dy,
    };
    sample_grid_bilinear_batch(grid, &spec, xs, ys).map_err(to_js_err)
}

/// Linearly interpolates two equal-length `Float32Array` frames (`a + (b - a) * t`).
#[wasm_bindgen(js_name = lerpGridFrames)]
pub fn wasm_lerp_grid_frames(
    frame_a: &[f32],
    frame_b: &[f32],
    t: f32,
) -> Result<Vec<f32>, JsValue> {
    lerp_grid_frames(frame_a, frame_b, t).map_err(to_js_err)
}

/// Extracts stitched marching-squares isoline polylines for `levels` as flat typed buffers.
#[wasm_bindgen(js_name = isolinesFromGrid)]
#[allow(clippy::too_many_arguments)]
pub fn wasm_isolines_from_grid(
    grid: &[f32],
    width: usize,
    height: usize,
    lon_min: f64,
    lat_min: f64,
    dx: f64,
    dy: f64,
    levels: &[f32],
) -> Result<WasmGridIsolines, JsValue> {
    let spec = GridSpec {
        width,
        height,
        lon_min,
        lat_min,
        dx,
        dy,
    };
    let res = isolines_from_grid(grid, &spec, levels).map_err(to_js_err)?;
    Ok(WasmGridIsolines {
        vertices: res.vertices,
        line_offsets: res.line_offsets,
        level_values: res.level_values,
    })
}

/// Extracts watertight filled contour-band rings between consecutive `thresholds` as flat typed buffers.
#[wasm_bindgen(js_name = contourPolygonsFromGrid)]
#[allow(clippy::too_many_arguments)]
pub fn wasm_contour_polygons_from_grid(
    grid: &[f32],
    width: usize,
    height: usize,
    lon_min: f64,
    lat_min: f64,
    dx: f64,
    dy: f64,
    thresholds: &[f32],
) -> Result<WasmGridContourPolygons, JsValue> {
    let spec = GridSpec {
        width,
        height,
        lon_min,
        lat_min,
        dx,
        dy,
    };
    let inner = contour_polygons_from_grid(grid, &spec, thresholds).map_err(to_js_err)?;
    Ok(WasmGridContourPolygons { inner })
}

#[wasm_bindgen(js_name = GridPolygonWeights)]
pub struct WasmGridPolygonWeights {
    inner: GridPolygonWeightsResult,
}

#[wasm_bindgen(js_class = GridPolygonWeights)]
impl WasmGridPolygonWeights {
    #[wasm_bindgen(getter, js_name = polygonIndices)]
    pub fn polygon_indices(&self) -> Vec<u32> {
        self.inner.polygon_indices.clone()
    }

    #[wasm_bindgen(getter, js_name = cellIndices)]
    pub fn cell_indices(&self) -> Vec<u32> {
        self.inner.cell_indices.clone()
    }

    #[wasm_bindgen(getter, js_name = areaWeights)]
    pub fn area_weights(&self) -> Vec<f64> {
        self.inner.area_weights.clone()
    }
}

/// Computes exact normalized cell-to-polygon area weights (`sum == 1.0` per matched polygon)
/// from packed WKB polygons `(wkb_data, offsets)` against a regular `GridSpec`.
#[wasm_bindgen(js_name = gridPolygonWeights)]
#[allow(clippy::too_many_arguments)]
pub fn wasm_grid_polygon_weights(
    width: usize,
    height: usize,
    lon_min: f64,
    lat_min: f64,
    dx: f64,
    dy: f64,
    wkb_data: &[u8],
    offsets: &[u32],
    crs_mode: Option<String>,
) -> Result<WasmGridPolygonWeights, JsValue> {
    if offsets.is_empty() {
        return Err(to_js_err(
            "offsets length must be >= 1 (num_polygons + 1)".to_string(),
        ));
    }
    let crs = match crs_mode.as_deref() {
        Some(c) => CrsMode::parse(c).map_err(to_js_err)?,
        None => CrsMode::Geographic,
    };
    let n = offsets.len() - 1;
    let mut slices: Vec<Option<&[u8]>> = Vec::with_capacity(n);
    for i in 0..n {
        let start = offsets[i] as usize;
        let end = offsets[i + 1] as usize;
        if end < start || end > wkb_data.len() {
            return Err(to_js_err(format!(
                "invalid WKB slice offsets [{start}..{end}] at polygon {i}"
            )));
        }
        if start == end {
            slices.push(None);
        } else {
            slices.push(Some(&wkb_data[start..end]));
        }
    }
    let spec = GridSpec {
        width,
        height,
        lon_min,
        lat_min,
        dx,
        dy,
    };
    let inner = grid_polygon_weights(&spec, &slices, crs).map_err(to_js_err)?;
    Ok(WasmGridPolygonWeights { inner })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_crate_reports_core_version() {
        assert!(!spatial_core_version().is_empty());
        // Note: `cargo test --workspace` unifies features with `bun-polars-ffi` (enabling `parallel`).
        // On `wasm32`, `parallel` is always disabled regardless of Cargo feature unification.
        #[cfg(target_arch = "wasm32")]
        assert!(!is_parallel_enabled());
    }

    #[test]
    fn csr_network_roundtrip_and_trace_json() {
        let net = NetworkGraph::from_edges(&[0, 1], &[1, 2], &[10.0, 20.0], None, true).unwrap();
        let csr = net.to_csr_bytes();

        let wasm_net = WasmNetworkGraph::from_bytes(&csr).unwrap();
        assert_eq!(wasm_net.num_nodes(), 3);
        assert_eq!(wasm_net.num_edges(), 2);

        let tr_json = wasm_net.trace_json(&[0], "downstream", None, None).unwrap();
        assert!(tr_json.contains("\"isReachable\":[true,true]"));

        let sp_json = wasm_net.shortest_path_json(0, 2).unwrap();
        assert!(sp_json.contains("\"found\":true"));
        assert!(sp_json.contains("\"totalCost\":30.0"));
    }

    #[test]
    fn golden_v1_graph_bin_fixture_matches_spec() {
        const GOLDEN: &[u8] =
            include_bytes!("../../../packages/bun-polars/test/fixtures/golden-v1.graph.bin");
        let wasm_net = WasmNetworkGraph::from_bytes(GOLDEN).unwrap();
        assert_eq!(wasm_net.num_nodes(), 4);
        assert_eq!(wasm_net.num_edges(), 3);
        // Edge 1 (0->1) and Edge 2 (1->2) are open; Edge 0 (2->3) is closed
        let reachable = wasm_net
            .trace_reachable_edge_ids(&[0], "downstream", None, None)
            .unwrap();
        assert_eq!(reachable, vec![1, 2]);
        let sp_json = wasm_net.shortest_path_json(0, 2).unwrap();
        assert!(sp_json.contains("\"edgeIndices\":[1,2]"));
        assert!(sp_json.contains("\"totalCost\":30.0"));
    }
}
