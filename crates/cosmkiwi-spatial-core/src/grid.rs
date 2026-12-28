//! Pure-Rust regular-grid raster primitives:
//! - Bilinear point sampling with `NaN` masking and antimeridian longitude wrapping (`sample_grid_bilinear`)
//! - Linear frame interpolation (`lerp_grid_frames`)
//! - Marching-squares isoline extraction with topological edge-keyed polyline stitching (`isolines_from_grid`)
//! - Watertight filled contour-band polygonization via 4-triangle cell splitting and half-edge cancellation (`contour_polygons_from_grid`)
//!
//! Zero external crate dependencies beyond `geo` (already in `cosmkiwi-spatial-core`);
//! compiles cleanly to both multi-threaded native targets and single-threaded `wasm32`.

use std::collections::HashMap;

use geo::{
    Area, BooleanOps, BoundingRect, Centroid, Contains, Coord, Geometry, InteriorPoint, LineString,
    MultiPolygon, Polygon,
};

use crate::length::CrsMode;
use crate::par;
use crate::wkb_io::{encode_wkb, parse_wkb};

/// Regular 2D grid specification (`grid[row * width + col]` corresponds to
/// `(lon_min + col * dx, lat_min + row * dy)`). Supports both positive and negative `dy`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSpec {
    pub width: usize,
    pub height: usize,
    pub lon_min: f64,
    pub lat_min: f64,
    pub dx: f64,
    pub dy: f64,
}

impl GridSpec {
    pub fn validate_spec(&self) -> Result<usize, String> {
        if self.width < 2 || self.height < 2 {
            return Err(format!(
                "GridSpec requires width >= 2 and height >= 2 (got {}x{})",
                self.width, self.height
            ));
        }
        let expected = self
            .width
            .checked_mul(self.height)
            .ok_or_else(|| "GridSpec width * height overflow".to_string())?;
        if u32::try_from(expected).is_err() {
            return Err(format!("GridSpec cell count ({expected}) exceeds u32::MAX"));
        }
        if !self.lon_min.is_finite()
            || !self.lat_min.is_finite()
            || !self.dx.is_finite()
            || !self.dy.is_finite()
            || self.dx == 0.0
            || self.dy == 0.0
        {
            return Err("GridSpec origin and step sizes must be finite and non-zero".to_string());
        }
        Ok(expected)
    }

    pub fn validate(&self, grid_len: usize) -> Result<(), String> {
        let expected = self.validate_spec()?;
        if grid_len != expected {
            return Err(format!(
                "grid length ({grid_len}) != width * height ({expected})"
            ));
        }
        Ok(())
    }

    #[inline]
    fn grid_x(&self, gx: f64) -> f64 {
        self.lon_min + gx * self.dx
    }

    #[inline]
    fn grid_y(&self, gy: f64) -> f64 {
        self.lat_min + gy * self.dy
    }
}

/// Flat render-ready isolines output (stitched continuous polylines).
#[derive(Debug, Clone, PartialEq)]
pub struct IsolinesResult {
    /// Flat interleaved `[x0, y0, x1, y1, ...]` coordinates.
    pub vertices: Vec<f64>,
    /// Vertex-pair offset per polyline (`line_offsets.len() == level_values.len() + 1`).
    pub line_offsets: Vec<u32>,
    /// Threshold value for each stitched polyline.
    pub level_values: Vec<f32>,
}

/// Flat render-ready filled contour-band rings output.
#[derive(Debug, Clone, PartialEq)]
pub struct ContourPolygonsResult {
    /// Flat interleaved `[x0, y0, x1, y1, ...]` ring coordinates (each ring closed: first == last).
    pub vertices: Vec<f64>,
    /// Vertex-pair offset per closed ring (`ring_offsets.len() == band_indices.len() + 1`).
    pub ring_offsets: Vec<u32>,
    /// 0-based band index for each ring.
    pub band_indices: Vec<u32>,
    /// Lower threshold per band (`band_min.len() == num_bands`).
    pub band_min: Vec<f32>,
    /// Upper threshold per band (`band_max.len() == num_bands`).
    pub band_max: Vec<f32>,
}

/// GPU-ready `earcut` triangulated contour-band mesh (single `ARRAY_BUFFER` + `ELEMENT_ARRAY_BUFFER`).
#[derive(Debug, Clone, PartialEq)]
pub struct ContourTriangulationResult {
    /// Interleaved 2D vertices `[x0, y0, x1, y1, ...]` as `f32` for direct WebGL2/WebGPU upload.
    pub vertices_f32: Vec<f32>,
    /// Globally vertex-offset triangle indices (3 per triangle) into `vertices_f32`.
    pub triangle_indices: Vec<u32>,
    /// Per-band index slice offsets (`band_index_offsets.len() == band_min.len() + 1`).
    /// Band `b` draws `triangle_indices[band_index_offsets[b]..band_index_offsets[b + 1]]`.
    pub band_index_offsets: Vec<u32>,
    /// Lower threshold per band (`band_min.len() == num_bands`).
    pub band_min: Vec<f32>,
    /// Upper threshold per band (`band_max.len() == num_bands`).
    pub band_max: Vec<f32>,
}

// ---------------------------------------------------------------------------
// 1. Bilinear Point Sampling & Frame Interpolation
// ---------------------------------------------------------------------------

/// Bilinearly samples a single `(x, y)` coordinate from `grid`.
///
/// - Normalizes longitudes across ±360° when the grid spans `[lon_min, lon_max]` (e.g. `150°..190°`).
/// - Returns `f32::NAN` for out-of-bounds coordinates, non-finite inputs, or cells with any `NaN` corner.
#[inline]
pub fn sample_grid_bilinear(grid: &[f32], spec: &GridSpec, mut x: f64, y: f64) -> f32 {
    if !x.is_finite() || !y.is_finite() || spec.width < 2 || spec.height < 2 {
        return f32::NAN;
    }
    let max_c = (spec.width - 1) as f64;
    let max_r = (spec.height - 1) as f64;

    // Antimeridian wrap normalization (e.g., query -176.5° on a 150°..190° grid -> 183.5°)
    let lon_end = spec.lon_min + max_c * spec.dx;
    let (lo_x, hi_x) = if spec.lon_min <= lon_end {
        (spec.lon_min, lon_end)
    } else {
        (lon_end, spec.lon_min)
    };
    if x < lo_x && x + 360.0 >= lo_x && x + 360.0 <= hi_x {
        x += 360.0;
    } else if x > hi_x && x - 360.0 >= lo_x && x - 360.0 <= hi_x {
        x -= 360.0;
    }

    let fx = (x - spec.lon_min) / spec.dx;
    let fy = (y - spec.lat_min) / spec.dy;

    if fx < 0.0 || fx > max_c || fy < 0.0 || fy > max_r {
        return f32::NAN;
    }

    let c0 = (fx.floor() as usize).min(spec.width - 2);
    let r0 = (fy.floor() as usize).min(spec.height - 2);
    let tx = (fx - c0 as f64) as f32;
    let ty = (fy - r0 as f64) as f32;

    let row0 = r0 * spec.width;
    let row1 = (r0 + 1) * spec.width;
    let v00 = grid[row0 + c0];
    let v10 = grid[row0 + c0 + 1];
    let v01 = grid[row1 + c0];
    let v11 = grid[row1 + c0 + 1];

    if v00.is_nan() || v10.is_nan() || v01.is_nan() || v11.is_nan() {
        return f32::NAN;
    }

    let top = v00 + (v10 - v00) * tx;
    let bot = v01 + (v11 - v01) * tx;
    top + (bot - top) * ty
}

/// Parallel batch bilinear sampling over `(xs, ys)`.
pub fn sample_grid_bilinear_batch(
    grid: &[f32],
    spec: &GridSpec,
    xs: &[f64],
    ys: &[f64],
) -> Result<Vec<f32>, String> {
    spec.validate(grid.len())?;
    if xs.len() != ys.len() {
        return Err(format!(
            "x length ({}) != y length ({})",
            xs.len(),
            ys.len()
        ));
    }
    Ok(par::map_indices(xs.len(), |i| {
        sample_grid_bilinear(grid, spec, xs[i], ys[i])
    }))
}

