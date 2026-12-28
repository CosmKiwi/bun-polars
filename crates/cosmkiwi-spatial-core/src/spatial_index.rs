//! R-Tree spatial index (`rstar`) with per-polygon component leaves for fast point-in-polygon
//! lookups and line-to-polygon clipping.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ops::ControlFlow;

use geo::{
    BoundingRect, Centroid, Closest, Contains, Distance, Euclidean, Geometry, Haversine,
    HaversineClosestPoint, LineString, MultiPolygon, Point, Polygon,
};
use rstar::{AABB, RTree, RTreeNode, RTreeObject};

use crate::length::CrsMode;
use crate::par;
use crate::point_index::NearestPointsResult;
use crate::proximity::{aabb_distance_lower_bound, cmp_nearest_candidate};
use crate::wkb_io::parse_wkb;

/// Representative point strategy when matching non-point geometries against polygons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchStrategy {
    /// Use point directly (or centroid fallback for lines/polygons).
    #[default]
    Point,
    /// Use geometry centroid.
    Centroid,
    /// For `LineString` / `MultiLineString`, use the vertex/segment midpoint; otherwise centroid.
    Midpoint,
}

impl MatchStrategy {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "point" => Ok(Self::Point),
            "centroid" => Ok(Self::Centroid),
            "midpoint" => Ok(Self::Midpoint),
            other => Err(format!(
                "unsupported match strategy '{other}' (expected 'point', 'centroid', or 'midpoint')"
            )),
        }
    }
}

#[derive(Clone, Debug)]
struct IndexLeaf {
    idx: usize,
    part_idx: usize,
    envelope: AABB<[f64; 2]>,
}

impl RTreeObject for IndexLeaf {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

pub(crate) struct IndexedPolygon {
    pub id: String,
    pub poly: MultiPolygon<f64>,
}

struct PolyHeapItem<'a> {
    lower_bound: f64,
    node: &'a RTreeNode<IndexLeaf>,
}

impl PartialEq for PolyHeapItem<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.lower_bound.to_bits() == other.lower_bound.to_bits()
    }
}

impl Eq for PolyHeapItem<'_> {}

impl PartialOrd for PolyHeapItem<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PolyHeapItem<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        other.lower_bound.total_cmp(&self.lower_bound)
    }
}

/// Exact distance from `pt` to a single `Polygon` component (returns `0.0` if inside or on boundary;
/// for points inside an interior hole, returns the distance to the nearest hole boundary segment).
fn point_to_polygon_distance(pt: Point<f64>, poly: &Polygon<f64>, crs: CrsMode) -> f64 {
    if poly.contains(&pt) {
        return 0.0;
    }
    match crs {
        CrsMode::Projected => Euclidean.distance(&pt, poly),
        CrsMode::Geographic => {
            let mut min_dist = f64::INFINITY;
            let rings = std::iter::once(poly.exterior()).chain(poly.interiors().iter());
            for ring in rings {
                for line in ring.lines() {
                    let d = match line.haversine_closest_point(&pt) {
                        Closest::Intersection(p) | Closest::SinglePoint(p) => {
                            Haversine.distance(pt, p)
                        }
                        Closest::Indeterminate => Haversine
                            .distance(pt, line.start_point())
                            .min(Haversine.distance(pt, line.end_point())),
                    };
                    if d < min_dist {
                        min_dist = d;
                        if min_dist == 0.0 {
                            return 0.0;
                        }
                    }
                }
            }
            min_dist
        }
    }
}

/// Cached R-Tree polygon index with per-component-polygon leaves for tight AABB pruning
/// on complex coastal/administrative `MultiPolygon`s.
pub struct SpatialIndex {
    tree: RTree<IndexLeaf>,
    pub(crate) polygons: Vec<IndexedPolygon>,
}

fn geometry_to_multipolygon(geom: Geometry<f64>) -> Option<MultiPolygon<f64>> {
    match geom {
        Geometry::Polygon(p) => Some(MultiPolygon::new(vec![p])),
        Geometry::MultiPolygon(mp) => Some(mp),
        Geometry::GeometryCollection(gc) => {
            let mut polys: Vec<Polygon<f64>> = Vec::new();
            for g in gc.0 {
                match g {
                    Geometry::Polygon(p) => polys.push(p),
                    Geometry::MultiPolygon(mp) => polys.extend(mp.0),
                    _ => {}
                }
            }
            if polys.is_empty() {
                None
            } else {
                Some(MultiPolygon::new(polys))
            }
        }
        _ => None,
    }
}

