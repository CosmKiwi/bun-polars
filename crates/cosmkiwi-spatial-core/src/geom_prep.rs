//! Parallel pure-Rust WKB geometry preparation primitives:
//! - `geometry_bounds_wkb`: bounding boxes (`min_x`, `min_y`, `max_x`, `max_y`)
//! - `simplify_wkb` / `simplify_single_wkb`: RDP & Visvalingam-Whyatt simplification
//! - `polygon_centroids_wkb` / `polygon_centroid_single_wkb`: area-weighted centroids & guaranteed interior points
//!
//! Compiles cleanly to both native (`parallel` / `rayon`) and single-threaded `wasm32`.

use geo::{
    BoundingRect, Centroid, Geometry, InteriorPoint, MultiLineString, MultiPolygon, Point,
    Simplify, SimplifyVw, SimplifyVwPreserve,
};

use crate::par;
use crate::wkb_io::{encode_wkb, parse_wkb};

/// Contiguous bounding-box output for a column of WKB geometries.
#[derive(Debug, Clone)]
pub struct GeometryBoundsBatch {
    pub min_x: Vec<f64>,
    pub min_y: Vec<f64>,
    pub max_x: Vec<f64>,
    pub max_y: Vec<f64>,
    /// `1` if geometry was present and had a finite bounding box; `0` if null or empty.
    pub validity: Vec<u8>,
}

/// Computes `[min_x, min_y, max_x, max_y]` for a single WKB geometry (`None` if empty).
pub fn geometry_bounds_single_wkb(bytes: &[u8]) -> Result<Option<[f64; 4]>, String> {
    let geom = parse_wkb(bytes)?;
    let Some(rect) = geom.bounding_rect() else {
        return Ok(None);
    };
    let min = rect.min();
    let max = rect.max();
    if !min.x.is_finite() || !min.y.is_finite() || !max.x.is_finite() || !max.y.is_finite() {
        return Ok(None);
    }
    Ok(Some([min.x, min.y, max.x, max.y]))
}

/// Parallel WKB pass computing contiguous `(min_x, min_y, max_x, max_y)` arrays.
pub fn geometry_bounds_wkb(wkbs: &[Option<&[u8]>]) -> Result<GeometryBoundsBatch, String> {
    let per_row: Vec<Result<Option<[f64; 4]>, String>> = par::map_slice(wkbs, |opt| match opt {
        Some(bytes) => geometry_bounds_single_wkb(bytes),
        None => Ok(None),
    });

    let n = per_row.len();
    let mut min_x = Vec::with_capacity(n);
    let mut min_y = Vec::with_capacity(n);
    let mut max_x = Vec::with_capacity(n);
    let mut max_y = Vec::with_capacity(n);
    let mut validity = Vec::with_capacity(n);

    for res in per_row {
        match res? {
            Some([x0, y0, x1, y1]) => {
                min_x.push(x0);
                min_y.push(y0);
                max_x.push(x1);
                max_y.push(y1);
                validity.push(1);
            }
            None => {
                min_x.push(f64::NAN);
                min_y.push(f64::NAN);
                max_x.push(f64::NAN);
                max_y.push(f64::NAN);
                validity.push(0);
            }
        }
    }

    Ok(GeometryBoundsBatch {
        min_x,
        min_y,
        max_x,
        max_y,
        validity,
    })
}

fn geoparquet_geometry_type_name(geom: &Geometry<f64>) -> Option<&'static str> {
    match geom {
        Geometry::Point(_) => Some("Point"),
        Geometry::LineString(_) => Some("LineString"),
        Geometry::Polygon(_) => Some("Polygon"),
        Geometry::MultiPoint(_) => Some("MultiPoint"),
        Geometry::MultiLineString(_) => Some("MultiLineString"),
        Geometry::MultiPolygon(_) => Some("MultiPolygon"),
        Geometry::GeometryCollection(_) => Some("GeometryCollection"),
        _ => None,
    }
}

/// Single-pass parallel WKB scan computing the overall `[min_x, min_y, max_x, max_y]` bbox
/// and sorted unique GeoParquet 1.1.0 `geometry_types` for a WKB column.
pub fn wkb_column_geoparquet_summary(
    wkbs: &[Option<&[u8]>],
) -> Result<(Option<[f64; 4]>, Vec<String>), String> {
    type RowSummary = (Option<[f64; 4]>, Option<&'static str>);
    let per_row: Vec<Result<RowSummary, String>> = par::map_slice(wkbs, |opt| match opt {
        Some(bytes) => {
            let geom = parse_wkb(bytes)?;
            let gtype = geoparquet_geometry_type_name(&geom);
            let bbox = geom.bounding_rect().and_then(|rect| {
                let min = rect.min();
                let max = rect.max();
                if min.x.is_finite() && min.y.is_finite() && max.x.is_finite() && max.y.is_finite()
                {
                    Some([min.x, min.y, max.x, max.y])
                } else {
                    None
                }
            });
            Ok((bbox, gtype))
        }
        None => Ok((None, None)),
    });

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut has_bbox = false;
    let mut types = std::collections::BTreeSet::<&'static str>::new();

    for res in per_row {
        let (bbox, gtype) = res?;
        if let Some([x0, y0, x1, y1]) = bbox {
            min_x = min_x.min(x0);
            min_y = min_y.min(y0);
            max_x = max_x.max(x1);
            max_y = max_y.max(y1);
            has_bbox = true;
        }
        if let Some(t) = gtype {
            types.insert(t);
        }
    }

    let overall_bbox = if has_bbox {
        Some([min_x, min_y, max_x, max_y])
    } else {
        None
    };
    let geom_types = types.into_iter().map(str::to_string).collect();
    Ok((overall_bbox, geom_types))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SimplifyAlgorithm {
    #[default]
    Rdp,
    Vw,
}

impl SimplifyAlgorithm {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "rdp" => Ok(Self::Rdp),
            "vw" => Ok(Self::Vw),
            other => Err(format!(
                "unsupported simplify algorithm '{other}' (expected 'rdp' or 'vw')"
            )),
        }
    }
}

