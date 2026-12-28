//! R-Tree linear proximity & snapping index (`rstar` + `geo`) supporting exact `Projected`
//! (Euclidean) and `Geographic` (Haversine) nearest-line and radius (`within_tolerance`) queries
//! with linear referencing (`snap_x`, `snap_y`, `fraction` in `0.0..=1.0`).
//!
//! Each segment of each `LineString` / `MultiLineString` is indexed as its own R-Tree leaf for
//! tight AABB pruning on long curved roads, pipes, and rivers.
//!
//! Multipart `fraction` semantics:
//! - Computed relative to the **total length of all parts** of the feature in component order.
//! - Zero-length / degenerate lines return `fraction = 0.0` and snap to their vertex.
//! - Preserves the original 0-based `row_idx` (`edge_idx`) of each feature so demand-to-edge
//!   snapping produces a decoupled association table for `NetworkGraph` without mutating it.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ops::ControlFlow;

use geo::{
    Closest, ClosestPoint, Coord, Distance, Euclidean, Geometry, Haversine, HaversineClosestPoint,
    Line, LineString, Point,
};
use rstar::{AABB, RTree, RTreeNode, RTreeObject};

use crate::length::CrsMode;
use crate::par;
use crate::proximity::{
    aabb_distance_lower_bound, cmp_nearest_candidate, point_distance, search_envelopes,
};
use crate::wkb_io::parse_wkb;

#[derive(Clone, Debug)]
struct LineLeaf {
    line_idx: usize,
    seg_idx: usize,
    envelope: AABB<[f64; 2]>,
}

impl RTreeObject for LineLeaf {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

struct IndexedLine {
    id: String,
    row_idx: u32,
    segments: Vec<Line<f64>>,
}

/// Single snapped match on a line feature.
#[derive(Debug, Clone, PartialEq)]
pub struct LineSnapMatch<'a> {
    pub id: &'a str,
    pub edge_idx: u32,
    pub distance_m: f64,
    pub snap_x: f64,
    pub snap_y: f64,
    pub fraction: f64,
}

/// Result of a batch `nearest` query over `N` query points.
#[derive(Debug, Clone, PartialEq)]
pub struct NearestLinesResult {
    pub ids: Vec<Option<String>>,
    pub edge_indices: Vec<Option<u32>>,
    pub distances: Vec<Option<f64>>,
    pub snap_xs: Vec<Option<f64>>,
    pub snap_ys: Vec<Option<f64>>,
    pub fractions: Vec<Option<f64>>,
}

/// Result of a batch `within_tolerance` query (many-to-many pair table, deduplicated per line).
#[derive(Debug, Clone, PartialEq)]
pub struct WithinToleranceLinesResult {
    pub query_indices: Vec<u32>,
    pub line_ids: Vec<String>,
    pub edge_indices: Vec<u32>,
    pub distances: Vec<f64>,
    pub snap_xs: Vec<f64>,
    pub snap_ys: Vec<f64>,
    pub fractions: Vec<f64>,
}

struct LineHeapItem<'a> {
    lower_bound: f64,
    node: &'a RTreeNode<LineLeaf>,
}

impl PartialEq for LineHeapItem<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.lower_bound.to_bits() == other.lower_bound.to_bits()
    }
}

impl Eq for LineHeapItem<'_> {}

impl PartialOrd for LineHeapItem<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for LineHeapItem<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        other.lower_bound.total_cmp(&self.lower_bound)
    }
}

fn collect_linestrings(geom: &Geometry<f64>, out: &mut Vec<Line<f64>>) {
    match geom {
        Geometry::LineString(ls) => push_linestring_segments(ls, out),
        Geometry::MultiLineString(mls) => {
            for ls in &mls.0 {
                push_linestring_segments(ls, out);
            }
        }
        Geometry::GeometryCollection(gc) => {
            for g in &gc.0 {
                collect_linestrings(g, out);
            }
        }
        _ => {}
    }
}

fn push_linestring_segments(ls: &LineString<f64>, out: &mut Vec<Line<f64>>) {
    let coords = &ls.0;
    if coords.is_empty() {
        return;
    }
    if coords.len() == 1 {
        let c = coords[0];
        if c.x.is_finite() && c.y.is_finite() {
            out.push(Line::new(c, c));
        }
        return;
    }
    for pair in coords.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite() {
            out.push(Line::new(a, b));
        }
    }
}