fn representative_point(geom: &Geometry<f64>, strategy: MatchStrategy) -> Option<Point<f64>> {
    match (geom, strategy) {
        (Geometry::Point(p), _) => Some(*p),
        (Geometry::LineString(ls), MatchStrategy::Midpoint) => linestring_midpoint(ls),
        (Geometry::MultiLineString(mls), MatchStrategy::Midpoint) => {
            mls.0.first().and_then(linestring_midpoint)
        }
        _ => geom.centroid(),
    }
}

fn linestring_midpoint(ls: &LineString<f64>) -> Option<Point<f64>> {
    let n = ls.0.len();
    if n == 0 {
        return None;
    }
    if n == 1 {
        return Some(Point::from(ls.0[0]));
    }
    let mid_idx = n / 2;
    if n % 2 == 1 {
        Some(Point::from(ls.0[mid_idx]))
    } else {
        let a = ls.0[mid_idx - 1];
        let b = ls.0[mid_idx];
        Some(Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5))
    }
}

impl SpatialIndex {
    /// Builds a `SpatialIndex` from parallel slices of polygon IDs and WKB bytes.
    pub fn from_wkb(ids: Vec<String>, wkbs: &[Option<&[u8]>]) -> Result<Self, String> {
        if ids.len() != wkbs.len() {
            return Err(format!(
                "SpatialIndex id count ({}) != geometry count ({})",
                ids.len(),
                wkbs.len()
            ));
        }

        let mut polygons = Vec::with_capacity(ids.len());
        let mut leaves = Vec::with_capacity(ids.len());

        for (id, opt_wkb) in ids.into_iter().zip(wkbs.iter()) {
            let Some(bytes) = opt_wkb else {
                continue;
            };
            let geom = parse_wkb(bytes)?;
            let Some(mp) = geometry_to_multipolygon(geom) else {
                continue;
            };
            let idx = polygons.len();
            let mut added_leaf = false;
            for (part_idx, part) in mp.0.iter().enumerate() {
                if let Some(rect) = part.bounding_rect() {
                    let envelope = AABB::from_corners(
                        [rect.min().x, rect.min().y],
                        [rect.max().x, rect.max().y],
                    );
                    leaves.push(IndexLeaf {
                        idx,
                        part_idx,
                        envelope,
                    });
                    added_leaf = true;
                }
            }
            if added_leaf {
                polygons.push(IndexedPolygon { id, poly: mp });
            }
        }

        let tree = RTree::bulk_load(leaves);
        Ok(Self { tree, polygons })
    }

    /// Number of indexed polygons.
    pub fn len(&self) -> usize {
        self.polygons.len()
    }

    pub fn is_empty(&self) -> bool {
        self.polygons.is_empty()
    }

    /// Returns deduplicated candidate polygon indices whose component envelopes intersect `envelope`.
    pub(crate) fn candidates_in_envelope(&self, envelope: AABB<[f64; 2]>) -> Vec<usize> {
        let mut out = Vec::new();
        let _ = self
            .tree
            .locate_in_envelope_intersecting_int(envelope, |leaf| {
                out.push(leaf.idx);
                ControlFlow::<()>::Continue(())
            });
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Finds the first polygon containing `point` using zero-allocation internal R-Tree traversal.
    pub fn lookup_point(&self, point: Point<f64>) -> Option<&str> {
        let env = AABB::from_point([point.x(), point.y()]);
        match self.tree.locate_in_envelope_intersecting_int(env, |leaf| {
            let entry = &self.polygons[leaf.idx];
            if entry.poly.0[leaf.part_idx].contains(&point) {
                ControlFlow::Break(entry.id.as_str())
            } else {
                ControlFlow::Continue(())
            }
        }) {
            ControlFlow::Break(id) => Some(id),
            ControlFlow::Continue(()) => None,
        }
    }

    /// Finds the first polygon containing `(x, y)`.
    #[inline]
    pub fn lookup_xy(&self, x: f64, y: f64) -> Option<&str> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        self.lookup_point(Point::new(x, y))
    }

    /// Parallel point-in-polygon lookup over `(xs, ys)` slices.
    pub fn query_points(
        &self,
        xs: &[f64],
        ys: &[f64],
        validity: Option<&[u8]>,
    ) -> Result<Vec<Option<String>>, String> {
        if xs.len() != ys.len() {
            return Err(format!(
                "x length ({}) != y length ({})",
                xs.len(),
                ys.len()
            ));
        }
        Ok(par::map_indices(xs.len(), |i| {
            if validity.is_some_and(|v| v[i] == 0) {
                return None;
            }
            let x = xs[i];
            let y = ys[i];
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            self.lookup_point(Point::new(x, y)).map(str::to_string)
        }))
    }

