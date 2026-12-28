//! Arrow <-> `cosmkiwi-spatial-core` glue layer.
//!
//! Extracts contiguous slices from Polars `DataFrame`s, invokes pure-Rust spatial
//! and graph routines in `cosmkiwi-spatial-core`, and wraps returned buffers back
//! into Polars `DataFrame`s or raw `TypedArray` byte payloads.

use cosmkiwi_spatial_core::clipping::{
    AllocateOpts, AllocationMode, BoundaryMode, allocate_lines_to_polygons, clip_to_bounds,
};
use cosmkiwi_spatial_core::geom_prep::{
    CentroidMode, SimplifyAlgorithm, geometry_bounds_wkb, polygon_centroids_wkb, simplify_wkb,
};
use cosmkiwi_spatial_core::grid::{
    GridSpec, contour_polygons_from_grid, contour_polygons_to_wkb, grid_polygon_weights,
    isolines_from_grid, isolines_to_wkb, lerp_grid_frames, sample_grid_bilinear_batch,
};
use cosmkiwi_spatial_core::length::{CrsMode, batch_geometry_length_wkb, coords_length};
use cosmkiwi_spatial_core::line_index::LineIndex;
use cosmkiwi_spatial_core::network::{
    CycleHandling, NetworkGraph, ShortestPathResult, TraceDirection, TraceOpts,
};
use cosmkiwi_spatial_core::par;
use cosmkiwi_spatial_core::point_index::PointIndex;
use cosmkiwi_spatial_core::spatial_index::{MatchStrategy, SpatialIndex};
use cosmkiwi_spatial_core::triangulate::{TriangulationResult, triangulate_polygons_wkb};
use polars::prelude::*;
use serde::{Deserialize, Serialize};

fn extract_wkb_slices(series: &Series) -> Result<Vec<Option<&[u8]>>, String> {
    let ca = series
        .binary()
        .map_err(|e| format!("expected Binary WKB column '{}': {e}", series.name()))?;
    Ok(ca.iter().collect())
}

fn extract_f64_vec(df: &DataFrame, col_name: &str) -> Result<(Vec<f64>, Option<Vec<u8>>), String> {
    let col = df.column(col_name).map_err(|e| e.to_string())?;
    let series = col
        .as_materialized_series()
        .cast(&DataType::Float64)
        .map_err(|e| format!("failed to cast column '{col_name}' to Float64: {e}"))?
        .rechunk();
    let ca = series.f64().map_err(|e| e.to_string())?;
    let has_nulls = ca.null_count() > 0;
    let mut vals = Vec::with_capacity(ca.len());
    let mut mask = if has_nulls {
        Some(Vec::with_capacity(ca.len()))
    } else {
        None
    };
    for opt in ca.iter() {
        match opt {
            Some(v) => {
                vals.push(v);
                if let Some(m) = &mut mask {
                    m.push(1);
                }
            }
            None => {
                vals.push(0.0);
                if let Some(m) = &mut mask {
                    m.push(0);
                }
            }
        }
    }
    Ok((vals, mask))
}

fn extract_u32_vec(df: &DataFrame, col_name: &str) -> Result<Vec<u32>, String> {
    let col = df.column(col_name).map_err(|e| e.to_string())?;
    let series = col
        .as_materialized_series()
        .cast(&DataType::UInt32)
        .map_err(|e| format!("failed to cast column '{col_name}' to UInt32: {e}"))?
        .rechunk();
    let ca = series.u32().map_err(|e| e.to_string())?;
    ca.iter()
        .enumerate()
        .map(|(i, opt)| opt.ok_or_else(|| format!("null value in '{col_name}' at row {i}")))
        .collect()
}

fn extract_bool_vec(df: &DataFrame, col_name: &str) -> Result<Vec<bool>, String> {
    let col = df.column(col_name).map_err(|e| e.to_string())?;
    let series = col
        .as_materialized_series()
        .cast(&DataType::Boolean)
        .map_err(|e| format!("failed to cast column '{col_name}' to Boolean: {e}"))?
        .rechunk();
    let ca = series.bool().map_err(|e| e.to_string())?;
    Ok(ca.iter().map(|opt| opt.unwrap_or(true)).collect())
}

// ---------------------------------------------------------------------------
// SpatialIndex
// ---------------------------------------------------------------------------