/// Linearly interpolates between two equal-length flat grids (`frame_a + (frame_b - frame_a) * t`).
pub fn lerp_grid_frames(frame_a: &[f32], frame_b: &[f32], t: f32) -> Result<Vec<f32>, String> {
    if frame_a.len() != frame_b.len() {
        return Err(format!(
            "frame_a length ({}) != frame_b length ({})",
            frame_a.len(),
            frame_b.len()
        ));
    }
    if !t.is_finite() {
        return Err(format!("interpolation factor t must be finite (got {t})"));
    }
    if t == 0.0 {
        return Ok(frame_a.to_vec());
    }
    if t == 1.0 {
        return Ok(frame_b.to_vec());
    }
    Ok(frame_a
        .iter()
        .zip(frame_b.iter())
        .map(|(&a, &b)| a + (b - a) * t)
        .collect())
}

// ---------------------------------------------------------------------------
// 2. Marching Squares Isolines (with Exact Edge-Keyed Polyline Stitching)
// ---------------------------------------------------------------------------

/// Canonical grid-edge key for topological segment stitching.
/// - `dir == 0`: horizontal edge between `(row, col)` and `(row, col + 1)`
/// - `dir == 1`: vertical edge between `(row, col)` and `(row + 1, col)`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct EdgeKey {
    dir: u8,
    row: u32,
    col: u32,
}

#[inline]
fn interp_t(v0: f32, v1: f32, level: f32) -> f64 {
    let denom = (v1 - v0) as f64;
    if denom.abs() < 1e-12 {
        0.5
    } else {
        (((level - v0) as f64) / denom).clamp(0.0, 1.0)
    }
}

/// Extracts stitched isoline polylines for each threshold in `levels` using marching squares
/// with asymptotic-decider saddle disambiguation and `NaN` cell masking.
pub fn isolines_from_grid(
    grid: &[f32],
    spec: &GridSpec,
    levels: &[f32],
) -> Result<IsolinesResult, String> {
    spec.validate(grid.len())?;

    let mut vertices: Vec<f64> = Vec::new();
    let mut line_offsets: Vec<u32> = vec![0];
    let mut level_values: Vec<f32> = Vec::new();

    let w = spec.width;
    let h = spec.height;

    for &level in levels {
        if !level.is_finite() {
            continue;
        }

        // Collect (edge_a, pt_a, edge_b, pt_b) segments for this level.
        let mut segs: Vec<(EdgeKey, [f64; 2], EdgeKey, [f64; 2])> = Vec::new();

        for r in 0..(h - 1) {
            let row0 = r * w;
            let row1 = (r + 1) * w;
            for c in 0..(w - 1) {
                // Corners:
                //   v3 (r+1, c) --- e2 --- v2 (r+1, c+1)
                //      |                      |
                //     e3                     e1
                //      |                      |
                //   v0 (r, c)   --- e0 --- v1 (r, c+1)
                let v0 = grid[row0 + c];
                let v1 = grid[row0 + c + 1];
                let v2 = grid[row1 + c + 1];
                let v3 = grid[row1 + c];

                if v0.is_nan() || v1.is_nan() || v2.is_nan() || v3.is_nan() {
                    continue;
                }

                let mask = (u8::from(v0 >= level))
                    | (u8::from(v1 >= level) << 1)
                    | (u8::from(v2 >= level) << 2)
                    | (u8::from(v3 >= level) << 3);

                if mask == 0 || mask == 15 {
                    continue;
                }

                let r32 = r as u32;
                let c32 = c as u32;
                let rf = r as f64;
                let cf = c as f64;

                let e0_key = EdgeKey {
                    dir: 0,
                    row: r32,
                    col: c32,
                };
                let e1_key = EdgeKey {
                    dir: 1,
                    row: r32,
                    col: c32 + 1,
                };
                let e2_key = EdgeKey {
                    dir: 0,
                    row: r32 + 1,
                    col: c32,
                };
                let e3_key = EdgeKey {
                    dir: 1,
                    row: r32,
                    col: c32,
                };

                let pt_on = |edge_id: u8| -> (EdgeKey, [f64; 2]) {
                    match edge_id {
                        0 => {
                            let t = interp_t(v0, v1, level);
                            (e0_key, [spec.grid_x(cf + t), spec.grid_y(rf)])
                        }
                        1 => {
                            let t = interp_t(v1, v2, level);
                            (e1_key, [spec.grid_x(cf + 1.0), spec.grid_y(rf + t)])
                        }
                        2 => {
                            let t = interp_t(v3, v2, level);
                            (e2_key, [spec.grid_x(cf + t), spec.grid_y(rf + 1.0)])
                        }
                        _ => {
                            let t = interp_t(v0, v3, level);
                            (e3_key, [spec.grid_x(cf), spec.grid_y(rf + t)])
                        }
                    }
                };

                let mut push_pair = |a: u8, b: u8| {
                    let (ka, pa) = pt_on(a);
                    let (kb, pb) = pt_on(b);
                    segs.push((ka, pa, kb, pb));
                };

                match mask {
                    1 | 14 => push_pair(3, 0),
                    2 | 13 => push_pair(0, 1),
                    3 | 12 => push_pair(3, 1),
                    4 | 11 => push_pair(1, 2),
                    6 | 9 => push_pair(0, 2),
                    7 | 8 => push_pair(3, 2),
                    5 => {
                        // Saddle: v0, v2 >= level; use asymptotic decider (average)
                        let center = 0.25 * (v0 + v1 + v2 + v3);
                        if center >= level {
                            push_pair(3, 2);
                            push_pair(0, 1);
                        } else {
                            push_pair(3, 0);
                            push_pair(1, 2);
                        }
                    }
                    10 => {
                        // Saddle: v1, v3 >= level
                        let center = 0.25 * (v0 + v1 + v2 + v3);
                        if center >= level {
                            push_pair(3, 0);
                            push_pair(1, 2);
                        } else {
                            push_pair(3, 2);
                            push_pair(0, 1);
                        }
                    }
                    _ => {}
                }
            }
        }

        if segs.is_empty() {
            continue;
        }

        // Build adjacency map from EdgeKey -> incident segment indices (at most 2 per edge).
        let mut adj: HashMap<EdgeKey, [usize; 2]> = HashMap::with_capacity(segs.len() * 2);
        let mut adj_len: HashMap<EdgeKey, u8> = HashMap::with_capacity(segs.len() * 2);

        for (idx, &(ka, _, kb, _)) in segs.iter().enumerate() {
            for k in [ka, kb] {
                let count = adj_len.entry(k).or_insert(0);
                let slots = adj.entry(k).or_insert([usize::MAX; 2]);
                if (*count as usize) < 2 {
                    slots[*count as usize] = idx;
                    *count += 1;
                }
            }
        }

        let mut used = vec![false; segs.len()];

        // Helper to trace a polyline starting from `start_seg` in direction `start_key -> next_key`.
        let trace_chain =
            |start_seg: usize, start_from_b: bool, used: &mut [bool], pts: &mut Vec<[f64; 2]>| {
                used[start_seg] = true;
                let (ka, pa, kb, pb) = segs[start_seg];
                let (mut cur_key, first_pt, second_pt) = if start_from_b {
                    (ka, pb, pa)
                } else {
                    (kb, pa, pb)
                };
                pts.push(first_pt);
                pts.push(second_pt);

                while let Some(&slots) = adj.get(&cur_key) {
                    let count = adj_len.get(&cur_key).copied().unwrap_or(0) as usize;
                    let next_seg = (0..count).map(|s| slots[s]).find(|&si| !used[si]);
                    let Some(ns) = next_seg else {
                        break;
                    };
                    used[ns] = true;
                    let (nka, npa, nkb, npb) = segs[ns];
                    if nka == cur_key {
                        pts.push(npb);
                        cur_key = nkb;
                    } else {
                        pts.push(npa);
                        cur_key = nka;
                    }
                }
            };

        let mut chain: Vec<[f64; 2]> = Vec::new();

        // Pass 1: open chains starting at degree-1 boundary endpoints (deterministic scan order).
        for si in 0..segs.len() {
            if used[si] {
                continue;
            }
            let (ka, _, kb, _) = segs[si];
            let deg_a = adj_len.get(&ka).copied().unwrap_or(0);
            let deg_b = adj_len.get(&kb).copied().unwrap_or(0);
            if deg_a == 1 || deg_b == 1 {
                chain.clear();
                trace_chain(si, deg_b == 1 && deg_a != 1, &mut used, &mut chain);
                for p in &chain {
                    vertices.push(p[0]);
                    vertices.push(p[1]);
                }
                line_offsets.push((vertices.len() / 2) as u32);
                level_values.push(level);
            }
        }

        // Pass 2: closed loops (every remaining unused segment has degree 2 at both ends).
        for si in 0..segs.len() {
            if used[si] {
                continue;
            }
            chain.clear();
            trace_chain(si, false, &mut used, &mut chain);
            for p in &chain {
                vertices.push(p[0]);
                vertices.push(p[1]);
            }
            line_offsets.push((vertices.len() / 2) as u32);
            level_values.push(level);
        }
    }

    Ok(IsolinesResult {
        vertices,
        line_offsets,
        level_values,
    })
}