    /// Parallel polygon lookup over WKB geometries using `strategy` (`Point`, `Centroid`, `Midpoint`).
    pub fn query_geometries_wkb(
        &self,
        wkbs: &[Option<&[u8]>],
        strategy: MatchStrategy,
    ) -> Result<Vec<Option<String>>, String> {
        let results = par::map_slice(wkbs, |opt| match opt {
            None => Ok(None),
            Some(bytes) => {
                let geom = parse_wkb(bytes)?;
                let Some(pt) = representative_point(&geom, strategy) else {
                    return Ok(None);
                };
                Ok(self.lookup_point(pt).map(str::to_string))
            }
        });
        results.into_iter().collect()
    }

    /// Finds the nearest polygon to `(qx, qy)` using best-first R-Tree branch-and-bound with
    /// CRS-specific conservative AABB lower bounds and exact polygon distance verification.
    ///
    /// Points inside a polygon return distance `0.0`. Points inside an interior hole return
    /// the distance to the nearest hole ring edge (or another polygon if closer).
    pub fn nearest_one(
        &self,
        qx: f64,
        qy: f64,
        max_distance_meters: Option<f64>,
        crs: CrsMode,
    ) -> Option<(&str, f64)> {
        if self.polygons.is_empty() || !qx.is_finite() || !qy.is_finite() {
            return None;
        }
        if let Some(max_d) = max_distance_meters
            && (!max_d.is_finite() || max_d < 0.0)
        {
            return None;
        }

        let pt = Point::new(qx, qy);
        let max_cap = max_distance_meters.unwrap_or(f64::INFINITY);

        let mut heap: BinaryHeap<PolyHeapItem<'_>> = BinaryHeap::new();
        for child in self.tree.root().children() {
            let lb = aabb_distance_lower_bound(qx, qy, &child.envelope(), crs);
            if lb <= max_cap {
                heap.push(PolyHeapItem {
                    lower_bound: lb,
                    node: child,
                });
            }
        }

        let mut best: Option<(f64, usize)> = None;
        while let Some(PolyHeapItem { lower_bound, node }) = heap.pop() {
            let cutoff = best.map_or(max_cap, |(best_d, _)| best_d.min(max_cap));
            if lower_bound > cutoff {
                break;
            }
            match node {
                RTreeNode::Leaf(leaf) => {
                    let entry = &self.polygons[leaf.idx];
                    let part = &entry.poly.0[leaf.part_idx];
                    let dist = point_to_polygon_distance(pt, part, crs);
                    if dist <= max_cap {
                        let is_better = match best {
                            None => true,
                            Some((best_d, best_idx)) => {
                                cmp_nearest_candidate(
                                    dist,
                                    &entry.id,
                                    leaf.idx,
                                    best_d,
                                    &self.polygons[best_idx].id,
                                    best_idx,
                                ) == Ordering::Less
                            }
                        };
                        if is_better {
                            best = Some((dist, leaf.idx));
                        }
                    }
                }
                RTreeNode::Parent(parent) => {
                    for child in parent.children() {
                        let lb = aabb_distance_lower_bound(qx, qy, &child.envelope(), crs);
                        let cutoff = best.map_or(max_cap, |(best_d, _)| best_d.min(max_cap));
                        if lb <= cutoff {
                            heap.push(PolyHeapItem {
                                lower_bound: lb,
                                node: child,
                            });
                        }
                    }
                }
            }
        }

        best.map(|(d, idx)| (self.polygons[idx].id.as_str(), d))
    }