pub fn spatial_index_from_df(
    df: &DataFrame,
    id_col: &str,
    geom_col: &str,
) -> Result<SpatialIndex, String> {
    let id_series = df
        .column(id_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .cast(&DataType::String)
        .map_err(|e| format!("failed to cast id column '{id_col}' to String: {e}"))?
        .rechunk();
    let ids: Vec<String> = id_series
        .str()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|opt| opt.unwrap_or("").to_string())
        .collect();

    let geom_series = df
        .column(geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;

    SpatialIndex::from_wkb(ids, &wkbs)
}

pub fn query_points_on_df(
    index: &SpatialIndex,
    df: &DataFrame,
    x_col: &str,
    y_col: &str,
    target_col: &str,
) -> Result<DataFrame, String> {
    let (xs, x_val) = extract_f64_vec(df, x_col)?;
    let (ys, y_val) = extract_f64_vec(df, y_col)?;

    let combined_val: Option<Vec<u8>> = match (x_val, y_val) {
        (None, None) => None,
        (Some(m), None) | (None, Some(m)) => Some(m),
        (Some(a), Some(b)) => Some(
            a.iter()
                .zip(b.iter())
                .map(|(&va, &vb)| u8::from(va != 0 && vb != 0))
                .collect(),
        ),
    };

    let matched = index.query_points(&xs, &ys, combined_val.as_deref())?;
    let mut out = df.clone();
    let series = Series::new(target_col.into(), matched);
    out.with_column(series.into()).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn query_wkb_on_df(
    index: &SpatialIndex,
    df: &DataFrame,
    geom_col: &str,
    target_col: &str,
    strategy_str: &str,
) -> Result<DataFrame, String> {
    let strategy = MatchStrategy::parse(strategy_str)?;
    let geom_series = df
        .column(geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    let matched = index.query_geometries_wkb(&wkbs, strategy)?;

    let mut out = df.clone();
    let series = Series::new(target_col.into(), matched);
    out.with_column(series.into()).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn spatial_index_nearest_coords_df(
    index: &SpatialIndex,
    xs: &[f64],
    ys: &[f64],
    req: &PointNearestRequest,
) -> Result<DataFrame, String> {
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };
    let res = index.nearest_batch(xs, ys, None, req.max_distance_meters, crs)?;
    let dist_vals: Vec<f64> = res
        .distances
        .into_iter()
        .map(|d| d.unwrap_or(f64::NAN))
        .collect();
    let cols: Vec<Column> = vec![
        Series::new("target_id".into(), res.ids).into(),
        Series::new("distance_m".into(), dist_vals).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn spatial_index_match_nearest_df(
    index: &SpatialIndex,
    df: &DataFrame,
    req: &PointNearestRequest,
) -> Result<DataFrame, String> {
    let x_col = req
        .x_col
        .as_deref()
        .ok_or_else(|| "xCol is required for SpatialIndex.matchNearest".to_string())?;
    let y_col = req
        .y_col
        .as_deref()
        .ok_or_else(|| "yCol is required for SpatialIndex.matchNearest".to_string())?;
    let target_col = req.target_col.as_deref().unwrap_or("nearest_id");
    let distance_col = req.distance_col.as_deref().unwrap_or("distance_m");
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };

    let (xs, x_val) = extract_f64_vec(df, x_col)?;
    let (ys, y_val) = extract_f64_vec(df, y_col)?;
    let validity = combine_validity(x_val, y_val);

    let res = index.nearest_batch(&xs, &ys, validity.as_deref(), req.max_distance_meters, crs)?;
    let mut out = df.clone();
    out.with_column(Series::new(target_col.into(), res.ids).into())
        .map_err(|e| e.to_string())?;
    out.with_column(Series::new(distance_col.into(), res.distances).into())
        .map_err(|e| e.to_string())?;
    Ok(out)
}

// ---------------------------------------------------------------------------
// Length, Allocation, Bounds Clipping & Triangulation
// ---------------------------------------------------------------------------

pub fn df_geometry_length(
    df: &DataFrame,
    geom_col: &str,
    target_col: &str,
    crs_str: &str,
) -> Result<DataFrame, String> {
    let crs = CrsMode::parse(crs_str)?;
    let geom_series = df
        .column(geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();

    let lengths: Vec<Option<f64>> = match geom_series.dtype() {
        DataType::Binary => {
            let wkbs = extract_wkb_slices(&geom_series)?;
            batch_geometry_length_wkb(&wkbs, crs)?
        }
        DataType::List(_) => {
            let cast_list = geom_series
                .cast(&DataType::List(Box::new(DataType::Float64)))
                .map_err(|e| {
                    format!("failed to cast List column '{geom_col}' to List(Float64): {e}")
                })?
                .rechunk();
            let list_ca = cast_list.list().map_err(|e| e.to_string())?;
            let rows: Vec<Option<Vec<f64>>> = (0..list_ca.len())
                .map(|i| {
                    list_ca.get_as_series(i).map(|s| {
                        s.f64()
                            .map(|ca| ca.into_no_null_iter().collect::<Vec<f64>>())
                            .unwrap_or_default()
                    })
                })
                .collect();
            par::map_slice(&rows, |opt| opt.as_deref().map(|xy| coords_length(xy, crs)))
        }
        other => {
            return Err(format!(
                "geometryLength expects Binary (WKB) or List(Float64) column, got '{geom_col}' of dtype {other}"
            ));
        }
    };

    let mut out = df.clone();
    let series = Series::new(target_col.into(), lengths);
    out.with_column(series.into()).map_err(|e| e.to_string())?;
    Ok(out)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AllocateLinesRequest {
    pub geom_col: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub boundary_mode: Option<String>,
    #[serde(default)]
    pub include_unallocated: Option<bool>,
    #[serde(default)]
    pub preserve_parent_columns: Option<bool>,
    #[serde(default)]
    pub crs_mode: Option<String>,
}

pub fn df_allocate_lines(
    df: &DataFrame,
    index: &SpatialIndex,
    req: &AllocateLinesRequest,
) -> Result<DataFrame, String> {
    let opts = AllocateOpts {
        mode: match &req.mode {
            Some(m) => AllocationMode::parse(m)?,
            None => AllocationMode::Weights,
        },
        boundary_mode: match &req.boundary_mode {
            Some(b) => BoundaryMode::parse(b)?,
            None => BoundaryMode::Split,
        },
        include_unallocated: req.include_unallocated.unwrap_or(false),
        crs: match &req.crs_mode {
            Some(c) => CrsMode::parse(c)?,
            None => CrsMode::Geographic,
        },
    };
    let preserve_parent = req
        .preserve_parent_columns
        .unwrap_or(opts.mode == AllocationMode::Clipped);

    let geom_series = df
        .column(&req.geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    let rows = allocate_lines_to_polygons(index, &wkbs, opts)?;

    let mut row_idx = Vec::with_capacity(rows.len());
    let mut poly_id = Vec::with_capacity(rows.len());
    let mut allocated_m = Vec::with_capacity(rows.len());
    let mut share = Vec::with_capacity(rows.len());
    let mut clipped_geom = if opts.mode == AllocationMode::Clipped {
        Some(Vec::with_capacity(rows.len()))
    } else {
        None
    };

    for r in rows {
        row_idx.push(r.row_idx);
        poly_id.push(r.poly_id);
        allocated_m.push(r.allocated_m);
        share.push(r.share);
        if let Some(cg) = &mut clipped_geom {
            cg.push(r.clipped_wkb);
        }
    }

    let len_col_name = if opts.mode == AllocationMode::Clipped {
        "clipped_length_m"
    } else {
        "allocated_m"
    };

    if preserve_parent {
        let idx_ca = IdxCa::from_vec("row_idx".into(), row_idx.clone());
        let mut out = df.take(&idx_ca).map_err(|e| e.to_string())?;
        out.with_column(Series::new("row_idx".into(), row_idx).into())
            .map_err(|e| e.to_string())?;
        out.with_column(Series::new("poly_id".into(), poly_id).into())
            .map_err(|e| e.to_string())?;
        out.with_column(Series::new(len_col_name.into(), allocated_m).into())
            .map_err(|e| e.to_string())?;
        out.with_column(Series::new("share".into(), share).into())
            .map_err(|e| e.to_string())?;
        if let Some(cg) = clipped_geom {
            out.with_column(Series::new("clipped_geom".into(), cg).into())
                .map_err(|e| e.to_string())?;
        }
        return Ok(out);
    }

    let mut cols: Vec<Column> = vec![
        Series::new("row_idx".into(), row_idx).into(),
        Series::new("poly_id".into(), poly_id).into(),
        Series::new(len_col_name.into(), allocated_m).into(),
        Series::new("share".into(), share).into(),
    ];

    if let Some(cg) = clipped_geom {
        cols.push(Series::new("clipped_geom".into(), cg).into());
    }

    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn df_clip_to_bounds(
    df: &DataFrame,
    geom_col: &str,
    target_col: &str,
    bounds: [f64; 4],
) -> Result<DataFrame, String> {
    let geom_series = df
        .column(geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    let clipped = clip_to_bounds(&wkbs, bounds)?;

    let mut out = df.clone();
    let series = Series::new(target_col.into(), clipped);
    out.with_column(series.into()).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn df_triangulate_polygons(
    df: &DataFrame,
    geom_col: &str,
) -> Result<TriangulationResult, String> {
    let geom_series = df
        .column(geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    triangulate_polygons_wkb(&wkbs)
}

// ---------------------------------------------------------------------------
// Geometry Preparation (Bounds, Simplify, Centroids)
// ---------------------------------------------------------------------------

pub fn df_geometry_bounds(df: &DataFrame, geom_col: &str) -> Result<DataFrame, String> {
    let geom_series = df
        .column(geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    let batch = geometry_bounds_wkb(&wkbs)?;

    let to_opt = |vals: &[f64]| -> Vec<Option<f64>> {
        vals.iter()
            .zip(batch.validity.iter())
            .map(|(&v, &ok)| if ok == 1 { Some(v) } else { None })
            .collect()
    };

    let cols: Vec<Column> = vec![
        Series::new("min_x".into(), to_opt(&batch.min_x)).into(),
        Series::new("min_y".into(), to_opt(&batch.min_y)).into(),
        Series::new("max_x".into(), to_opt(&batch.max_x)).into(),
        Series::new("max_y".into(), to_opt(&batch.max_y)).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimplifyRequest {
    pub geom_col: String,
    pub target_col: Option<String>,
    pub tolerance: f64,
    #[serde(default)]
    pub algorithm: Option<String>,
    #[serde(default)]
    pub preserve_topology: Option<bool>,
}

pub fn df_simplify(df: &DataFrame, req: &SimplifyRequest) -> Result<DataFrame, String> {
    let alg = match req.algorithm.as_deref() {
        Some(a) => SimplifyAlgorithm::parse(a)?,
        None => SimplifyAlgorithm::Rdp,
    };
    let geom_series = df
        .column(&req.geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    let simplified = simplify_wkb(
        &wkbs,
        req.tolerance,
        alg,
        req.preserve_topology.unwrap_or(false),
    )?;
    let target = req.target_col.as_deref().unwrap_or(&req.geom_col);
    let slices: Vec<Option<&[u8]>> = simplified.iter().map(|o| o.as_deref()).collect();
    let mut out = df.clone();
    out.with_column(Series::new(target.into(), slices).into())
        .map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn df_polygon_centroids(
    df: &DataFrame,
    geom_col: &str,
    mode_str: &str,
) -> Result<DataFrame, String> {
    let mode = CentroidMode::parse(mode_str)?;
    let geom_series = df
        .column(geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    let batch = polygon_centroids_wkb(&wkbs, mode)?;

    let xs: Vec<Option<f64>> = batch
        .x
        .iter()
        .zip(batch.validity.iter())
        .map(|(&v, &ok)| if ok == 1 { Some(v) } else { None })
        .collect();
    let ys: Vec<Option<f64>> = batch
        .y
        .iter()
        .zip(batch.validity.iter())
        .map(|(&v, &ok)| if ok == 1 { Some(v) } else { None })
        .collect();

    let cols: Vec<Column> = vec![
        Series::new("x".into(), xs).into(),
        Series::new("y".into(), ys).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// NetworkGraph
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkFromEdgesRequest {
    pub from_col: String,
    pub to_col: String,
    #[serde(default)]
    pub length_col: Option<String>,
    #[serde(default)]
    pub weight_col: Option<String>,
    #[serde(default)]
    pub open_col: Option<String>,
    #[serde(default)]
    pub directed: Option<bool>,
}

pub fn network_from_edges_df(
    df: &DataFrame,
    req: &NetworkFromEdgesRequest,
) -> Result<NetworkGraph, String> {
    let from = extract_u32_vec(df, &req.from_col)?;
    let to = extract_u32_vec(df, &req.to_col)?;
    let cost_col = req.weight_col.as_deref().or(req.length_col.as_deref());
    let weights = match cost_col {
        Some(col_name) => extract_f64_vec(df, col_name)?.0,
        None => vec![1.0; from.len()],
    };
    let open = req
        .open_col
        .as_deref()
        .map(|c| extract_bool_vec(df, c))
        .transpose()?;

    NetworkGraph::from_edges(
        &from,
        &to,
        &weights,
        open.as_deref(),
        req.directed.unwrap_or(true),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkFromWkbRequest {
    pub geom_col: String,
    pub snap_tolerance_meters: f64,
    #[serde(default)]
    pub crs_mode: Option<String>,
    #[serde(default)]
    pub open_col: Option<String>,
    #[serde(default)]
    pub directed: Option<bool>,
}

pub fn network_from_wkb_df(
    df: &DataFrame,
    req: &NetworkFromWkbRequest,
) -> Result<NetworkGraph, String> {
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };
    let geom_series = df
        .column(&req.geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    let open = req
        .open_col
        .as_deref()
        .map(|c| extract_bool_vec(df, c))
        .transpose()?;

    NetworkGraph::from_wkb_snapped(
        &wkbs,
        req.snap_tolerance_meters,
        crs,
        open.as_deref(),
        req.directed.unwrap_or(false),
    )
}

pub fn network_components_df(net: &NetworkGraph) -> Result<DataFrame, String> {
    let comps = net.connected_components();
    let edge_idx: Vec<u32> = (0..comps.component_id.len() as u32).collect();
    let cols: Vec<Column> = vec![
        Series::new("edge_idx".into(), edge_idx).into(),
        Series::new("component_id".into(), comps.component_id).into(),
        Series::new("component_size".into(), comps.component_size).into(),
        Series::new("is_isolated".into(), comps.is_isolated).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkTraceRequest {
    pub seeds: Vec<u32>,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub max_distance_meters: Option<f64>,
    #[serde(default)]
    pub max_hops: Option<u32>,
}

pub fn network_trace_df(
    net: &NetworkGraph,
    req: &NetworkTraceRequest,
) -> Result<DataFrame, String> {
    let opts = TraceOpts {
        seeds: req.seeds.clone(),
        direction: match &req.direction {
            Some(d) => TraceDirection::parse(d)?,
            None => TraceDirection::Downstream,
        },
        max_distance_m: req.max_distance_meters,
        max_hops: req.max_hops,
    };
    let tr = net.trace(&opts);
    let edge_idx: Vec<u32> = (0..tr.is_reachable.len() as u32).collect();
    let cols: Vec<Column> = vec![
        Series::new("edge_idx".into(), edge_idx).into(),
        Series::new("is_reachable".into(), tr.is_reachable).into(),
        Series::new("hop_count".into(), tr.hop_count).into(),
        Series::new("network_distance_m".into(), tr.network_distance_m).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccumulateFlowRequest {
    pub demand_col: String,
    #[serde(default)]
    pub cycle_handling: Option<String>,
}

pub fn network_accumulate_flow_df(
    net: &NetworkGraph,
    df: &DataFrame,
    req: &AccumulateFlowRequest,
) -> Result<DataFrame, String> {
    let (demands, _) = extract_f64_vec(df, &req.demand_col)?;
    let cycle = match &req.cycle_handling {
        Some(c) => CycleHandling::parse(c)?,
        None => CycleHandling::Break,
    };
    let flow = net.accumulate_flow(&demands, cycle)?;
    let edge_idx: Vec<u32> = (0..flow.cumulative_demand.len() as u32).collect();
    let target_name = format!("cumulative_{}", req.demand_col);
    let cols: Vec<Column> = vec![
        Series::new("edge_idx".into(), edge_idx).into(),
        Series::new(target_name.into(), flow.cumulative_demand).into(),
        Series::new("upstream_edge_count".into(), flow.upstream_edge_count).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn network_shortest_path(
    net: &NetworkGraph,
    from_node: u32,
    to_node: u32,
    cost_source: Option<(&DataFrame, &str)>,
) -> Result<ShortestPathJson, String> {
    let custom_costs = cost_source
        .map(|(df, col)| extract_f64_vec(df, col).map(|(vals, _)| vals))
        .transpose()?;
    let res = net.shortest_path_with_costs(from_node, to_node, custom_costs.as_deref())?;
    Ok(ShortestPathJson::from(res))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortestPathJson {
    pub found: bool,
    pub node_ids: Vec<u32>,
    pub edge_indices: Vec<u32>,
    pub total_cost: f64,
}

impl From<Option<ShortestPathResult>> for ShortestPathJson {
    fn from(opt: Option<ShortestPathResult>) -> Self {
        match opt {
            Some(sp) => Self {
                found: true,
                node_ids: sp.node_ids,
                edge_indices: sp.edge_indices,
                total_cost: sp.total_cost,
            },
            None => Self {
                found: false,
                node_ids: Vec::new(),
                edge_indices: Vec::new(),
                total_cost: f64::NAN,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// PointIndex (Proximity: nearest & withinTolerance)
// ---------------------------------------------------------------------------

fn combine_validity(a: Option<Vec<u8>>, b: Option<Vec<u8>>) -> Option<Vec<u8>> {
    match (a, b) {
        (None, None) => None,
        (Some(m), None) | (None, Some(m)) => Some(m),
        (Some(va), Some(vb)) => Some(
            va.iter()
                .zip(vb.iter())
                .map(|(&x, &y)| u8::from(x != 0 && y != 0))
                .collect(),
        ),
    }
}

fn extract_id_strings(df: &DataFrame, id_col: &str) -> Result<Vec<String>, String> {
    let id_series = df
        .column(id_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .cast(&DataType::String)
        .map_err(|e| format!("failed to cast id column '{id_col}' to String: {e}"))?
        .rechunk();
    Ok(id_series
        .str()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|opt| opt.unwrap_or("").to_string())
        .collect())
}

pub fn point_index_from_coords_df(
    df: &DataFrame,
    id_col: &str,
    x_col: &str,
    y_col: &str,
) -> Result<PointIndex, String> {
    let ids = extract_id_strings(df, id_col)?;
    let (xs, x_val) = extract_f64_vec(df, x_col)?;
    let (ys, y_val) = extract_f64_vec(df, y_col)?;
    let validity = combine_validity(x_val, y_val);
    PointIndex::from_coords(ids, &xs, &ys, validity.as_deref())
}

pub fn point_index_from_wkb_df(
    df: &DataFrame,
    id_col: &str,
    geom_col: &str,
) -> Result<PointIndex, String> {
    let ids = extract_id_strings(df, id_col)?;
    let geom_series = df
        .column(geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    PointIndex::from_wkb(ids, &wkbs)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointNearestRequest {
    #[serde(default)]
    pub x_col: Option<String>,
    #[serde(default)]
    pub y_col: Option<String>,
    #[serde(default)]
    pub target_col: Option<String>,
    #[serde(default)]
    pub distance_col: Option<String>,
    #[serde(default)]
    pub max_distance_meters: Option<f64>,
    #[serde(default)]
    pub crs_mode: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointWithinToleranceRequest {
    #[serde(default)]
    pub x_col: Option<String>,
    #[serde(default)]
    pub y_col: Option<String>,
    pub radius_meters: f64,
    #[serde(default)]
    pub crs_mode: Option<String>,
}

pub fn point_index_nearest_coords_df(
    index: &PointIndex,
    xs: &[f64],
    ys: &[f64],
    req: &PointNearestRequest,
) -> Result<DataFrame, String> {
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };
    let res = index.nearest_batch(xs, ys, None, req.max_distance_meters, crs)?;
    let dist_vals: Vec<f64> = res
        .distances
        .into_iter()
        .map(|d| d.unwrap_or(f64::NAN))
        .collect();
    let cols: Vec<Column> = vec![
        Series::new("target_id".into(), res.ids).into(),
        Series::new("distance_m".into(), dist_vals).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn point_index_within_tolerance_coords_df(
    index: &PointIndex,
    xs: &[f64],
    ys: &[f64],
    req: &PointWithinToleranceRequest,
) -> Result<DataFrame, String> {
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };
    let res = index.within_tolerance(xs, ys, None, req.radius_meters, crs)?;
    let cols: Vec<Column> = vec![
        Series::new("query_idx".into(), res.query_indices).into(),
        Series::new("target_id".into(), res.target_ids).into(),
        Series::new("distance_m".into(), res.distances).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn point_index_match_nearest_df(
    index: &PointIndex,
    df: &DataFrame,
    req: &PointNearestRequest,
) -> Result<DataFrame, String> {
    let x_col = req
        .x_col
        .as_deref()
        .ok_or_else(|| "xCol is required for PointIndex.matchNearest".to_string())?;
    let y_col = req
        .y_col
        .as_deref()
        .ok_or_else(|| "yCol is required for PointIndex.matchNearest".to_string())?;
    let target_col = req.target_col.as_deref().unwrap_or("nearest_id");
    let distance_col = req.distance_col.as_deref().unwrap_or("distance_m");
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };

    let (xs, x_val) = extract_f64_vec(df, x_col)?;
    let (ys, y_val) = extract_f64_vec(df, y_col)?;
    let validity = combine_validity(x_val, y_val);

    let res = index.nearest_batch(&xs, &ys, validity.as_deref(), req.max_distance_meters, crs)?;
    let mut out = df.clone();
    out.with_column(Series::new(target_col.into(), res.ids).into())
        .map_err(|e| e.to_string())?;
    out.with_column(Series::new(distance_col.into(), res.distances).into())
        .map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn point_index_within_tolerance_df(
    index: &PointIndex,
    df: &DataFrame,
    req: &PointWithinToleranceRequest,
) -> Result<DataFrame, String> {
    let x_col = req
        .x_col
        .as_deref()
        .ok_or_else(|| "xCol is required for PointIndex.withinToleranceDf".to_string())?;
    let y_col = req
        .y_col
        .as_deref()
        .ok_or_else(|| "yCol is required for PointIndex.withinToleranceDf".to_string())?;
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };

    let (xs, x_val) = extract_f64_vec(df, x_col)?;
    let (ys, y_val) = extract_f64_vec(df, y_col)?;
    let validity = combine_validity(x_val, y_val);

    let res = index.within_tolerance(&xs, &ys, validity.as_deref(), req.radius_meters, crs)?;
    let cols: Vec<Column> = vec![
        Series::new("query_idx".into(), res.query_indices).into(),
        Series::new("target_id".into(), res.target_ids).into(),
        Series::new("distance_m".into(), res.distances).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// LineIndex (Linear proximity & snapping)
// ---------------------------------------------------------------------------

pub fn line_index_from_wkb_df(
    df: &DataFrame,
    id_col: &str,
    geom_col: &str,
) -> Result<LineIndex, String> {
    let ids = extract_id_strings(df, id_col)?;
    let geom_series = df
        .column(geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    LineIndex::from_wkb(ids, &wkbs)
}

pub fn line_index_nearest_coords_df(
    index: &LineIndex,
    xs: &[f64],
    ys: &[f64],
    req: &PointNearestRequest,
) -> Result<DataFrame, String> {
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };
    let res = index.nearest_batch(xs, ys, None, req.max_distance_meters, crs)?;
    let edge_vals: Vec<u32> = res
        .edge_indices
        .into_iter()
        .map(|e| e.unwrap_or(u32::MAX))
        .collect();
    let dist_vals: Vec<f64> = res
        .distances
        .into_iter()
        .map(|d| d.unwrap_or(f64::NAN))
        .collect();
    let sx_vals: Vec<f64> = res
        .snap_xs
        .into_iter()
        .map(|v| v.unwrap_or(f64::NAN))
        .collect();
    let sy_vals: Vec<f64> = res
        .snap_ys
        .into_iter()
        .map(|v| v.unwrap_or(f64::NAN))
        .collect();
    let frac_vals: Vec<f64> = res
        .fractions
        .into_iter()
        .map(|v| v.unwrap_or(f64::NAN))
        .collect();
    let cols: Vec<Column> = vec![
        Series::new("line_id".into(), res.ids).into(),
        Series::new("edge_idx".into(), edge_vals).into(),
        Series::new("distance_m".into(), dist_vals).into(),
        Series::new("snap_x".into(), sx_vals).into(),
        Series::new("snap_y".into(), sy_vals).into(),
        Series::new("fraction".into(), frac_vals).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn line_index_within_tolerance_coords_df(
    index: &LineIndex,
    xs: &[f64],
    ys: &[f64],
    req: &PointWithinToleranceRequest,
) -> Result<DataFrame, String> {
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };
    let res = index.within_tolerance(xs, ys, None, req.radius_meters, crs)?;
    let cols: Vec<Column> = vec![
        Series::new("query_idx".into(), res.query_indices).into(),
        Series::new("line_id".into(), res.line_ids).into(),
        Series::new("edge_idx".into(), res.edge_indices).into(),
        Series::new("distance_m".into(), res.distances).into(),
        Series::new("snap_x".into(), res.snap_xs).into(),
        Series::new("snap_y".into(), res.snap_ys).into(),
        Series::new("fraction".into(), res.fractions).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn line_index_match_nearest_df(
    index: &LineIndex,
    df: &DataFrame,
    req: &PointNearestRequest,
) -> Result<DataFrame, String> {
    let x_col = req
        .x_col
        .as_deref()
        .ok_or_else(|| "xCol is required for LineIndex.matchNearest".to_string())?;
    let y_col = req
        .y_col
        .as_deref()
        .ok_or_else(|| "yCol is required for LineIndex.matchNearest".to_string())?;
    let target_col = req.target_col.as_deref().unwrap_or("line_id");
    let distance_col = req.distance_col.as_deref().unwrap_or("distance_m");
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };

    let (xs, x_val) = extract_f64_vec(df, x_col)?;
    let (ys, y_val) = extract_f64_vec(df, y_col)?;
    let validity = combine_validity(x_val, y_val);

    let res = index.nearest_batch(&xs, &ys, validity.as_deref(), req.max_distance_meters, crs)?;
    let mut out = df.clone();
    out.with_column(Series::new(target_col.into(), res.ids).into())
        .map_err(|e| e.to_string())?;
    out.with_column(Series::new("edge_idx".into(), res.edge_indices).into())
        .map_err(|e| e.to_string())?;
    out.with_column(Series::new(distance_col.into(), res.distances).into())
        .map_err(|e| e.to_string())?;
    out.with_column(Series::new("snap_x".into(), res.snap_xs).into())
        .map_err(|e| e.to_string())?;
    out.with_column(Series::new("snap_y".into(), res.snap_ys).into())
        .map_err(|e| e.to_string())?;
    out.with_column(Series::new("fraction".into(), res.fractions).into())
        .map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn line_index_within_tolerance_df(
    index: &LineIndex,
    df: &DataFrame,
    req: &PointWithinToleranceRequest,
) -> Result<DataFrame, String> {
    let x_col = req
        .x_col
        .as_deref()
        .ok_or_else(|| "xCol is required for LineIndex.withinToleranceDf".to_string())?;
    let y_col = req
        .y_col
        .as_deref()
        .ok_or_else(|| "yCol is required for LineIndex.withinToleranceDf".to_string())?;
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };

    let (xs, x_val) = extract_f64_vec(df, x_col)?;
    let (ys, y_val) = extract_f64_vec(df, y_col)?;
    let validity = combine_validity(x_val, y_val);

    let res = index.within_tolerance(&xs, &ys, validity.as_deref(), req.radius_meters, crs)?;
    let cols: Vec<Column> = vec![
        Series::new("query_idx".into(), res.query_indices).into(),
        Series::new("line_id".into(), res.line_ids).into(),
        Series::new("edge_idx".into(), res.edge_indices).into(),
        Series::new("distance_m".into(), res.distances).into(),
        Series::new("snap_x".into(), res.snap_xs).into(),
        Series::new("snap_y".into(), res.snap_ys).into(),
        Series::new("fraction".into(), res.fractions).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Regular-Grid Raster Primitives (Marching Squares & Interpolation)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GridSpecRequest {
    pub width: usize,
    pub height: usize,
    pub lon_min: f64,
    pub lat_min: f64,
    pub dx: f64,
    pub dy: f64,
}

impl From<&GridSpecRequest> for GridSpec {
    fn from(r: &GridSpecRequest) -> Self {
        Self {
            width: r.width,
            height: r.height,
            lon_min: r.lon_min,
            lat_min: r.lat_min,
            dx: r.dx,
            dy: r.dy,
        }
    }
}

pub fn grid_sample_bilinear_df(
    grid: &[f32],
    spec: &GridSpec,
    xs: &[f64],
    ys: &[f64],
) -> Result<DataFrame, String> {
    let vals = sample_grid_bilinear_batch(grid, spec, xs, ys)?;
    let cols: Vec<Column> = vec![Series::new("value".into(), vals).into()];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn grid_lerp_frames_df(frame_a: &[f32], frame_b: &[f32], t: f32) -> Result<DataFrame, String> {
    let vals = lerp_grid_frames(frame_a, frame_b, t)?;
    let cols: Vec<Column> = vec![Series::new("value".into(), vals).into()];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn grid_isolines_df(
    grid: &[f32],
    spec: &GridSpec,
    levels: &[f32],
) -> Result<DataFrame, String> {
    let res = isolines_from_grid(grid, spec, levels)?;
    let wkbs = isolines_to_wkb(&res);
    let wkb_slices: Vec<&[u8]> = wkbs.iter().map(Vec::as_slice).collect();
    let cols: Vec<Column> = vec![
        Series::new("level".into(), res.level_values).into(),
        Series::new("geom_wkb".into(), wkb_slices).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

pub fn grid_contours_df(
    grid: &[f32],
    spec: &GridSpec,
    thresholds: &[f32],
) -> Result<DataFrame, String> {
    let res = contour_polygons_from_grid(grid, spec, thresholds)?;
    let wkbs = contour_polygons_to_wkb(&res);
    let band_idx: Vec<u32> = (0..res.band_min.len() as u32).collect();
    let wkb_opts: Vec<Option<&[u8]>> = wkbs.iter().map(|opt| opt.as_deref()).collect();
    let cols: Vec<Column> = vec![
        Series::new("band_idx".into(), band_idx).into(),
        Series::new("min_value".into(), res.band_min).into(),
        Series::new("max_value".into(), res.band_max).into(),
        Series::new("geom_wkb".into(), wkb_opts).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GridPolygonWeightsRequest {
    pub spec: GridSpecRequest,
    pub geom_col: String,
    pub crs_mode: Option<String>,
}

pub fn grid_polygon_weights_df(
    df: &DataFrame,
    req: &GridPolygonWeightsRequest,
) -> Result<DataFrame, String> {
    let crs = match &req.crs_mode {
        Some(c) => CrsMode::parse(c)?,
        None => CrsMode::Geographic,
    };
    let geom_series = df
        .column(&req.geom_col)
        .map_err(|e| e.to_string())?
        .as_materialized_series()
        .rechunk();
    let wkbs = extract_wkb_slices(&geom_series)?;
    let spec = GridSpec::from(&req.spec);
    let res = grid_polygon_weights(&spec, &wkbs, crs)?;
    let cols: Vec<Column> = vec![
        Series::new("polygon_idx".into(), res.polygon_indices).into(),
        Series::new("cell_idx".into(), res.cell_indices).into(),
        Series::new("area_weight".into(), res.area_weights).into(),
    ];
    DataFrame::new_infer_height(cols).map_err(|e| e.to_string())
}
