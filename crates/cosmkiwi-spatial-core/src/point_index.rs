//! R-Tree point proximity index (`rstar`) supporting exact `Projected` (Euclidean)
//! and `Geographic` (Haversine) nearest-neighbor and radius (`within_tolerance`) queries.
//!
//! Uses `proximity::aabb_distance_lower_bound` for branch-and-bound R-Tree traversal in
//! `CrsMode::Geographic` and `proximity::search_envelopes` for radius-bounded queries,
//! ensuring zero false pruning at high latitudes, poles, or across the ±180° antimeridian.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ops::ControlFlow;

use geo::{Geometry, Point};
use rstar::{AABB, PointDistance, RTree, RTreeNode, RTreeObject};

use crate::length::CrsMode;
use crate::par;
use crate::proximity::{
    aabb_distance_lower_bound, cmp_nearest_candidate, point_distance, search_envelopes,
};
use crate::wkb_io::parse_wkb;

#[derive(Clone, Debug)]
struct PointLeaf {
    idx: usize,
    coord: [f64; 2],
}

impl RTreeObject for PointLeaf {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        AABB::from_point(self.coord)
    }
}

impl PointDistance for PointLeaf {
    fn distance_2(&self, point: &[f64; 2]) -> f64 {
        let dx = self.coord[0] - point[0];
        let dy = self.coord[1] - point[1];
        dx * dx + dy * dy
    }
}

struct IndexedPoint {
    id: String,
    x: f64,
    y: f64,
}

/// Result of a batch `nearest` query over `N` query points.
#[derive(Debug, Clone, PartialEq)]
pub struct NearestPointsResult {
    /// Matched target point ID per query row (`None` if no match within `max_distance_meters` or invalid query).
    pub ids: Vec<Option<String>>,
    /// Exact distance in meters (or projected units) per query row (`None` on no-match).
    pub distances: Vec<Option<f64>>,
}

/// Result of a batch `within_tolerance` query (many-to-many CSR pair table).
#[derive(Debug, Clone, PartialEq)]
pub struct WithinToleranceResult {
    /// 0-based query row index for each matched pair.
    pub query_indices: Vec<u32>,
    /// Matched target point ID.
    pub target_ids: Vec<String>,
    /// Exact distance in meters (or projected units).
    pub distances: Vec<f64>,
}

/// Priority queue entry for branch-and-bound R-Tree search (min-heap on `lower_bound`).
struct HeapItem<'a> {
    lower_bound: f64,
    node: &'a RTreeNode<PointLeaf>,
}

impl PartialEq for HeapItem<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.lower_bound.to_bits() == other.lower_bound.to_bits()
    }
}

impl Eq for HeapItem<'_> {}

impl PartialOrd for HeapItem<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeapItem<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reverse ordering so `BinaryHeap` pops the smallest lower bound first.
        other.lower_bound.total_cmp(&self.lower_bound)
    }
}

/// R-Tree proximity index over 2D points (projected or geographic lon/lat).
pub struct PointIndex {
    tree: RTree<PointLeaf>,
    points: Vec<IndexedPoint>,
}

fn bulk_load_points(leaves: Vec<PointLeaf>) -> RTree<PointLeaf> {
    RTree::bulk_load(leaves)
}

impl PointIndex {
    /// Builds a `PointIndex` from parallel slices of IDs and `(x, y)` coordinates.
    /// Null (via `validity`) or non-finite coordinates are skipped cleanly.
    pub fn from_coords(
        ids: Vec<String>,
        xs: &[f64],
        ys: &[f64],
        validity: Option<&[u8]>,
    ) -> Result<Self, String> {
        if ids.len() != xs.len() || xs.len() != ys.len() {
            return Err(format!(
                "PointIndex input length mismatch: ids ({}), xs ({}), ys ({})",
                ids.len(),
                xs.len(),
                ys.len()
            ));
        }
        if let Some(v) = validity
            && v.len() != xs.len()
        {
            return Err(format!(
                "PointIndex validity length ({}) != coordinate length ({})",
                v.len(),
                xs.len()
            ));
        }

        let mut points = Vec::with_capacity(ids.len());
        let mut leaves = Vec::with_capacity(ids.len());

        for (i, id) in ids.into_iter().enumerate() {
            if validity.is_some_and(|v| v[i] == 0) {
                continue;
            }
            let x = xs[i];
            let y = ys[i];
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            let idx = points.len();
            points.push(IndexedPoint { id, x, y });
            leaves.push(PointLeaf { idx, coord: [x, y] });
        }

        let tree = bulk_load_points(leaves);
        Ok(Self { tree, points })
    }