/// Encodes each stitched isoline in `IsolinesResult` as an ISO WKB `LineString`.
pub fn isolines_to_wkb(res: &IsolinesResult) -> Vec<Vec<u8>> {
    let n = res.level_values.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let start = res.line_offsets[i] as usize;
        let end = res.line_offsets[i + 1] as usize;
        let coords: Vec<Coord<f64>> = (start..end)
            .map(|k| Coord {
                x: res.vertices[2 * k],
                y: res.vertices[2 * k + 1],
            })
            .collect();
        out.push(encode_wkb(&Geometry::LineString(LineString::new(coords))));
    }
    out
}

// ---------------------------------------------------------------------------
// 3. Filled Contour Band Polygons (4-Triangle Cell Split + Half-Edge Cancellation)
// ---------------------------------------------------------------------------

/// Quantized vertex key in grid-index space (`1e-6` cell-unit resolution) for exact
/// shared-edge cancellation between adjacent triangles and cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct QPt {
    y: i64,
    x: i64,
}

const Q_SCALE: f64 = 1_000_000.0;
const INV_Q_SCALE: f64 = 1.0 / Q_SCALE;

#[inline]
fn quantize(gx: f64, gy: f64) -> QPt {
    QPt {
        y: (gy * Q_SCALE).round() as i64,
        x: (gx * Q_SCALE).round() as i64,
    }
}

/// Clips a convex polygon of `(gx, gy, val)` vertices against the half-space `val >= threshold`
/// (when `keep_above` is `true`) or `val <= threshold` (when `keep_above` is `false`).
fn clip_poly_halfspace(
    poly: &[(f64, f64, f32)],
    threshold: f32,
    keep_above: bool,
    out: &mut Vec<(f64, f64, f32)>,
) {
    out.clear();
    let n = poly.len();
    if n < 3 {
        return;
    }
    let inside = |v: f32| -> bool {
        if keep_above {
            v >= threshold
        } else {
            v <= threshold
        }
    };

    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let a_in = inside(a.2);
        let b_in = inside(b.2);

        if a_in {
            out.push(a);
        }
        if a_in != b_in {
            let t = interp_t(a.2, b.2, threshold);
            let ix = a.0 + (b.0 - a.0) * t;
            let iy = a.1 + (b.1 - a.1) * t;
            out.push((ix, iy, threshold));
        }
    }
}

/// Extracts watertight filled contour-band rings between consecutive thresholds
/// `[thresholds[0], thresholds[1])`, `[thresholds[1], thresholds[2])`, ...
///
/// Supports `f32::INFINITY` / `f32::NEG_INFINITY` as open-ended outer bounds
/// (e.g., `[0.5, 2.0, 5.0, 10.0, 20.0, 50.0, f32::INFINITY]`).
pub fn contour_polygons_from_grid(
    grid: &[f32],
    spec: &GridSpec,
    thresholds: &[f32],
) -> Result<ContourPolygonsResult, String> {
    spec.validate(grid.len())?;
    if thresholds.len() < 2 {
        return Err("contour_polygons_from_grid requires at least 2 thresholds".to_string());
    }
    for pair in thresholds.windows(2) {
        if pair[0].is_nan() || pair[1].is_nan() || pair[0] >= pair[1] {
            return Err("thresholds must be strictly increasing non-NaN values".to_string());
        }
    }

    let w = spec.width;
    let h = spec.height;
    let num_bands = thresholds.len() - 1;

    let mut vertices: Vec<f64> = Vec::new();
    let mut ring_offsets: Vec<u32> = vec![0];
    let mut band_indices: Vec<u32> = Vec::new();
    let mut band_min: Vec<f32> = Vec::with_capacity(num_bands);
    let mut band_max: Vec<f32> = Vec::with_capacity(num_bands);

    let mut buf1: Vec<(f64, f64, f32)> = Vec::with_capacity(8);
    let mut buf2: Vec<(f64, f64, f32)> = Vec::with_capacity(8);
    // Reusable zero-HashMap scratch buffers across bands:
    // `(min_pt, max_pt, is_forward)` for O(E log E) sort-based opposite-edge cancellation.
    let mut raw_edges: Vec<(QPt, QPt, bool)> = Vec::new();
    let mut boundary_edges: Vec<(QPt, QPt)> = Vec::new();
    let mut used: Vec<bool> = Vec::new();
    let mut ring: Vec<QPt> = Vec::new();

    for b in 0..num_bands {
        let lo = thresholds[b];
        let hi = thresholds[b + 1];
        band_min.push(lo);
        band_max.push(hi);

        raw_edges.clear();

        for r in 0..(h - 1) {
            let row0 = r * w;
            let row1 = (r + 1) * w;
            let rf = r as f64;
            for c in 0..(w - 1) {
                let v0 = grid[row0 + c];
                let v1 = grid[row0 + c + 1];
                let v2 = grid[row1 + c + 1];
                let v3 = grid[row1 + c];
                if v0.is_nan() || v1.is_nan() || v2.is_nan() || v3.is_nan() {
                    continue;
                }

                // Quick reject cell if entirely outside [lo, hi]
                let cell_min = v0.min(v1).min(v2).min(v3);
                let cell_max = v0.max(v1).max(v2).max(v3);
                if cell_max < lo || cell_min > hi {
                    continue;
                }

                let cf = c as f64;
                let vc = 0.25 * (v0 + v1 + v2 + v3);
                let p0 = (cf, rf, v0);
                let p1 = (cf + 1.0, rf, v1);
                let p2 = (cf + 1.0, rf + 1.0, v2);
                let p3 = (cf, rf + 1.0, v3);
                let pc = (cf + 0.5, rf + 0.5, vc);

                // 4 CCW triangles meeting at cell center -> guaranteed watertight across all neighbors
                let tris = [[p0, p1, pc], [p1, p2, pc], [p2, p3, pc], [p3, p0, pc]];

                for tri in &tris {
                    if lo.is_finite() {
                        clip_poly_halfspace(tri, lo, true, &mut buf1);
                    } else {
                        buf1.clear();
                        buf1.extend_from_slice(tri);
                    }
                    if buf1.len() < 3 {
                        continue;
                    }
                    let clipped: &[(f64, f64, f32)] = if hi.is_finite() {
                        clip_poly_halfspace(&buf1, hi, false, &mut buf2);
                        &buf2
                    } else {
                        &buf1
                    };
                    if clipped.len() < 3 {
                        continue;
                    }

                    // Skip zero-area degenerate slivers
                    let mut area2 = 0.0;
                    for i in 0..clipped.len() {
                        let a = clipped[i];
                        let next = clipped[(i + 1) % clipped.len()];
                        area2 += a.0 * next.1 - next.0 * a.1;
                    }
                    if area2.abs() < 1e-12 {
                        continue;
                    }

                    for i in 0..clipped.len() {
                        let a = clipped[i];
                        let next = clipped[(i + 1) % clipped.len()];
                        let qa = quantize(a.0, a.1);
                        let qb = quantize(next.0, next.1);
                        if qa == qb {
                            continue;
                        }
                        if qa < qb {
                            raw_edges.push((qa, qb, true));
                        } else {
                            raw_edges.push((qb, qa, false));
                        }
                    }
                }
            }
        }

        if raw_edges.is_empty() {
            continue;
        }

        // Cancel opposite interior half-edges in one contiguous sort + linear scan (zero HashMap).
        raw_edges.sort_unstable_by_key(|&(u, v, _)| (u, v));
        boundary_edges.clear();
        let mut i = 0;
        while i < raw_edges.len() {
            let (u, v, _) = raw_edges[i];
            let mut net: i32 = 0;
            while i < raw_edges.len() && raw_edges[i].0 == u && raw_edges[i].1 == v {
                if raw_edges[i].2 {
                    net += 1;
                } else {
                    net -= 1;
                }
                i += 1;
            }
            if net > 0 {
                for _ in 0..net {
                    boundary_edges.push((u, v));
                }
            } else if net < 0 {
                for _ in 0..(-net) {
                    boundary_edges.push((v, u));
                }
            }
        }

        if boundary_edges.is_empty() {
            continue;
        }

        // Sort directed boundary edges by (start, end) and stitch closed rings via binary search.
        boundary_edges.sort_unstable();
        used.clear();
        used.resize(boundary_edges.len(), false);

        for start_idx in 0..boundary_edges.len() {
            if used[start_idx] {
                continue;
            }
            used[start_idx] = true;
            let (start, mut cur) = boundary_edges[start_idx];
            ring.clear();
            ring.push(start);
            ring.push(cur);

            while cur != start {
                let mut pos = boundary_edges.partition_point(|&(u, _)| u < cur);
                let mut found = None;
                while pos < boundary_edges.len() && boundary_edges[pos].0 == cur {
                    if !used[pos] {
                        used[pos] = true;
                        found = Some(boundary_edges[pos].1);
                        break;
                    }
                    pos += 1;
                }
                match found {
                    Some(nxt) => {
                        ring.push(nxt);
                        cur = nxt;
                    }
                    None => break,
                }
            }

            if ring.len() >= 4 && *ring.last().unwrap() == start {
                for qp in &ring {
                    vertices.push(spec.grid_x(qp.x as f64 * INV_Q_SCALE));
                    vertices.push(spec.grid_y(qp.y as f64 * INV_Q_SCALE));
                }
                ring_offsets.push((vertices.len() / 2) as u32);
                band_indices.push(b as u32);
            }
        }
    }

    Ok(ContourPolygonsResult {
        vertices,
        ring_offsets,
        band_indices,
        band_min,
        band_max,
    })
}

