//! R-Tree spatial index (`rstar`) with per-polygon component leaves for fast point-in-polygon
//! lookups and line-to-polygon clipping.

use std::ops::ControlFlow;

use geo::{BoundingRect, Centroid, Contains, Geometry, LineString, MultiPolygon, Point, Polygon};
use rstar::{AABB, RTree, RTreeObject};

use crate::par;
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
}
