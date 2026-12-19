//! Pure-Rust regular-grid raster primitives:
//! - Bilinear point sampling with `NaN` masking and antimeridian longitude wrapping (`sample_grid_bilinear`)
//! - Linear frame interpolation (`lerp_grid_frames`)
//! - Marching-squares isoline extraction with topological edge-keyed polyline stitching (`isolines_from_grid`)
//! - Watertight filled contour-band polygonization via 4-triangle cell splitting and half-edge cancellation (`contour_polygons_from_grid`)
//!
//! Zero external crate dependencies beyond `geo` (already in `cosmkiwi-spatial-core`);
//! compiles cleanly to both multi-threaded native targets and single-threaded `wasm32`.

use std::collections::HashMap;

use geo::{Coord, Geometry, LineString, MultiPolygon, Polygon};

use crate::par;
use crate::wkb_io::encode_wkb;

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
    pub fn validate(&self, grid_len: usize) -> Result<(), String> {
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
        if grid_len != expected {
            return Err(format!(
                "grid length ({grid_len}) != width * height ({expected})"
            ));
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

/// Converts a `ContourPolygonsResult` into one ISO WKB `MultiPolygon` per band
/// (grouping CCW exterior rings with any contained CW hole rings).
pub fn contour_polygons_to_wkb(res: &ContourPolygonsResult) -> Vec<Option<Vec<u8>>> {
    use geo::Contains;

    let num_bands = res.band_min.len();
    let mut band_exteriors: Vec<Vec<LineString<f64>>> = vec![Vec::new(); num_bands];
    let mut band_holes: Vec<Vec<LineString<f64>>> = vec![Vec::new(); num_bands];

    for r_idx in 0..res.band_indices.len() {
        let b = res.band_indices[r_idx] as usize;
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

    let mut out = Vec::with_capacity(num_bands);
    for b in 0..num_bands {
        if band_exteriors[b].is_empty() {
            out.push(None);
            continue;
        }
        let mut polys: Vec<Polygon<f64>> = band_exteriors[b]
            .drain(..)
            .map(|ext| Polygon::new(ext, Vec::new()))
            .collect();

        // Assign each CW hole ring to the smallest exterior polygon that contains its first vertex.
        for hole in band_holes[b].drain(..) {
            if let Some(first_pt) = hole.0.first().copied() {
                let pt = geo::Point::from(first_pt);
                if let Some(parent) = polys.iter_mut().find(|p| p.contains(&pt)) {
                    let mut interiors = parent.interiors().to_vec();
                    interiors.push(hole);
                    *parent = Polygon::new(parent.exterior().clone(), interiors);
                }
            }
        }

        let mp = MultiPolygon::new(polys);
        out.push(Some(encode_wkb(&Geometry::MultiPolygon(mp))));
    }
    out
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
}