/// Computes signed shoelace area of a ring (positive = CCW in `(x, y)` space, negative = CW).
fn ring_signed_area(coords: &[Coord<f64>]) -> f64 {
    let mut sum = 0.0;
    for pair in coords.windows(2) {
        sum += pair[0].x * pair[1].y - pair[1].x * pair[0].y;
    }
    0.5 * sum
}

/// Groups a `ContourPolygonsResult`'s flat rings into hole-preserving `Polygon`s per band
/// (pairing each CW hole ring with its smallest-area containing CCW exterior ring).
fn group_contour_rings_by_band(res: &ContourPolygonsResult) -> Vec<Vec<Polygon<f64>>> {
    use geo::{Area, Contains};

    let num_bands = res.band_min.len();
    let mut band_exteriors: Vec<Vec<LineString<f64>>> = vec![Vec::new(); num_bands];
    let mut band_holes: Vec<Vec<LineString<f64>>> = vec![Vec::new(); num_bands];

    for r_idx in 0..res.band_indices.len() {
        let b = res.band_indices[r_idx] as usize;
        if b >= num_bands {
            continue;
        }
        let start = res.ring_offsets[r_idx] as usize;
        let end = res.ring_offsets[r_idx + 1] as usize;
        if end - start < 4 {
            continue;
        }
        let coords: Vec<Coord<f64>> = (start..end)
            .map(|k| Coord {
                x: res.vertices[2 * k],
                y: res.vertices[2 * k + 1],
            })
            .collect();
        let area = ring_signed_area(&coords);
        if area > 0.0 {
            band_exteriors[b].push(LineString::new(coords));
        } else if area < 0.0 {
            band_holes[b].push(LineString::new(coords));
        }
    }

    let mut per_band = Vec::with_capacity(num_bands);
    for b in 0..num_bands {
        if band_exteriors[b].is_empty() {
            per_band.push(Vec::new());
            continue;
        }
        let mut polys: Vec<(f64, Polygon<f64>)> = band_exteriors[b]
            .drain(..)
            .map(|ext| {
                let poly = Polygon::new(ext, Vec::new());
                let area = poly.unsigned_area();
                (area, poly)
            })
            .collect();

        // Assign each CW hole ring to the smallest-area exterior polygon containing its first vertex.
        for hole in band_holes[b].drain(..) {
            if let Some(first_pt) = hole.0.first().copied() {
                let pt = geo::Point::from(first_pt);
                if let Some((_, parent)) = polys
                    .iter_mut()
                    .filter(|(_, p)| p.contains(&pt))
                    .min_by(|(a, _), (b, _)| a.total_cmp(b))
                {
                    let mut interiors = parent.interiors().to_vec();
                    interiors.push(hole);
                    *parent = Polygon::new(parent.exterior().clone(), interiors);
                }
            }
        }

        per_band.push(polys.into_iter().map(|(_, p)| p).collect());
    }
    per_band
}

impl ContourPolygonsResult {
    /// Triangulates all contour bands via `geo::TriangulateEarcut` while preserving interior holes,
    /// returning globally vertex-offset `triangle_indices` and `band_index_offsets` directly
    /// against `vertices_f32` for zero-repack WebGL2 / WebGPU `drawElements` rendering.
    pub fn triangulate(&self) -> ContourTriangulationResult {
        let per_band = group_contour_rings_by_band(self);
        let mut vertices_f32 = Vec::new();
        let mut triangle_indices = Vec::new();
        let mut band_index_offsets = Vec::with_capacity(per_band.len() + 1);
        band_index_offsets.push(0);

        for polys in per_band {
            for poly in &polys {
                let base_vertex = (vertices_f32.len() / 2) as u32;
                let (verts_f64, idxs) = crate::triangulate::triangulate_single_polygon(poly);
                vertices_f32.extend(verts_f64.into_iter().map(|v| v as f32));
                triangle_indices.extend(idxs.into_iter().map(|i| i + base_vertex));
            }
            band_index_offsets.push(triangle_indices.len() as u32);
        }

        ContourTriangulationResult {
            vertices_f32,
            triangle_indices,
            band_index_offsets,
            band_min: self.band_min.clone(),
            band_max: self.band_max.clone(),
        }
    }
}

/// Sparse normalized cell-to-polygon area weights (`sum(area_weight) == 1.0` per matched polygon).
#[derive(Debug, Clone, PartialEq)]
pub struct GridPolygonWeightsResult {
    /// 0-based input polygon row index for each weight entry.
    pub polygon_indices: Vec<u32>,
    /// Flattened row-major grid cell index (`row * width + col`).
    pub cell_indices: Vec<u32>,
    /// Normalized area weight per `(polygon_idx, cell_idx)` pair (sums to `1.0` per polygon).
    pub area_weights: Vec<f64>,
}

fn shift_polygon_x(poly: &Polygon<f64>, shift_x: f64) -> Polygon<f64> {
    let shift_ring = |ring: &LineString<f64>| {
        LineString::new(
            ring.0
                .iter()
                .map(|c| Coord {
                    x: c.x + shift_x,
                    y: c.y,
                })
                .collect(),
        )
    };
    Polygon::new(
        shift_ring(poly.exterior()),
        poly.interiors().iter().map(shift_ring).collect(),
    )
}

#[derive(Clone, Copy)]
struct GridExtent {
    x_lo: f64,
    x_hi: f64,
    y_lo: f64,
    y_hi: f64,
}