    /// Builds a `PointIndex` from parallel slices of IDs and WKB `Point` / `MultiPoint` geometries.
    /// Null, non-point, or non-finite geometries are skipped cleanly.
    pub fn from_wkb(ids: Vec<String>, wkbs: &[Option<&[u8]>]) -> Result<Self, String> {
        if ids.len() != wkbs.len() {
            return Err(format!(
                "PointIndex id count ({}) != geometry count ({})",
                ids.len(),
                wkbs.len()
            ));
        }

        let mut points = Vec::with_capacity(ids.len());
        let mut leaves = Vec::with_capacity(ids.len());

        for (id, opt_wkb) in ids.into_iter().zip(wkbs.iter()) {
            let Some(bytes) = opt_wkb else {
                continue;
            };
            let geom = parse_wkb(bytes)?;
            match geom {
                Geometry::Point(p) => {
                    if p.x().is_finite() && p.y().is_finite() {
                        let idx = points.len();
                        points.push(IndexedPoint {
                            id,
                            x: p.x(),
                            y: p.y(),
                        });
                        leaves.push(PointLeaf {
                            idx,
                            coord: [p.x(), p.y()],
                        });
                    }
                }
                Geometry::MultiPoint(mp) => {
                    for p in mp.0 {
                        if p.x().is_finite() && p.y().is_finite() {
                            let idx = points.len();
                            points.push(IndexedPoint {
                                id: id.clone(),
                                x: p.x(),
                                y: p.y(),
                            });
                            leaves.push(PointLeaf {
                                idx,
                                coord: [p.x(), p.y()],
                            });
                        }
                    }
                }
                _ => {}
            }
        }

        let tree = bulk_load_points(leaves);
        Ok(Self { tree, points })
    }

    /// Number of indexed points.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Finds the nearest indexed point to `(qx, qy)` with deterministic tie-breaking.
    pub fn nearest_one(
        &self,
        qx: f64,
        qy: f64,
        max_distance_meters: Option<f64>,
        crs: CrsMode,
    ) -> Option<(&str, f64)> {
        if self.points.is_empty() || !qx.is_finite() || !qy.is_finite() {
            return None;
        }
        if let Some(max_d) = max_distance_meters
            && (!max_d.is_finite() || max_d < 0.0)
        {
            return None;
        }

        let q = Point::new(qx, qy);

        // Radius-bounded path: zero-allocation internal R-Tree envelope iteration.
        if let Some(max_d) = max_distance_meters {
            let envs = search_envelopes(qx, qy, max_d, crs);
            let mut buf = [AABB::from_point([0.0, 0.0]); 2];
            let mut best: Option<(f64, usize)> = None;

            for env in envs.as_slice(&mut buf) {
                let _ = self.tree.locate_in_envelope_intersecting_int(*env, |leaf| {
                    let pt = &self.points[leaf.idx];
                    let dist = point_distance(q, Point::new(pt.x, pt.y), crs);
                    if dist <= max_d {
                        let is_better = match best {
                            None => true,
                            Some((best_d, best_idx)) => {
                                cmp_nearest_candidate(
                                    dist,
                                    &pt.id,
                                    leaf.idx,
                                    best_d,
                                    &self.points[best_idx].id,
                                    best_idx,
                                ) == Ordering::Less
                            }
                        };
                        if is_better {
                            best = Some((dist, leaf.idx));
                        }
                    }
                    ControlFlow::<()>::Continue(())
                });
            }

            return best.map(|(d, idx)| (self.points[idx].id.as_str(), d));
        }

        // Unbounded Projected fast path: rstar native Euclidean nearest-neighbor iterator.
        if crs == CrsMode::Projected {
            let mut best: Option<(f64, f64, usize)> = None; // (dist_sq, dist, idx)
            for (leaf, dist_sq) in self.tree.nearest_neighbor_iter_with_distance_2([qx, qy]) {
                if let Some((best_sq, _, _)) = best
                    && dist_sq > best_sq
                {
                    break;
                }
                let dist = dist_sq.sqrt();
                let pt = &self.points[leaf.idx];
                let is_better = match best {
                    None => true,
                    Some((_, best_d, best_idx)) => {
                        cmp_nearest_candidate(
                            dist,
                            &pt.id,
                            leaf.idx,
                            best_d,
                            &self.points[best_idx].id,
                            best_idx,
                        ) == Ordering::Less
                    }
                };
                if is_better {
                    best = Some((dist_sq, dist, leaf.idx));
                }
            }
            return best.map(|(_, d, idx)| (self.points[idx].id.as_str(), d));
        }

        // Unbounded Geographic path: best-first branch-and-bound using conservative Haversine AABB lower bounds.
        let mut heap: BinaryHeap<HeapItem<'_>> = BinaryHeap::new();
        for child in self.tree.root().children() {
            let lb = aabb_distance_lower_bound(qx, qy, &child.envelope(), CrsMode::Geographic);
            heap.push(HeapItem {
                lower_bound: lb,
                node: child,
            });
        }

        let mut best: Option<(f64, usize)> = None;
        while let Some(HeapItem { lower_bound, node }) = heap.pop() {
            if let Some((best_d, _)) = best
                && lower_bound > best_d
            {
                break;
            }
            match node {
                RTreeNode::Leaf(leaf) => {
                    let pt = &self.points[leaf.idx];
                    let dist = point_distance(q, Point::new(pt.x, pt.y), CrsMode::Geographic);
                    let is_better = match best {
                        None => true,
                        Some((best_d, best_idx)) => {
                            cmp_nearest_candidate(
                                dist,
                                &pt.id,
                                leaf.idx,
                                best_d,
                                &self.points[best_idx].id,
                                best_idx,
                            ) == Ordering::Less
                        }
                    };
                    if is_better {
                        best = Some((dist, leaf.idx));
                    }
                }
                RTreeNode::Parent(parent) => {
                    for child in parent.children() {
                        let lb = aabb_distance_lower_bound(
                            qx,
                            qy,
                            &child.envelope(),
                            CrsMode::Geographic,
                        );
                        if best.is_none_or(|(best_d, _)| lb <= best_d) {
                            heap.push(HeapItem {
                                lower_bound: lb,
                                node: child,
                            });
                        }
                    }
                }
            }
        }

        best.map(|(d, idx)| (self.points[idx].id.as_str(), d))
    }

