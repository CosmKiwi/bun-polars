//! Geodesic (`Haversine`, EPSG:4326) and planar (`Euclidean`, EPSG:2193 / projected)
//! line length calculations over WKB geometries and flat coordinate slices.

use geo::{Coord, CoordsIter, Euclidean, Geometry, Haversine, Length, LineString};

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
        CrsMode::Geographic => Haversine.length(line),
        CrsMode::Projected => Euclidean.length(line),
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

/// Guardrail for `CrsMode::Geographic` coordinates: rejects `|lat| > 90°` and `|lon| > 360°`
/// with a clear hint to pass `crsMode: "projected"` for planar/metric coordinates.
///
/// Intentionally permits longitudes in `(180, 360]` (e.g., GFS `[0, 360)` weather grids).
/// This is a safety guardrail, not automatic CRS detection.
#[inline]
pub fn validate_geographic_coord(lon: f64, lat: f64) -> Result<(), String> {
    if !lon.is_finite() || !lat.is_finite() {
        return Err(format!(
            "geographic coordinate ({lon}, {lat}) must be finite"
        ));
    }
    if lat.abs() > 90.0 {
        return Err(format!(
            "geographic latitude {lat} out of bounds [-90, 90] (pass crsMode: \"projected\" for planar/metric coordinates)"
        ));
    }
    if lon.abs() > 360.0 {
        return Err(format!(
            "geographic longitude {lon} out of bounds [-360, 360] (pass crsMode: \"projected\" for planar/metric coordinates)"
        ));
    }
    Ok(())
}

/// Validates all coordinates of a `Geometry` under `CrsMode::Geographic`.
pub fn validate_geographic_geometry(geom: &Geometry<f64>) -> Result<(), String> {
    for c in geom.coords_iter() {
        validate_geographic_coord(c.x, c.y)?;
    }
    Ok(())
}

/// Validates all finite, non-null query coordinates under `CrsMode::Geographic`.
/// (`NaN` query coordinates remain allowed as no-match sentinels in proximity indexes.)
pub fn validate_geographic_coords_batch(
    xs: &[f64],
    ys: &[f64],
    validity: Option<&[u8]>,
) -> Result<(), String> {
    for i in 0..xs.len() {
        if validity.is_some_and(|v| v[i] == 0) {
            continue;
        }
        let x = xs[i];
        let y = ys[i];
        if x.is_nan() || y.is_nan() {
            continue;
        }
        validate_geographic_coord(x, y)?;
    }
    Ok(())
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
            if crs == CrsMode::Geographic {
                validate_geographic_geometry(&geom)?;
            }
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

    #[test]
    fn geographic_guardrail_rejects_projected_coords_but_allows_0_360_longitudes() {
        // GFS [0, 360) longitude (e.g. Chatham Islands 183.45°, 359.75°) must be allowed
        assert!(validate_geographic_coord(183.45, -44.0).is_ok());
        assert!(validate_geographic_coord(359.75, 45.0).is_ok());

        // Projected / NZTM coordinates must be rejected with clear hint
        let err_lat = validate_geographic_coord(1_748_000.0, 5_427_000.0).unwrap_err();
        assert!(err_lat.contains("projected"));

        let nztm_line = encode_wkb(&Geometry::LineString(LineString::from(vec![
            (1_748_000.0, 5_427_000.0),
            (1_748_100.0, 5_427_000.0),
        ])));
        assert!(
            batch_geometry_length_wkb(&[Some(nztm_line.as_slice())], CrsMode::Geographic).is_err()
        );
        assert!(
            batch_geometry_length_wkb(&[Some(nztm_line.as_slice())], CrsMode::Projected).is_ok()
        );
    }
}