fn simplify_geom(
    geom: Geometry<f64>,
    tolerance: f64,
    algorithm: SimplifyAlgorithm,
    preserve_topology: bool,
) -> Geometry<f64> {
    if tolerance == 0.0 {
        return geom;
    }
    match geom {
        Geometry::LineString(ls) => {
            let out = if preserve_topology {
                ls.simplify_vw_preserve(tolerance)
            } else {
                match algorithm {
                    SimplifyAlgorithm::Rdp => ls.simplify(tolerance),
                    SimplifyAlgorithm::Vw => ls.simplify_vw(tolerance),
                }
            };
            Geometry::LineString(out)
        }
        Geometry::MultiLineString(mls) => {
            let lines = mls
                .0
                .into_iter()
                .map(|ls| {
                    if preserve_topology {
                        ls.simplify_vw_preserve(tolerance)
                    } else {
                        match algorithm {
                            SimplifyAlgorithm::Rdp => ls.simplify(tolerance),
                            SimplifyAlgorithm::Vw => ls.simplify_vw(tolerance),
                        }
                    }
                })
                .collect();
            Geometry::MultiLineString(MultiLineString::new(lines))
        }
        Geometry::Polygon(poly) => {
            let out = if preserve_topology {
                poly.simplify_vw_preserve(tolerance)
            } else {
                match algorithm {
                    SimplifyAlgorithm::Rdp => poly.simplify(tolerance),
                    SimplifyAlgorithm::Vw => poly.simplify_vw(tolerance),
                }
            };
            Geometry::Polygon(out)
        }
        Geometry::MultiPolygon(mp) => {
            let polys =
                mp.0.into_iter()
                    .map(|poly| {
                        if preserve_topology {
                            poly.simplify_vw_preserve(tolerance)
                        } else {
                            match algorithm {
                                SimplifyAlgorithm::Rdp => poly.simplify(tolerance),
                                SimplifyAlgorithm::Vw => poly.simplify_vw(tolerance),
                            }
                        }
                    })
                    .collect();
            Geometry::MultiPolygon(MultiPolygon::new(polys))
        }
        other => other,
    }
}

/// Simplifies a single WKB geometry in its native coordinate units (degrees for EPSG:4326,
/// meters for projected CRS).
pub fn simplify_single_wkb(
    bytes: &[u8],
    tolerance: f64,
    algorithm: SimplifyAlgorithm,
    preserve_topology: bool,
) -> Result<Vec<u8>, String> {
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err(format!(
            "simplify tolerance must be finite and >= 0, got {tolerance}"
        ));
    }
    let geom = parse_wkb(bytes)?;
    let simplified = simplify_geom(geom, tolerance, algorithm, preserve_topology);
    Ok(encode_wkb(&simplified))
}

/// Parallel WKB simplification pass.
pub fn simplify_wkb(
    wkbs: &[Option<&[u8]>],
    tolerance: f64,
    algorithm: SimplifyAlgorithm,
    preserve_topology: bool,
) -> Result<Vec<Option<Vec<u8>>>, String> {
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err(format!(
            "simplify tolerance must be finite and >= 0, got {tolerance}"
        ));
    }
    let per_row: Vec<Result<Option<Vec<u8>>, String>> = par::map_slice(wkbs, |opt| match opt {
        Some(bytes) => {
            simplify_single_wkb(bytes, tolerance, algorithm, preserve_topology).map(Some)
        }
        None => Ok(None),
    });
    per_row.into_iter().collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CentroidMode {
    #[default]
    Centroid,
    InteriorPoint,
}

impl CentroidMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "centroid" => Ok(Self::Centroid),
            "interior_point" | "interiorpoint" => Ok(Self::InteriorPoint),
            other => Err(format!(
                "unsupported centroid mode '{other}' (expected 'centroid' or 'interior_point')"
            )),
        }
    }
}

/// Contiguous `(x, y)` centroid/interior-point output for a column of WKB geometries.
#[derive(Debug, Clone)]
pub struct CentroidsBatch {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub validity: Vec<u8>,
}