    /// Parallel batch nearest-polygon lookup over `(xs, ys)`.
    pub fn nearest_batch(
        &self,
        xs: &[f64],
        ys: &[f64],
        validity: Option<&[u8]>,
        max_distance_meters: Option<f64>,
        crs: CrsMode,
    ) -> Result<NearestPointsResult, String> {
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

        let pairs: Vec<(Option<String>, Option<f64>)> = par::map_indices(xs.len(), |i| {
            if validity.is_some_and(|v| v[i] == 0) {
                return (None, None);
            }
            match self.nearest_one(xs[i], ys[i], max_distance_meters, crs) {
                Some((id, dist)) => (Some(id.to_string()), Some(dist)),
                None => (None, None),
            }
        });

        let mut ids = Vec::with_capacity(xs.len());
        let mut distances = Vec::with_capacity(xs.len());
        for (id, dist) in pairs {
            ids.push(id);
            distances.push(dist);
        }
        Ok(NearestPointsResult { ids, distances })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wkb_io::encode_wkb;
    use geo::polygon;

    #[test]
    fn pip_respects_interior_holes() {
        let poly = polygon!(
            exterior: [(x: 0.0, y: 0.0), (x: 10.0, y: 0.0), (x: 10.0, y: 10.0), (x: 0.0, y: 10.0), (x: 0.0, y: 0.0)],
            interiors: [
                [(x: 3.0, y: 3.0), (x: 7.0, y: 3.0), (x: 7.0, y: 7.0), (x: 3.0, y: 7.0), (x: 3.0, y: 3.0)]
            ]
        );
        let wkb = encode_wkb(&Geometry::Polygon(poly));
        let index =
            SpatialIndex::from_wkb(vec!["P1".to_string()], &[Some(wkb.as_slice())]).unwrap();

        let matched = index
            .query_points(&[1.0, 5.0, 20.0], &[1.0, 5.0, 20.0], None)
            .unwrap();
        assert_eq!(matched, vec![Some("P1".to_string()), None, None]);
    }

    #[test]
    fn nearest_polygon_handles_interior_holes_cutoffs_and_geographic() {
        let poly_with_hole = polygon!(
            exterior: [(x: 0.0, y: 0.0), (x: 10.0, y: 0.0), (x: 10.0, y: 10.0), (x: 0.0, y: 10.0), (x: 0.0, y: 0.0)],
            interiors: [
                [(x: 3.0, y: 3.0), (x: 7.0, y: 3.0), (x: 7.0, y: 7.0), (x: 3.0, y: 7.0), (x: 3.0, y: 3.0)]
            ]
        );
        let far_poly = polygon!(
            exterior: [(x: 30.0, y: 0.0), (x: 40.0, y: 0.0), (x: 40.0, y: 10.0), (x: 30.0, y: 10.0), (x: 30.0, y: 0.0)],
            interiors: []
        );
        let w1 = encode_wkb(&Geometry::Polygon(poly_with_hole));
        let w2 = encode_wkb(&Geometry::Polygon(far_poly));
        let idx = SpatialIndex::from_wkb(
            vec!["P1".into(), "P2".into()],
            &[Some(w1.as_slice()), Some(w2.as_slice())],
        )
        .unwrap();

        // (1, 1) inside P1 -> 0.0; (5, 5) center of 3..7 hole -> 2.0 to hole edge; (25, 5) -> 5.0 to P2
        let res = idx
            .nearest_batch(
                &[1.0, 5.0, 25.0, 100.0],
                &[1.0, 5.0, 5.0, 100.0],
                None,
                Some(10.0),
                CrsMode::Projected,
            )
            .unwrap();
        assert_eq!(
            res.ids,
            vec![
                Some("P1".into()),
                Some("P1".into()),
                Some("P2".into()),
                None
            ]
        );
        assert!((res.distances[0].unwrap() - 0.0).abs() < 1e-9);
        assert!((res.distances[1].unwrap() - 2.0).abs() < 1e-9);
        assert!((res.distances[2].unwrap() - 5.0).abs() < 1e-9);
        assert!(res.distances[3].is_none());

        // Geographic polygon at Wellington (~41°S)
        let wgtn = polygon!(
            exterior: [
                (x: 174.7, y: -41.35),
                (x: 174.8, y: -41.35),
                (x: 174.8, y: -41.25),
                (x: 174.7, y: -41.25),
                (x: 174.7, y: -41.35)
            ],
            interiors: []
        );
        let ww = encode_wkb(&Geometry::Polygon(wgtn));
        let gidx = SpatialIndex::from_wkb(vec!["WGTN".into()], &[Some(ww.as_slice())]).unwrap();
        // Inside -> 0m; 0.01° east of 174.8 at -41.3°S is ~836m
        let gres = gidx
            .nearest_batch(
                &[174.75, 174.81],
                &[-41.30, -41.30],
                None,
                Some(2_000.0),
                CrsMode::Geographic,
            )
            .unwrap();
        assert_eq!(gres.ids, vec![Some("WGTN".into()), Some("WGTN".into())]);
        assert!((gres.distances[0].unwrap() - 0.0).abs() < 1e-9);
        assert!(gres.distances[1].unwrap() > 750.0 && gres.distances[1].unwrap() < 950.0);
    }
}