    /// Parallel batch `nearest` lookup over `(xs, ys)`.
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

    /// Parallel batch `within_tolerance` lookup returning all indexed points within `radius_meters`
    /// of each query point, sorted deterministically by `(query_idx, distance, target_id, idx)`.
    pub fn within_tolerance(
        &self,
        xs: &[f64],
        ys: &[f64],
        validity: Option<&[u8]>,
        radius_meters: f64,
        crs: CrsMode,
    ) -> Result<WithinToleranceResult, String> {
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

        let per_query: Vec<Vec<(usize, f64)>> = par::map_indices(xs.len(), |i| {
            if self.points.is_empty() || validity.is_some_and(|v| v[i] == 0) {
                return Vec::new();
            }
            let qx = xs[i];
            let qy = ys[i];
            if !qx.is_finite() || !qy.is_finite() {
                return Vec::new();
            }
            let q = Point::new(qx, qy);
            let envs = search_envelopes(qx, qy, radius_meters, crs);
            let mut buf = [AABB::from_point([0.0, 0.0]); 2];
            let env_slice = envs.as_slice(&mut buf);

            let mut hits: Vec<(usize, f64)> = Vec::new();
            for env in env_slice {
                let _ = self.tree.locate_in_envelope_intersecting_int(*env, |leaf| {
                    let pt = &self.points[leaf.idx];
                    let dist = point_distance(q, Point::new(pt.x, pt.y), crs);
                    if dist <= radius_meters {
                        hits.push((leaf.idx, dist));
                    }
                    ControlFlow::<()>::Continue(())
                });
            }

            if env_slice.len() > 1 && hits.len() > 1 {
                hits.sort_unstable_by_key(|(idx, _)| *idx);
                hits.dedup_by_key(|(idx, _)| *idx);
            }

            hits.sort_by(|&(idx_a, dist_a), &(idx_b, dist_b)| {
                cmp_nearest_candidate(
                    dist_a,
                    &self.points[idx_a].id,
                    idx_a,
                    dist_b,
                    &self.points[idx_b].id,
                    idx_b,
                )
            });
            hits
        });

        let total: usize = per_query.iter().map(Vec::len).sum();
        let mut query_indices = Vec::with_capacity(total);
        let mut target_ids = Vec::with_capacity(total);
        let mut distances = Vec::with_capacity(total);

        for (qi, hits) in per_query.into_iter().enumerate() {
            let qi_u32 = qi as u32;
            for (idx, dist) in hits {
                query_indices.push(qi_u32);
                target_ids.push(self.points[idx].id.clone());
                distances.push(dist);
            }
        }

        Ok(WithinToleranceResult {
            query_indices,
            target_ids,
            distances,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wkb_io::encode_wkb;

    #[test]
    fn projected_nearest_handles_ties_duplicates_nans_and_empty_index() {
        let empty = PointIndex::from_coords(vec![], &[], &[], None).unwrap();
        let r = empty
            .nearest_batch(&[0.0], &[0.0], None, None, CrsMode::Projected)
            .unwrap();
        assert_eq!(r.ids, vec![None]);
        assert_eq!(r.distances, vec![None]);

        // Two equidistant points at distance 5.0 -> lexicographically smaller ID ("A") must win
        let idx = PointIndex::from_coords(
            vec!["B".into(), "A".into(), "C".into(), "A_dup".into()],
            &[3.0, -3.0, 100.0, -3.0],
            &[4.0, 4.0, 100.0, 4.0],
            None,
        )
        .unwrap();

        let res = idx
            .nearest_batch(
                &[0.0, f64::NAN, 99.0],
                &[0.0, 0.0, 100.0],
                None,
                Some(10.0),
                CrsMode::Projected,
            )
            .unwrap();
        assert_eq!(res.ids, vec![Some("A".into()), None, Some("C".into())]);
        assert!((res.distances[0].unwrap() - 5.0).abs() < 1e-9);
        assert!(res.distances[1].is_none());
        assert!((res.distances[2].unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn geographic_nearest_and_within_tolerance_at_high_latitude_and_antimeridian() {
        // Points straddling the antimeridian at ~41°S and high Arctic (~78°N)
        let idx = PointIndex::from_coords(
            vec![
                "WEST_180".into(),
                "EAST_180".into(),
                "ARCTIC_A".into(),
                "ARCTIC_B".into(),
            ],
            &[-179.95, 179.95, 15.0, 15.5],
            &[-41.0, -41.0, 78.0, 78.0],
            None,
        )
        .unwrap();

        // Query at 179.98°E, -41.0°S: EAST_180 (0.03° away) is closer than WEST_180 (0.07° away across ±180°)
        let unbounded = idx
            .nearest_batch(
                &[179.98, -179.98],
                &[-41.0, -41.0],
                None,
                None,
                CrsMode::Geographic,
            )
            .unwrap();
        assert_eq!(
            unbounded.ids,
            vec![Some("EAST_180".into()), Some("WEST_180".into())]
        );

        // Both EAST_180 (~2.5 km) and WEST_180 (~5.9 km) must be returned within 10 km across ±180°
        let within = idx
            .within_tolerance(&[179.98], &[-41.0], None, 10_000.0, CrsMode::Geographic)
            .unwrap();
        assert_eq!(within.query_indices, vec![0, 0]);
        assert_eq!(within.target_ids, vec!["EAST_180", "WEST_180"]);
        assert!(within.distances[0] < within.distances[1]);

        // At 78°N, 0.5° longitude is ~11.5 km (much smaller than equatorial 55.6 km!)
        let arctic = idx
            .within_tolerance(&[15.0], &[78.0], None, 15_000.0, CrsMode::Geographic)
            .unwrap();
        assert_eq!(arctic.target_ids, vec!["ARCTIC_A", "ARCTIC_B"]);
    }

    #[test]
    fn from_wkb_indexes_points_and_multipoints() {
        let p1 = encode_wkb(&Geometry::Point(Point::new(10.0, 20.0)));
        let p2 = encode_wkb(&Geometry::Point(Point::new(30.0, 40.0)));
        let idx = PointIndex::from_wkb(
            vec!["P1".into(), "NULL".into(), "P2".into()],
            &[Some(p1.as_slice()), None, Some(p2.as_slice())],
        )
        .unwrap();
        assert_eq!(idx.len(), 2);
        let (id, dist) = idx
            .nearest_one(10.0, 21.0, None, CrsMode::Projected)
            .unwrap();
        assert_eq!(id, "P1");
        assert!((dist - 1.0).abs() < 1e-9);
    }
}