fn accumulate_polygon_cell_overlaps(
    poly: &Polygon<f64>,
    spec: &GridSpec,
    crs: CrsMode,
    ext: GridExtent,
    out: &mut Vec<(u32, f64)>,
) {
    let Some(bbox) = poly.bounding_rect() else {
        return;
    };
    if bbox.max().y <= ext.y_lo || bbox.min().y >= ext.y_hi {
        return;
    }

    let half_dx = spec.dx.abs() * 0.5;
    let half_dy = spec.dy.abs() * 0.5;
    let cell_area = spec.dx.abs() * spec.dy.abs();

    let shifts: &[f64] = match crs {
        CrsMode::Geographic => &[0.0, 360.0, -360.0],
        CrsMode::Projected => &[0.0],
    };

    for &shift in shifts {
        let sx_lo = bbox.min().x + shift;
        let sx_hi = bbox.max().x + shift;
        if sx_hi <= ext.x_lo || sx_lo >= ext.x_hi {
            continue;
        }

        let owned_shifted;
        let p_ref: &Polygon<f64> = if shift == 0.0 {
            poly
        } else {
            owned_shifted = shift_polygon_x(poly, shift);
            &owned_shifted
        };

        // Compute tight overlapping column and row index ranges (supports positive or negative dx/dy).
        let c_a = ((sx_lo.max(ext.x_lo) - spec.lon_min) / spec.dx).floor() as isize - 1;
        let c_b = ((sx_hi.min(ext.x_hi) - spec.lon_min) / spec.dx).ceil() as isize + 1;
        let c_min = c_a.min(c_b).clamp(0, (spec.width - 1) as isize) as usize;
        let c_max = c_a.max(c_b).clamp(0, (spec.width - 1) as isize) as usize;

        let r_a = ((bbox.min().y.max(ext.y_lo) - spec.lat_min) / spec.dy).floor() as isize - 1;
        let r_b = ((bbox.max().y.min(ext.y_hi) - spec.lat_min) / spec.dy).ceil() as isize + 1;
        let r_min = r_a.min(r_b).clamp(0, (spec.height - 1) as isize) as usize;
        let r_max = r_a.max(r_b).clamp(0, (spec.height - 1) as isize) as usize;

        for r in r_min..=r_max {
            let cy = spec.grid_y(r as f64);
            let y0 = cy - half_dy;
            let y1 = cy + half_dy;
            if y1 <= bbox.min().y || y0 >= bbox.max().y {
                continue;
            }
            let lat_scale = match crs {
                CrsMode::Geographic => cy.clamp(-90.0, 90.0).to_radians().cos().max(0.0),
                CrsMode::Projected => 1.0,
            };
            if lat_scale <= 0.0 {
                continue;
            }

            for c in c_min..=c_max {
                let cx = spec.grid_x(c as f64);
                let x0 = cx - half_dx;
                let x1 = cx + half_dx;
                if x1 <= sx_lo || x0 >= sx_hi {
                    continue;
                }

                let cell_poly = Polygon::new(
                    LineString::from(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]),
                    Vec::new(),
                );

                let overlap = if p_ref.contains(&cell_poly) {
                    cell_area
                } else {
                    p_ref.intersection(&cell_poly).unsigned_area()
                };

                if overlap > 0.0 && overlap.is_finite() {
                    out.push(((r * spec.width + c) as u32, overlap * lat_scale));
                }
            }
        }
    }
}

fn fallback_point_cell(
    geom: &Geometry<f64>,
    spec: &GridSpec,
    crs: CrsMode,
    ext: GridExtent,
) -> Option<u32> {
    let pt = match geom {
        Geometry::Point(p) => Some(*p),
        Geometry::Polygon(p) => p.interior_point().or_else(|| p.centroid()),
        Geometry::MultiPolygon(mp) => mp.interior_point().or_else(|| mp.centroid()),
        _ => None,
    }?;
    let (raw_x, py) = (pt.x(), pt.y());
    if !raw_x.is_finite() || !py.is_finite() || py < ext.y_lo || py > ext.y_hi {
        return None;
    }

    let shifts: &[f64] = match crs {
        CrsMode::Geographic => &[0.0, 360.0, -360.0],
        CrsMode::Projected => &[0.0],
    };

    for &shift in shifts {
        let px = raw_x + shift;
        if px >= ext.x_lo && px <= ext.x_hi {
            let c = ((px - spec.lon_min) / spec.dx)
                .round()
                .clamp(0.0, (spec.width - 1) as f64) as usize;
            let r = ((py - spec.lat_min) / spec.dy)
                .round()
                .clamp(0.0, (spec.height - 1) as f64) as usize;
            return Some((r * spec.width + c) as u32);
        }
    }
    None
}

/// Computes exact normalized cell-to-polygon area weights for a batch of WKB polygons
/// against a regular `GridSpec` (cell-center convention matching `sample_grid_bilinear`).
///
/// - Uses exact cell-box clipping (`geo::BooleanOps::intersection`) with a full-cell containment
///   fast path (`Polygon::contains`).
/// - Normalizes longitudes across `{-360, 0, +360}` per component polygon in `CrsMode::Geographic`
///   so `[0, 360)` grids cleanly intersect `[-180, 180)` and antimeridian-crossing polygons.
/// - Weights geographic cell overlap by `cos(lat_cell)` before normalizing per polygon so
///   `sum(area_weight) == 1.0`.
/// - Falls back to `interior_point` / `centroid` containing cell (`weight = 1.0`) for sub-cell
///   or sliver polygons whose clipped area rounds to zero.
pub fn grid_polygon_weights(
    spec: &GridSpec,
    wkbs: &[Option<&[u8]>],
    crs: CrsMode,
) -> Result<GridPolygonWeightsResult, String> {
    spec.validate_spec()?;

    let half_dx = spec.dx.abs() * 0.5;
    let half_dy = spec.dy.abs() * 0.5;
    let lon_end = spec.grid_x((spec.width - 1) as f64);
    let lat_end = spec.grid_y((spec.height - 1) as f64);
    let ext = GridExtent {
        x_lo: spec.lon_min.min(lon_end) - half_dx,
        x_hi: spec.lon_min.max(lon_end) + half_dx,
        y_lo: spec.lat_min.min(lat_end) - half_dy,
        y_hi: spec.lat_min.max(lat_end) + half_dy,
    };

    let per_poly: Vec<Result<Vec<(u32, f64)>, String>> = par::map_indices(wkbs.len(), |idx| {
        let Some(bytes) = wkbs[idx] else {
            return Ok(Vec::new());
        };
        let geom = parse_wkb(bytes)?;
        let mut raw_weights: Vec<(u32, f64)> = Vec::new();

        match &geom {
            Geometry::Polygon(p) => {
                accumulate_polygon_cell_overlaps(p, spec, crs, ext, &mut raw_weights);
            }
            Geometry::MultiPolygon(mp) => {
                for p in &mp.0 {
                    accumulate_polygon_cell_overlaps(p, spec, crs, ext, &mut raw_weights);
                }
            }
            _ => {}
        }

        if raw_weights.is_empty() {
            if let Some(cell_idx) = fallback_point_cell(&geom, spec, crs, ext) {
                return Ok(vec![(cell_idx, 1.0)]);
            }
            return Ok(Vec::new());
        }

        // Deduplicate by cell_idx (in case MultiPolygon parts touch the same cell) and normalize.
        raw_weights.sort_unstable_by_key(|&(cell_idx, _)| cell_idx);
        let mut merged: Vec<(u32, f64)> = Vec::with_capacity(raw_weights.len());
        let mut total = 0.0f64;
        for (cell_idx, w) in raw_weights {
            total += w;
            if let Some(last) = merged.last_mut()
                && last.0 == cell_idx
            {
                last.1 += w;
            } else {
                merged.push((cell_idx, w));
            }
        }

        if total <= 0.0 || !total.is_finite() {
            return Ok(Vec::new());
        }
        for (_, w) in &mut merged {
            *w /= total;
        }
        Ok(merged)
    });

    let mut polygon_indices = Vec::new();
    let mut cell_indices = Vec::new();
    let mut area_weights = Vec::new();

    for (poly_idx, res) in per_poly.into_iter().enumerate() {
        let entries = res?;
        for (cell_idx, w) in entries {
            polygon_indices.push(poly_idx as u32);
            cell_indices.push(cell_idx);
            area_weights.push(w);
        }
    }

    Ok(GridPolygonWeightsResult {
        polygon_indices,
        cell_indices,
        area_weights,
    })
}