#[inline]
fn segment_envelope(seg: &Line<f64>) -> AABB<[f64; 2]> {
    let min_x = seg.start.x.min(seg.end.x);
    let max_x = seg.start.x.max(seg.end.x);
    let min_y = seg.start.y.min(seg.end.y);
    let max_y = seg.start.y.max(seg.end.y);
    AABB::from_corners([min_x, min_y], [max_x, max_y])
}

#[inline]
fn segment_length(seg: &Line<f64>, crs: CrsMode) -> f64 {
    point_distance(seg.start_point(), seg.end_point(), crs)
}

/// Projects `pt` onto `seg` under `crs`, returning `(distance, snap_point, local_t in 0..=1)`.
#[inline]
fn snap_point_to_segment(pt: Point<f64>, seg: &Line<f64>, crs: CrsMode) -> (f64, Point<f64>, f64) {
    if seg.start == seg.end {
        let sp = Point::from(seg.start);
        return (point_distance(pt, sp, crs), sp, 0.0);
    }

    match crs {
        CrsMode::Projected => {
            let snap = match seg.closest_point(&pt) {
                Closest::Intersection(p) | Closest::SinglePoint(p) => p,
                Closest::Indeterminate => {
                    let ds = Euclidean.distance(pt, seg.start_point());
                    let de = Euclidean.distance(pt, seg.end_point());
                    if ds <= de {
                        seg.start_point()
                    } else {
                        seg.end_point()
                    }
                }
            };
            let dist = Euclidean.distance(pt, snap);
            let dx = seg.end.x - seg.start.x;
            let dy = seg.end.y - seg.start.y;
            let len_sq = dx * dx + dy * dy;
            let t = if len_sq > 0.0 {
                (((snap.x() - seg.start.x) * dx + (snap.y() - seg.start.y) * dy) / len_sq)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            (dist, snap, t)
        }
        CrsMode::Geographic => {
            let snap = match seg.haversine_closest_point(&pt) {
                Closest::Intersection(p) | Closest::SinglePoint(p) => p,
                Closest::Indeterminate => {
                    let ds = Haversine.distance(pt, seg.start_point());
                    let de = Haversine.distance(pt, seg.end_point());
                    if ds <= de {
                        seg.start_point()
                    } else {
                        seg.end_point()
                    }
                }
            };
            let dist = Haversine.distance(pt, snap);
            let seg_len = Haversine.distance(seg.start_point(), seg.end_point());
            let t = if seg_len > 0.0 {
                (Haversine.distance(seg.start_point(), snap) / seg_len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (dist, snap, t)
        }
    }
}

/// Computes linear-referencing fraction (`0.0..=1.0`) along the entire (possibly multipart) line
/// for a snap at `(seg_idx, local_t)`.
fn compute_line_fraction(line: &IndexedLine, seg_idx: usize, local_t: f64, crs: CrsMode) -> f64 {
    let mut len_before = 0.0;
    let mut seg_len = 0.0;
    let mut total_len = 0.0;

    for (i, seg) in line.segments.iter().enumerate() {
        let l = segment_length(seg, crs);
        if i < seg_idx {
            len_before += l;
        } else if i == seg_idx {
            seg_len = l;
        }
        total_len += l;
    }

    if total_len > 0.0 {
        ((len_before + local_t * seg_len) / total_len).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// R-Tree line proximity & linear-referencing snapping index.
pub struct LineIndex {
    tree: RTree<LineLeaf>,
    lines: Vec<IndexedLine>,
}

impl LineIndex {
    /// Builds a `LineIndex` from parallel slices of line IDs and WKB `LineString` / `MultiLineString` bytes.
    /// Null, empty, or non-line geometries are skipped while preserving each feature's original `row_idx`.
    pub fn from_wkb(ids: Vec<String>, wkbs: &[Option<&[u8]>]) -> Result<Self, String> {
        if ids.len() != wkbs.len() {
            return Err(format!(
                "LineIndex id count ({}) != geometry count ({})",
                ids.len(),
                wkbs.len()
            ));
        }

        let mut lines = Vec::with_capacity(ids.len());
        let mut leaves = Vec::with_capacity(ids.len() * 2);

        for (row_i, (id, opt_wkb)) in ids.into_iter().zip(wkbs.iter()).enumerate() {
            let Some(bytes) = opt_wkb else {
                continue;
            };
            let geom = parse_wkb(bytes)?;
            let mut segments = Vec::new();
            collect_linestrings(&geom, &mut segments);
            if segments.is_empty() {
                continue;
            }
            let line_idx = lines.len();
            for (seg_idx, seg) in segments.iter().enumerate() {
                leaves.push(LineLeaf {
                    line_idx,
                    seg_idx,
                    envelope: segment_envelope(seg),
                });
            }
            lines.push(IndexedLine {
                id,
                row_idx: row_i as u32,
                segments,
            });
        }

        let tree = RTree::bulk_load(leaves);
        Ok(Self { tree, lines })
    }

    /// Number of indexed line features.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Finds the nearest line feature and snapped point for `(qx, qy)`.
    pub fn nearest_one(
        &self,
        qx: f64,
        qy: f64,
        max_distance_meters: Option<f64>,
        crs: CrsMode,
    ) -> Option<LineSnapMatch<'_>> {
        if self.lines.is_empty() || !qx.is_finite() || !qy.is_finite() {
            return None;
        }
        if let Some(max_d) = max_distance_meters
            && (!max_d.is_finite() || max_d < 0.0)
        {
            return None;
        }

        let pt = Point::new(qx, qy);
        let max_cap = max_distance_meters.unwrap_or(f64::INFINITY);

        let mut heap: BinaryHeap<LineHeapItem<'_>> = BinaryHeap::new();
        for child in self.tree.root().children() {
            let lb = aabb_distance_lower_bound(qx, qy, &child.envelope(), crs);
            if lb <= max_cap {
                heap.push(LineHeapItem {
                    lower_bound: lb,
                    node: child,
                });
            }
        }

        // Best candidate: (dist, line_idx, seg_idx, snap_coord, local_t)
        let mut best: Option<(f64, usize, usize, Coord<f64>, f64)> = None;

        while let Some(LineHeapItem { lower_bound, node }) = heap.pop() {
            let cutoff = best.map_or(max_cap, |(best_d, _, _, _, _)| best_d.min(max_cap));
            if lower_bound > cutoff {
                break;
            }
            match node {
                RTreeNode::Leaf(leaf) => {
                    let line = &self.lines[leaf.line_idx];
                    let seg = &line.segments[leaf.seg_idx];
                    let (dist, snap_pt, local_t) = snap_point_to_segment(pt, seg, crs);
                    if dist <= max_cap {
                        let is_better = match best {
                            None => true,
                            Some((best_d, best_line_idx, best_seg_idx, _, _)) => {
                                let ord = cmp_nearest_candidate(
                                    dist,
                                    &line.id,
                                    line.row_idx as usize,
                                    best_d,
                                    &self.lines[best_line_idx].id,
                                    self.lines[best_line_idx].row_idx as usize,
                                )
                                .then_with(|| leaf.seg_idx.cmp(&best_seg_idx));
                                ord == Ordering::Less
                            }
                        };
                        if is_better {
                            best = Some((dist, leaf.line_idx, leaf.seg_idx, snap_pt.0, local_t));
                        }
                    }
                }
                RTreeNode::Parent(parent) => {
                    for child in parent.children() {
                        let lb = aabb_distance_lower_bound(qx, qy, &child.envelope(), crs);
                        let cutoff =
                            best.map_or(max_cap, |(best_d, _, _, _, _)| best_d.min(max_cap));
                        if lb <= cutoff {
                            heap.push(LineHeapItem {
                                lower_bound: lb,
                                node: child,
                            });
                        }
                    }
                }
            }
        }

        best.map(|(dist, line_idx, seg_idx, snap_coord, local_t)| {
            let line = &self.lines[line_idx];
            let fraction = compute_line_fraction(line, seg_idx, local_t, crs);
            LineSnapMatch {
                id: line.id.as_str(),
                edge_idx: line.row_idx,
                distance_m: dist,
                snap_x: snap_coord.x,
                snap_y: snap_coord.y,
                fraction,
            }
        })
    }

    /// Parallel batch `nearest` lookup over `(xs, ys)`.
    pub fn nearest_batch(
        &self,
        xs: &[f64],
        ys: &[f64],
        validity: Option<&[u8]>,
        max_distance_meters: Option<f64>,
        crs: CrsMode,
    ) -> Result<NearestLinesResult, String> {
        if xs.len() != ys.len() {
            return Err(format!(
                "x length ({}) != y length ({})",
                xs.len(),
                ys.len()
            ));
        }
        if let Some(max_d) = max_distance_meters
            && (!max_d.is_finite() || max_d < 0.0)
        {
            return Err(format!(
                "maxDistanceMeters must be finite and >= 0 (got {max_d})"
            ));
        }
        if crs == CrsMode::Geographic {
            crate::length::validate_geographic_coords_batch(xs, ys, validity)?;
        }

        type SnapTuple = (
            Option<String>,
            Option<u32>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
        );

        let rows: Vec<SnapTuple> = par::map_indices(xs.len(), |i| {
            if validity.is_some_and(|v| v[i] == 0) {
                return (None, None, None, None, None, None);
            }
            match self.nearest_one(xs[i], ys[i], max_distance_meters, crs) {
                Some(m) => (
                    Some(m.id.to_string()),
                    Some(m.edge_idx),
                    Some(m.distance_m),
                    Some(m.snap_x),
                    Some(m.snap_y),
                    Some(m.fraction),
                ),
                None => (None, None, None, None, None, None),
            }
        });

        let n = xs.len();
        let mut ids = Vec::with_capacity(n);
        let mut edge_indices = Vec::with_capacity(n);
        let mut distances = Vec::with_capacity(n);
        let mut snap_xs = Vec::with_capacity(n);
        let mut snap_ys = Vec::with_capacity(n);
        let mut fractions = Vec::with_capacity(n);

        for (id, edge_idx, dist, sx, sy, frac) in rows {
            ids.push(id);
            edge_indices.push(edge_idx);
            distances.push(dist);
            snap_xs.push(sx);
            snap_ys.push(sy);
            fractions.push(frac);
        }

        Ok(NearestLinesResult {
            ids,
            edge_indices,
            distances,
            snap_xs,
            snap_ys,
            fractions,
        })
    }

    /// Parallel batch `within_tolerance` lookup returning all line features within `radius_meters`
    /// of each query point, deduplicated to the closest segment per `(query_idx, line)`.
    pub fn within_tolerance(
        &self,
        xs: &[f64],
        ys: &[f64],
        validity: Option<&[u8]>,
        radius_meters: f64,
        crs: CrsMode,
    ) -> Result<WithinToleranceLinesResult, String> {
        if xs.len() != ys.len() {
            return Err(format!(
                "x length ({}) != y length ({})",
                xs.len(),
                ys.len()
            ));
        }
        if !radius_meters.is_finite() || radius_meters < 0.0 {
            return Err(format!(
                "radiusMeters must be finite and >= 0 (got {radius_meters})"
            ));
        }
        if crs == CrsMode::Geographic {
            crate::length::validate_geographic_coords_batch(xs, ys, validity)?;
        }

        // Per-query deduplicated hits: (line_idx, seg_idx, dist, snap_x, snap_y, local_t)
        type RawLineHit = (usize, usize, f64, f64, f64, f64);
        let per_query: Vec<Vec<RawLineHit>> = par::map_indices(xs.len(), |i| {
            if self.lines.is_empty() || validity.is_some_and(|v| v[i] == 0) {
                return Vec::new();
            }
            let qx = xs[i];
            let qy = ys[i];
            if !qx.is_finite() || !qy.is_finite() {
                return Vec::new();
            }
            let pt = Point::new(qx, qy);
            let envs = search_envelopes(qx, qy, radius_meters, crs);
            let mut buf = [AABB::from_point([0.0, 0.0]); 2];

            let mut raw_hits: Vec<RawLineHit> = Vec::new();
            for env in envs.as_slice(&mut buf) {
                let _ = self.tree.locate_in_envelope_intersecting_int(*env, |leaf| {
                    let line = &self.lines[leaf.line_idx];
                    let seg = &line.segments[leaf.seg_idx];
                    let (dist, snap_pt, local_t) = snap_point_to_segment(pt, seg, crs);
                    if dist <= radius_meters {
                        raw_hits.push((
                            leaf.line_idx,
                            leaf.seg_idx,
                            dist,
                            snap_pt.x(),
                            snap_pt.y(),
                            local_t,
                        ));
                    }
                    ControlFlow::<()>::Continue(())
                });
            }

            if raw_hits.is_empty() {
                return Vec::new();
            }

            // Group by line_idx and keep only the closest segment per line.
            raw_hits.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| a.2.total_cmp(&b.2))
                    .then_with(|| a.1.cmp(&b.1))
            });
            raw_hits.dedup_by_key(|h| h.0);

            // Sort deterministically by (distance, id, row_idx).
            raw_hits.sort_by(|a, b| {
                cmp_nearest_candidate(
                    a.2,
                    &self.lines[a.0].id,
                    self.lines[a.0].row_idx as usize,
                    b.2,
                    &self.lines[b.0].id,
                    self.lines[b.0].row_idx as usize,
                )
            });
            raw_hits
        });

        let total: usize = per_query.iter().map(Vec::len).sum();
        let mut query_indices = Vec::with_capacity(total);
        let mut line_ids = Vec::with_capacity(total);
        let mut edge_indices = Vec::with_capacity(total);
        let mut distances = Vec::with_capacity(total);
        let mut snap_xs = Vec::with_capacity(total);
        let mut snap_ys = Vec::with_capacity(total);
        let mut fractions = Vec::with_capacity(total);

        for (qi, hits) in per_query.into_iter().enumerate() {
            let qi_u32 = qi as u32;
            for (line_idx, seg_idx, dist, sx, sy, local_t) in hits {
                let line = &self.lines[line_idx];
                let frac = compute_line_fraction(line, seg_idx, local_t, crs);
                query_indices.push(qi_u32);
                line_ids.push(line.id.clone());
                edge_indices.push(line.row_idx);
                distances.push(dist);
                snap_xs.push(sx);
                snap_ys.push(sy);
                fractions.push(frac);
            }
        }

        Ok(WithinToleranceLinesResult {
            query_indices,
            line_ids,
            edge_indices,
            distances,
            snap_xs,
            snap_ys,
            fractions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wkb_io::encode_wkb;
    use geo::MultiLineString;

    #[test]
    fn projected_snapping_computes_exact_multipart_fraction_and_handles_zero_length_lines() {
        // Multipart line: part 0 length 10 [(0,0)->(10,0)], part 1 length 10 [(20,0)->(30,0)] -> total length 20
        let mls = MultiLineString::new(vec![
            LineString::from(vec![(0.0, 0.0), (10.0, 0.0)]),
            LineString::from(vec![(20.0, 0.0), (30.0, 0.0)]),
        ]);
        let degenerate = LineString::from(vec![(100.0, 100.0), (100.0, 100.0)]);

        let w1 = encode_wkb(&Geometry::MultiLineString(mls));
        let w2 = encode_wkb(&Geometry::LineString(degenerate));

        // Put a None at row 0 so row_idx preservation is tested (L_MULTI -> edge_idx 1, L_ZERO -> edge_idx 2)
        let idx = LineIndex::from_wkb(
            vec!["NULL_ROW".into(), "L_MULTI".into(), "L_ZERO".into()],
            &[None, Some(w1.as_slice()), Some(w2.as_slice())],
        )
        .unwrap();
        assert_eq!(idx.len(), 2);

        // Snap (25, 3) onto second part midpoint -> dist=3, snap=(25,0), fraction = (10 + 5) / 20 = 0.75
        let m = idx
            .nearest_one(25.0, 3.0, Some(10.0), CrsMode::Projected)
            .unwrap();
        assert_eq!(m.id, "L_MULTI");
        assert_eq!(m.edge_idx, 1);
        assert!((m.distance_m - 3.0).abs() < 1e-9);
        assert!((m.snap_x - 25.0).abs() < 1e-9);
        assert!((m.snap_y - 0.0).abs() < 1e-9);
        assert!((m.fraction - 0.75).abs() < 1e-9);

        // Snap (103, 104) onto degenerate zero-length line -> dist=5, fraction=0.0
        let mz = idx
            .nearest_one(103.0, 104.0, None, CrsMode::Projected)
            .unwrap();
        assert_eq!(mz.id, "L_ZERO");
        assert_eq!(mz.edge_idx, 2);
        assert!((mz.distance_m - 5.0).abs() < 1e-9);
        assert!((mz.fraction - 0.0).abs() < 1e-9);
    }

    #[test]
    fn geographic_snapping_and_within_tolerance_deduplicates_multi_segment_lines() {
        // Two-segment road at Wellington (-41.3°S)
        let road = LineString::from(vec![(174.75, -41.30), (174.76, -41.30), (174.77, -41.30)]);
        let w = encode_wkb(&Geometry::LineString(road));
        let idx = LineIndex::from_wkb(vec!["R1".into()], &[Some(w.as_slice())]).unwrap();

        // Point slightly north of the middle vertex (174.76, -41.299): both segments are within 500m,
        // but within_tolerance must deduplicate to a single hit for R1 at fraction ~0.5.
        let wt = idx
            .within_tolerance(&[174.76], &[-41.299], None, 500.0, CrsMode::Geographic)
            .unwrap();
        assert_eq!(wt.line_ids, vec!["R1"]);
        assert_eq!(wt.edge_indices, vec![0]);
        assert!(wt.distances[0] > 90.0 && wt.distances[0] < 130.0);
        assert!((wt.fractions[0] - 0.5).abs() < 1e-3);
    }
}