fn geom_centroid_point(geom: &Geometry<f64>, mode: CentroidMode) -> Option<Point<f64>> {
    match mode {
        CentroidMode::Centroid => geom.centroid(),
        CentroidMode::InteriorPoint => geom.interior_point(),
    }
}

/// Computes the centroid (area-weighted for `MultiPolygon`) or guaranteed interior point
/// of a single WKB geometry (`None` for empty/degenerate geometries).
pub fn polygon_centroid_single_wkb(
    bytes: &[u8],
    mode: CentroidMode,
) -> Result<Option<[f64; 2]>, String> {
    let geom = parse_wkb(bytes)?;
    let Some(pt) = geom_centroid_point(&geom, mode) else {
        return Ok(None);
    };
    if !pt.x().is_finite() || !pt.y().is_finite() {
        return Ok(None);
    }
    Ok(Some([pt.x(), pt.y()]))
}

/// Parallel WKB pass computing contiguous `(x, y)` centroid or interior-point arrays.
pub fn polygon_centroids_wkb(
    wkbs: &[Option<&[u8]>],
    mode: CentroidMode,
) -> Result<CentroidsBatch, String> {
    let per_row: Vec<Result<Option<[f64; 2]>, String>> = par::map_slice(wkbs, |opt| match opt {
        Some(bytes) => polygon_centroid_single_wkb(bytes, mode),
        None => Ok(None),
    });

    let n = per_row.len();
    let mut x = Vec::with_capacity(n);
    let mut y = Vec::with_capacity(n);
    let mut validity = Vec::with_capacity(n);

    for res in per_row {
        match res? {
            Some([px, py]) => {
                x.push(px);
                y.push(py);
                validity.push(1);
            }
            None => {
                x.push(f64::NAN);
                y.push(f64::NAN);
                validity.push(0);
            }
        }
    }

    Ok(CentroidsBatch { x, y, validity })
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{Contains, LineString, Polygon, polygon};

    #[test]
    fn geometry_bounds_handles_polygons_points_and_nulls() {
        let poly = polygon![(x: 1.0, y: 2.0), (x: 5.0, y: 2.0), (x: 5.0, y: 8.0), (x: 1.0, y: 8.0), (x: 1.0, y: 2.0)];
        let w_poly = encode_wkb(&Geometry::Polygon(poly));
        let w_pt = encode_wkb(&Geometry::Point(Point::new(-41.2, 174.7)));

        let batch =
            geometry_bounds_wkb(&[Some(w_poly.as_slice()), None, Some(w_pt.as_slice())]).unwrap();
        assert_eq!(batch.validity, vec![1, 0, 1]);
        assert_eq!(batch.min_x[0], 1.0);
        assert_eq!(batch.min_y[0], 2.0);
        assert_eq!(batch.max_x[0], 5.0);
        assert_eq!(batch.max_y[0], 8.0);
        assert!(batch.min_x[1].is_nan());
        assert_eq!(batch.min_x[2], -41.2);
        assert_eq!(batch.max_y[2], 174.7);
    }

    #[test]
    fn simplify_reduces_collinear_vertices_for_rdp_and_vw() {
        let ls = LineString::from(vec![
            (0.0, 0.0),
            (5.0, 0.01),
            (10.0, 0.0),
            (15.0, -0.01),
            (20.0, 0.0),
        ]);
        let wkb = encode_wkb(&Geometry::LineString(ls));

        for (alg, preserve) in [
            (SimplifyAlgorithm::Rdp, false),
            (SimplifyAlgorithm::Vw, false),
            (SimplifyAlgorithm::Vw, true),
        ] {
            let out = simplify_single_wkb(&wkb, 0.5, alg, preserve).unwrap();
            let parsed = parse_wkb(&out).unwrap();
            match parsed {
                Geometry::LineString(res) => assert_eq!(res.0.len(), 2),
                other => panic!("expected LineString, got {other:?}"),
            }
        }
    }

    #[test]
    fn interior_point_lies_inside_concave_c_shaped_polygon() {
        // C-shaped polygon whose geometric centroid lies outside in the hollow bay
        let c_poly: Polygon<f64> = polygon![
            (x: 0.0, y: 0.0),
            (x: 10.0, y: 0.0),
            (x: 10.0, y: 2.0),
            (x: 2.0, y: 2.0),
            (x: 2.0, y: 8.0),
            (x: 10.0, y: 8.0),
            (x: 10.0, y: 10.0),
            (x: 0.0, y: 10.0),
            (x: 0.0, y: 0.0),
        ];
        let wkb = encode_wkb(&Geometry::Polygon(c_poly.clone()));

        let cent = polygon_centroid_single_wkb(&wkb, CentroidMode::Centroid)
            .unwrap()
            .unwrap();
        let interior = polygon_centroid_single_wkb(&wkb, CentroidMode::InteriorPoint)
            .unwrap()
            .unwrap();

        assert!(!c_poly.contains(&Point::new(cent[0], cent[1])));
        assert!(c_poly.contains(&Point::new(interior[0], interior[1])));
    }
}