/// Converts a `ContourPolygonsResult` into one ISO WKB `MultiPolygon` per band
/// (grouping CCW exterior rings with any contained CW hole rings).
pub fn contour_polygons_to_wkb(res: &ContourPolygonsResult) -> Vec<Option<Vec<u8>>> {
    group_contour_rings_by_band(res)
        .into_iter()
        .map(|polys| {
            if polys.is_empty() {
                None
            } else {
                Some(encode_wkb(&Geometry::MultiPolygon(MultiPolygon::new(
                    polys,
                ))))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Area;

    #[test]
    fn bilinear_sampling_handles_corners_interpolation_antimeridian_and_nan() {
        // 3x2 grid spanning lon 150..190 (dx=20), lat -50..-30 (dy=20)
        // row 0 (lat -50): [0, 10, 20]
        // row 1 (lat -30): [100, 110, NaN]
        let spec = GridSpec {
            width: 3,
            height: 2,
            lon_min: 150.0,
            lat_min: -50.0,
            dx: 20.0,
            dy: 20.0,
        };
        let grid = [0.0f32, 10.0, 20.0, 100.0, 110.0, f32::NAN];

        // Exact corner
        assert!((sample_grid_bilinear(&grid, &spec, 150.0, -50.0) - 0.0).abs() < 1e-6);
        // Center of cell (0, 0): lon=160, lat=-40 -> avg(0, 10, 100, 110) = 55
        assert!((sample_grid_bilinear(&grid, &spec, 160.0, -40.0) - 55.0).abs() < 1e-6);
        // Cell touching NaN corner -> NaN
        assert!(sample_grid_bilinear(&grid, &spec, 180.0, -40.0).is_nan());
        // Out of bounds -> NaN
        assert!(sample_grid_bilinear(&grid, &spec, 140.0, -40.0).is_nan());

        // Antimeridian wrap: -175° == 185° on 150..190 grid
        let grid_clean = [0.0f32, 10.0, 20.0, 0.0, 10.0, 20.0];
        let v = sample_grid_bilinear(&grid_clean, &spec, -175.0, -40.0);
        assert!((v - 17.5).abs() < 1e-5);
    }

    #[test]
    fn lerp_grid_frames_interpolates_and_preserves_nan() {
        let a = [10.0f32, 20.0, f32::NAN];
        let b = [30.0f32, 40.0, 50.0];
        let mid = lerp_grid_frames(&a, &b, 0.25).unwrap();
        assert!((mid[0] - 15.0).abs() < 1e-6);
        assert!((mid[1] - 25.0).abs() < 1e-6);
        assert!(mid[2].is_nan());
    }

    #[test]
    fn isolines_stitch_continuous_slope_and_closed_peak() {
        // 5x5 radial peak centered at (2, 2) with height 10 - dist
        let spec = GridSpec {
            width: 5,
            height: 5,
            lon_min: 0.0,
            lat_min: 0.0,
            dx: 1.0,
            dy: 1.0,
        };
        let mut grid = vec![0.0f32; 25];
        for r in 0..5 {
            for c in 0..5 {
                let d = (((r as f64 - 2.0).powi(2) + (c as f64 - 2.0).powi(2)).sqrt()) as f32;
                grid[r * 5 + c] = 10.0 - d;
            }
        }

        let res = isolines_from_grid(&grid, &spec, &[8.5]).unwrap();
        // Level 8.5 (radius 1.5 around center (2,2)) must stitch into 1 single closed loop!
        assert_eq!(res.level_values, vec![8.5]);
        assert_eq!(res.line_offsets.len(), 2);
        let n_pts = (res.line_offsets[1] - res.line_offsets[0]) as usize;
        assert!(n_pts >= 5);
        // Closed loop: first vertex == last vertex
        assert!((res.vertices[0] - res.vertices[2 * (n_pts - 1)]).abs() < 1e-9);
        assert!((res.vertices[1] - res.vertices[2 * (n_pts - 1) + 1]).abs() < 1e-9);
    }

    #[test]
    fn contour_polygons_handle_bands_holes_and_wkb_roundtrip() {
        // 5x5 peak (center = 10, ring around it = 6, border = 0)
        // Band [3.0, 8.0] is a donut (1 exterior ring + 1 interior hole around center peak)!
        let spec = GridSpec {
            width: 5,
            height: 5,
            lon_min: 0.0,
            lat_min: 0.0,
            dx: 1.0,
            dy: 1.0,
        };
        let mut grid = vec![0.0f32; 25];
        for r in 0..5 {
            for c in 0..5 {
                let d = (((r as f64 - 2.0).powi(2) + (c as f64 - 2.0).powi(2)).sqrt()) as f32;
                grid[r * 5 + c] = (10.0 - 4.0 * d).max(0.0);
            }
        }

        let res = contour_polygons_from_grid(&grid, &spec, &[3.0, 8.0, f32::INFINITY]).unwrap();
        assert_eq!(res.band_min, vec![3.0, 8.0]);
        assert_eq!(res.band_max, vec![8.0, f32::INFINITY]);

        let wkbs = contour_polygons_to_wkb(&res);
        assert_eq!(wkbs.len(), 2);
        let band0_bytes = wkbs[0].as_ref().expect("donut band WKB");
        let band1_bytes = wkbs[1].as_ref().expect("peak cap WKB");

        let g0 = crate::wkb_io::parse_wkb(band0_bytes).unwrap();
        let g1 = crate::wkb_io::parse_wkb(band1_bytes).unwrap();
        match g0 {
            Geometry::MultiPolygon(mp) => {
                assert_eq!(mp.0.len(), 1);
                assert_eq!(
                    mp.0[0].interiors().len(),
                    1,
                    "expected 1 interior hole for donut band"
                );
                assert!(mp.unsigned_area() > 1.0);
            }
            other => panic!("expected MultiPolygon, got {other:?}"),
        }
        match g1 {
            Geometry::MultiPolygon(mp) => {
                assert_eq!(mp.0.len(), 1);
                assert!(mp.unsigned_area() > 0.1);
            }
            other => panic!("expected MultiPolygon, got {other:?}"),
        }
    }

    fn point_in_triangle(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
        let sign = |p1: [f64; 2], p2: [f64; 2], p3: [f64; 2]| {
            (p1[0] - p3[0]) * (p2[1] - p3[1]) - (p2[0] - p3[0]) * (p1[1] - p3[1])
        };
        let d1 = sign(p, a, b);
        let d2 = sign(p, b, c);
        let d3 = sign(p, c, a);
        let has_neg = d1 < -1e-6 || d2 < -1e-6 || d3 < -1e-6;
        let has_pos = d1 > 1e-6 || d2 > 1e-6 || d3 > 1e-6;
        !(has_neg && has_pos)
    }

    #[test]
    fn triangulate_preserves_holes_bounds_winding_and_area_oracle() {
        // 1. Explicit donut-with-hole check: center (2.0, 2.0) must NOT be covered by band 0 triangles.
        let spec = GridSpec {
            width: 5,
            height: 5,
            lon_min: 0.0,
            lat_min: 0.0,
            dx: 1.0,
            dy: 1.0,
        };
        let mut grid = vec![0.0f32; 25];
        for r in 0..5 {
            for c in 0..5 {
                let d = (((r as f64 - 2.0).powi(2) + (c as f64 - 2.0).powi(2)).sqrt()) as f32;
                grid[r * 5 + c] = (10.0 - 4.0 * d).max(0.0);
            }
        }
        let contours =
            contour_polygons_from_grid(&grid, &spec, &[3.0, 8.0, f32::INFINITY]).unwrap();
        let mesh = contours.triangulate();
        let wkbs = contour_polygons_to_wkb(&contours);

        assert_eq!(mesh.band_index_offsets.len(), 3);
        assert_eq!(mesh.band_index_offsets[0], 0);
        assert_eq!(
            *mesh.band_index_offsets.last().unwrap() as usize,
            mesh.triangle_indices.len()
        );
        let num_verts = mesh.vertices_f32.len() / 2;

        // Verify band 0 (donut) never covers hole center (2.0, 2.0)
        let b0_start = mesh.band_index_offsets[0] as usize;
        let b0_end = mesh.band_index_offsets[1] as usize;
        assert!(b0_end > b0_start && (b0_end - b0_start).is_multiple_of(3));
        for &[t0, t1, t2] in mesh.triangle_indices[b0_start..b0_end].as_chunks::<3>().0 {
            let (i0, i1, i2) = (t0 as usize, t1 as usize, t2 as usize);
            assert!(i0 < num_verts && i1 < num_verts && i2 < num_verts);
            let a = [
                mesh.vertices_f32[2 * i0] as f64,
                mesh.vertices_f32[2 * i0 + 1] as f64,
            ];
            let b = [
                mesh.vertices_f32[2 * i1] as f64,
                mesh.vertices_f32[2 * i1 + 1] as f64,
            ];
            let c = [
                mesh.vertices_f32[2 * i2] as f64,
                mesh.vertices_f32[2 * i2 + 1] as f64,
            ];
            assert!(
                !point_in_triangle([2.0, 2.0], a, b, c),
                "donut hole center (2.0, 2.0) was erroneously covered by a triangle"
            );
        }

        // Verify exact area match per band against independent WKB MultiPolygon unsigned_area()
        for b in 0..2 {
            let s = mesh.band_index_offsets[b] as usize;
            let e = mesh.band_index_offsets[b + 1] as usize;
            let mut tri_area = 0.0f64;
            for &[t0, t1, t2] in mesh.triangle_indices[s..e].as_chunks::<3>().0 {
                let (i0, i1, i2) = (t0 as usize, t1 as usize, t2 as usize);
                let (ax, ay) = (
                    mesh.vertices_f32[2 * i0] as f64,
                    mesh.vertices_f32[2 * i0 + 1] as f64,
                );
                let (bx, by) = (
                    mesh.vertices_f32[2 * i1] as f64,
                    mesh.vertices_f32[2 * i1 + 1] as f64,
                );
                let (cx, cy) = (
                    mesh.vertices_f32[2 * i2] as f64,
                    mesh.vertices_f32[2 * i2 + 1] as f64,
                );
                tri_area += 0.5 * ((bx - ax) * (cy - ay) - (cx - ax) * (by - ay)).abs();
            }
            let expected_area = match crate::wkb_io::parse_wkb(wkbs[b].as_ref().unwrap()).unwrap() {
                Geometry::MultiPolygon(mp) => mp.unsigned_area(),
                _ => 0.0,
            };
            assert!(
                (tri_area - expected_area).abs() < 1e-3,
                "band {b} area mismatch: tri={tri_area}, expected={expected_area}"
            );
        }

        // 2. Deterministic PRNG fuzz oracle across 20 multi-band + NaN-masked grids
        let mut seed: u64 = 0x5eed_cafe_1234_5678;
        let mut next_f32 = || -> f32 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) as f32) / ((1u64 << 31) as f32)
        };

        for case in 0..20 {
            let w = 6 + (case % 5);
            let h = 6 + ((case * 3) % 5);
            let fspec = GridSpec {
                width: w,
                height: h,
                lon_min: 150.0,
                lat_min: -52.0,
                dx: 0.25,
                dy: 0.25,
            };
            let mut fgrid = vec![0.0f32; w * h];
            for (idx, cell) in fgrid.iter_mut().enumerate() {
                let v = next_f32() * 100.0;
                *cell = if case % 4 == 0 && idx % 17 == 3 {
                    f32::NAN
                } else {
                    v
                };
            }
            let c = contour_polygons_from_grid(&fgrid, &fspec, &[20.0, 45.0, 70.0, f32::INFINITY])
                .unwrap();
            let m = c.triangulate();
            let cwkb = contour_polygons_to_wkb(&c);
            let nv = m.vertices_f32.len() / 2;
            assert_eq!(m.band_index_offsets.len(), 4);
            assert!(m.triangle_indices.len().is_multiple_of(3));

            for b in 0..3 {
                let s = m.band_index_offsets[b] as usize;
                let e = m.band_index_offsets[b + 1] as usize;
                assert!(s <= e && (e - s).is_multiple_of(3));
                let mut tri_area = 0.0f64;
                for &[t0, t1, t2] in m.triangle_indices[s..e].as_chunks::<3>().0 {
                    let (i0, i1, i2) = (t0 as usize, t1 as usize, t2 as usize);
                    assert!(i0 < nv && i1 < nv && i2 < nv);
                    let (ax, ay) = (
                        m.vertices_f32[2 * i0] as f64,
                        m.vertices_f32[2 * i0 + 1] as f64,
                    );
                    let (bx, by) = (
                        m.vertices_f32[2 * i1] as f64,
                        m.vertices_f32[2 * i1 + 1] as f64,
                    );
                    let (cx, cy) = (
                        m.vertices_f32[2 * i2] as f64,
                        m.vertices_f32[2 * i2 + 1] as f64,
                    );
                    tri_area += 0.5 * ((bx - ax) * (cy - ay) - (cx - ax) * (by - ay)).abs();
                }
                let expected = match cwkb[b].as_deref() {
                    Some(bytes) => match crate::wkb_io::parse_wkb(bytes).unwrap() {
                        Geometry::MultiPolygon(mp) => mp.unsigned_area(),
                        _ => 0.0,
                    },
                    None => 0.0,
                };
                assert!(
                    (tri_area - expected).abs() < 1e-2,
                    "fuzz case {case} band {b}: tri={tri_area} vs expected={expected}"
                );
            }
        }
    }

    #[test]
    fn grid_polygon_weights_oracle_exact_holes_cos_lat_antimeridian_and_subcell() {
        let poly_wkb = |ext: Vec<(f64, f64)>, holes: Vec<Vec<(f64, f64)>>| {
            let p = Polygon::new(
                LineString::from(ext),
                holes.into_iter().map(LineString::from).collect(),
            );
            encode_wkb(&Geometry::Polygon(p))
        };

        // 1. Projected 5x5 grid (centers at 0,1,2,3,4 -> cells span [-0.5, 4.5])
        let spec = GridSpec {
            width: 5,
            height: 5,
            lon_min: 0.0,
            lat_min: 0.0,
            dx: 1.0,
            dy: 1.0,
        };
        // Poly 0: exact cell (r=1, c=1) -> [0.5..1.5, 0.5..1.5]
        let p_single = poly_wkb(
            vec![(0.5, 0.5), (1.5, 0.5), (1.5, 1.5), (0.5, 1.5), (0.5, 0.5)],
            vec![],
        );
        // Poly 1: 50/50 split across (r=1, c=1) and (r=1, c=2) -> [0.5..2.5, 0.5..1.5]
        let p_split = poly_wkb(
            vec![(0.5, 0.5), (2.5, 0.5), (2.5, 1.5), (0.5, 1.5), (0.5, 0.5)],
            vec![],
        );
        // Poly 2: 3x3 donut [0.5..3.5, 0.5..3.5] with center hole [1.5..2.5, 1.5..2.5] -> 8 cells * 0.125
        let p_donut = poly_wkb(
            vec![(0.5, 0.5), (3.5, 0.5), (3.5, 3.5), (0.5, 3.5), (0.5, 0.5)],
            vec![vec![
                (1.5, 1.5),
                (1.5, 2.5),
                (2.5, 2.5),
                (2.5, 1.5),
                (1.5, 1.5),
            ]],
        );
        // Poly 3: Point / sub-cell fallback at (3.1, 2.9) -> cell (r=3, c=3) = idx 18
        let p_subcell = encode_wkb(&Geometry::Point(geo::Point::new(3.1, 2.9)));
        // Poly 4: Completely outside grid -> 0 entries
        let p_outside = poly_wkb(
            vec![
                (20.0, 20.0),
                (21.0, 20.0),
                (21.0, 21.0),
                (20.0, 21.0),
                (20.0, 20.0),
            ],
            vec![],
        );

        let res = grid_polygon_weights(
            &spec,
            &[
                Some(p_single.as_slice()),
                Some(p_split.as_slice()),
                Some(p_donut.as_slice()),
                Some(p_subcell.as_slice()),
                Some(p_outside.as_slice()),
                None,
            ],
            CrsMode::Projected,
        )
        .unwrap();

        let entries_for = |pid: u32| -> Vec<(u32, f64)> {
            res.polygon_indices
                .iter()
                .zip(res.cell_indices.iter())
                .zip(res.area_weights.iter())
                .filter(|&((&p, _), _)| p == pid)
                .map(|((_, &c), &w)| (c, w))
                .collect()
        };

        // Single cell (r=1, c=1 -> idx 6)
        let e0 = entries_for(0);
        assert_eq!(e0.len(), 1);
        assert_eq!(e0[0].0, 6);
        assert!((e0[0].1 - 1.0).abs() < 1e-12);

        // 50/50 split (idx 6 and idx 7)
        let e1 = entries_for(1);
        assert_eq!(e1.len(), 2);
        assert_eq!(e1[0].0, 6);
        assert_eq!(e1[1].0, 7);
        assert!((e1[0].1 - 0.5).abs() < 1e-12);
        assert!((e1[1].1 - 0.5).abs() < 1e-12);

        // 3x3 donut -> 8 outer cells, center (r=2, c=2 -> idx 12) excluded
        let e2 = entries_for(2);
        assert_eq!(e2.len(), 8);
        assert!(
            e2.iter()
                .all(|&(c, w)| c != 12 && (w - 0.125).abs() < 1e-12)
        );

        // Sub-cell fallback -> cell (r=3, c=3 -> idx 18) with weight 1.0
        let e3 = entries_for(3);
        assert_eq!(e3, vec![(18, 1.0)]);

        // Outside & null -> empty
        assert!(entries_for(4).is_empty());
        assert!(entries_for(5).is_empty());

        // 2. Geographic cos(lat) ratio test: 2 rows at lat -50° and -30° (dy = 20°)
        let lat_spec = GridSpec {
            width: 2,
            height: 2,
            lon_min: 170.0,
            lat_min: -50.0,
            dx: 1.0,
            dy: 20.0,
        };
        // Equal planar overlap on row 0 (lat -50) and row 1 (lat -30) in col 0 [169.5..170.5]
        let p_lat = poly_wkb(
            vec![
                (169.5, -60.0),
                (170.5, -60.0),
                (170.5, -20.0),
                (169.5, -20.0),
                (169.5, -60.0),
            ],
            vec![],
        );
        let geo_res =
            grid_polygon_weights(&lat_spec, &[Some(p_lat.as_slice())], CrsMode::Geographic)
                .unwrap();
        assert_eq!(geo_res.cell_indices, vec![0, 2]);
        let cos_s = (-50.0f64).to_radians().cos();
        let cos_n = (-30.0f64).to_radians().cos();
        assert!((geo_res.area_weights[0] - cos_s / (cos_s + cos_n)).abs() < 1e-12);
        assert!((geo_res.area_weights[1] - cos_n / (cos_s + cos_n)).abs() < 1e-12);

        // 3. Antimeridian & [0, 360) GFS grid vs [-180, 180) Chatham Islands + split MultiPolygon
        let gfs_spec = GridSpec {
            width: 41,
            height: 21,
            lon_min: 150.0,
            lat_min: -50.0,
            dx: 1.0,
            dy: 1.0,
        };
        // Chatham Islands in [-180, 180): lon [-176.8..-176.2] -> +360 -> [183.2..183.8]
        let p_chatham = poly_wkb(
            vec![
                (-176.8, -44.2),
                (-176.2, -44.2),
                (-176.2, -43.8),
                (-176.8, -43.8),
                (-176.8, -44.2),
            ],
            vec![],
        );
        // Split MultiPolygon straddling ±180°: one half at [179.6..180.0], other at [-180.0..-179.6]
        let mp_split = MultiPolygon::new(vec![
            Polygon::new(
                LineString::from(vec![
                    (179.6, -44.2),
                    (180.0, -44.2),
                    (180.0, -43.8),
                    (179.6, -43.8),
                    (179.6, -44.2),
                ]),
                vec![],
            ),
            Polygon::new(
                LineString::from(vec![
                    (-180.0, -44.2),
                    (-179.6, -44.2),
                    (-179.6, -43.8),
                    (-180.0, -43.8),
                    (-180.0, -44.2),
                ]),
                vec![],
            ),
        ]);
        let p_am_mp = encode_wkb(&Geometry::MultiPolygon(mp_split));

        let am_res = grid_polygon_weights(
            &gfs_spec,
            &[Some(p_chatham.as_slice()), Some(p_am_mp.as_slice())],
            CrsMode::Geographic,
        )
        .unwrap();

        for pid in 0..2u32 {
            let sum: f64 = am_res
                .polygon_indices
                .iter()
                .zip(am_res.area_weights.iter())
                .filter(|&(&p, _)| p == pid)
                .map(|(_, &w)| w)
                .sum();
            assert!(
                (sum - 1.0).abs() < 1e-12,
                "antimeridian poly {pid} sum={sum}"
            );
        }
        // Split MultiPolygon covers [179.6..180.4] -> single cell centered at lon=180 (col=30, row=6 -> idx 6*41+30 = 276)
        let am_cells: Vec<u32> = am_res
            .polygon_indices
            .iter()
            .zip(am_res.cell_indices.iter())
            .filter(|&(&p, _)| p == 1)
            .map(|(_, &c)| c)
            .collect();
        assert_eq!(am_cells, vec![6 * 41 + 30]);

        // 4. Deterministic PRNG fuzz oracle across 30 randomized polygons (conservation == 1.0)
        let mut seed: u64 = 0x1234_5678_9abc_def0;
        let mut next_f64 = || -> f64 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 11) as f64) / ((1u64 << 53) as f64)
        };
        let mut fuzz_wkbs = Vec::with_capacity(30);
        for i in 0..30 {
            let x0 = 152.0 + next_f64() * 34.0;
            let y0 = -48.0 + next_f64() * 16.0;
            let w = if i % 5 == 0 {
                0.02 // tiny sub-cell polygon
            } else {
                0.3 + next_f64() * 3.0
            };
            let h = if i % 5 == 0 {
                0.02
            } else {
                0.3 + next_f64() * 3.0
            };
            // Concave L-shape for odd indices
            let ring = if i % 2 == 1 {
                vec![
                    (x0, y0),
                    (x0 + w, y0),
                    (x0 + w, y0 + h * 0.4),
                    (x0 + w * 0.4, y0 + h * 0.4),
                    (x0 + w * 0.4, y0 + h),
                    (x0, y0 + h),
                    (x0, y0),
                ]
            } else {
                vec![
                    (x0, y0),
                    (x0 + w, y0),
                    (x0 + w, y0 + h),
                    (x0, y0 + h),
                    (x0, y0),
                ]
            };
            fuzz_wkbs.push(poly_wkb(ring, vec![]));
        }
        let slices: Vec<Option<&[u8]>> = fuzz_wkbs.iter().map(|b| Some(b.as_slice())).collect();
        let fuzz_res = grid_polygon_weights(&gfs_spec, &slices, CrsMode::Geographic).unwrap();
        let max_cell = (gfs_spec.width * gfs_spec.height) as u32;
        for pid in 0..30u32 {
            let mut sum = 0.0;
            let mut count = 0usize;
            for ((&p, &c), &w) in fuzz_res
                .polygon_indices
                .iter()
                .zip(fuzz_res.cell_indices.iter())
                .zip(fuzz_res.area_weights.iter())
            {
                if p == pid {
                    assert!(c < max_cell);
                    assert!(w > 0.0 && w <= 1.0 + 1e-12);
                    sum += w;
                    count += 1;
                }
            }
            assert!(count >= 1, "fuzz poly {pid} dropped to 0 cells");
            assert!((sum - 1.0).abs() < 1e-12, "fuzz poly {pid} sum={sum}");
        }
    }
}
