//! Geodesic (`Haversine`, EPSG:4326) and planar (`Euclidean`, EPSG:2193 / projected)
//! line length calculations over WKB geometries and flat coordinate slices.

use geo::{Coord, Euclidean, Geometry, Haversine, Length, LineString};

use crate::par;
use crate::wkb_io::parse_wkb;

/// Coordinate reference system mode controlling distance/length metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CrsMode {
    /// Geographic longitude/latitude in degrees (EPSG:4326) -> Haversine meters.
    #[default]
    Geographic,
    /// Projected planar coordinates in meters (e.g., EPSG:2193 NZTM2000) -> Euclidean meters.
    Projected,
}

impl CrsMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "geographic" | "wgs84" | "epsg:4326" | "haversine" => Ok(Self::Geographic),
            "projected" | "nztm" | "epsg:2193" | "euclidean" => Ok(Self::Projected),
            other => Err(format!(
                "unsupported crsMode '{other}' (expected 'geographic' or 'projected')"
            )),
        }
    }
}

/// Computes the length of a `LineString` in meters according to `crs`.
#[inline]
pub fn linestring_length(line: &LineString<f64>, crs: CrsMode) -> f64 {
    match crs {
        CrsMode::Geographic => line.length::<Haversine>(),
        CrsMode::Projected => line.length::<Euclidean>(),
    }
}

/// Computes total linear length of a `Geometry` (`LineString`, `MultiLineString`, or `GeometryCollection`).
pub fn geometry_length(geom: &Geometry<f64>, crs: CrsMode) -> f64 {
    match geom {
        Geometry::LineString(ls) => linestring_length(ls, crs),
        Geometry::MultiLineString(mls) => mls.0.iter().map(|ls| linestring_length(ls, crs)).sum(),
        Geometry::GeometryCollection(gc) => gc.0.iter().map(|g| geometry_length(g, crs)).sum(),
        _ => 0.0,
    }
}

/// Computes linear length from flat interleaved `[x0, y0, x1, y1, ...]` coordinates.
pub fn coords_length(flat_xy: &[f64], crs: CrsMode) -> f64 {
    if flat_xy.len() < 4 {
        return 0.0;
    }
    let coords: Vec<Coord<f64>> = flat_xy
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[x, y]| Coord { x, y })
        .collect();
    linestring_length(&LineString::new(coords), crs)
}

/// Computes lengths in parallel across a slice of optional WKB geometries.
pub fn batch_geometry_length_wkb(
    wkbs: &[Option<&[u8]>],
    crs: CrsMode,
) -> Result<Vec<Option<f64>>, String> {
    let results = par::map_slice(wkbs, |opt| match opt {
        None => Ok(None),
        Some(bytes) => {
            let geom = parse_wkb(bytes)?;
            Ok(Some(geometry_length(&geom, crs)))
        }
    });
    results.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wkb_io::encode_wkb;

    #[test]
    fn projected_and_geographic_lengths() {
        let planar = LineString::from(vec![(0.0, 0.0), (3.0, 4.0)]);
        assert!((linestring_length(&planar, CrsMode::Projected) - 5.0).abs() < 1e-9);

        // 1 degree along the equator is ~111,195m under Haversine
        let eq = LineString::from(vec![(0.0, 0.0), (1.0, 0.0)]);
        let meters = linestring_length(&eq, CrsMode::Geographic);
        assert!(meters > 111_000.0 && meters < 111_400.0);

        let wkb = encode_wkb(&Geometry::LineString(planar));
        let batch =
            batch_geometry_length_wkb(&[Some(wkb.as_slice()), None], CrsMode::Projected).unwrap();
        assert_eq!(batch.len(), 2);
        assert!((batch[0].unwrap() - 5.0).abs() < 1e-9);
        assert!(batch[1].is_none());
    }
}
