//! Shared CRS-aware distance kernels, mathematically conservative R-Tree AABB lower bounds,
//! and search envelopes for `PointIndex`, `SpatialIndex::nearest`, and `LineIndex`.
//!
//! Design invariant:
//! - In `CrsMode::Projected`, R-Tree AABB lower bounds are exact Euclidean distances to the box.
//! - In `CrsMode::Geographic`, R-Tree AABB lower bounds use the minimum cosine across the AABB's
//!   latitude band (`cos(max(|lat_min|, |lat_max|))`) and shortest circular longitude separation
//!   across `[-180, 180]` so high-latitude, polar, large-extent, and antimeridian-crossing
//!   queries **never** falsely prune a true nearest candidate.

use std::cmp::Ordering;

use geo::{Distance, Euclidean, Haversine, Point};
use rstar::AABB;

use crate::length::CrsMode;

/// Mean Earth radius in meters matching `geo::Haversine` (`geo_types` / `geo 0.34`).
pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Small multiplicative safety margin on lower bounds to prevent 1-ULP IEEE-754 rounding from
/// ever making `aabb_distance_lower_bound` exceed the true Haversine/Euclidean distance.
const LOWER_BOUND_SAFETY: f64 = 1.0 - 1e-9;

/// Small multiplicative safety margin on search envelopes so boundary points at exact radius
/// are never excluded by rounding.
const ENVELOPE_SAFETY: f64 = 1.0 + 1e-6;

/// One or two R-Tree search envelopes (two when a geographic radius crosses the ±180° antimeridian).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SearchEnvelopes {
    Empty,
    One(AABB<[f64; 2]>),
    Two(AABB<[f64; 2]>, AABB<[f64; 2]>),
}

impl SearchEnvelopes {
    /// Iterates over the 0, 1, or 2 search envelopes without heap allocation.
    #[inline]
    pub fn as_slice<'a>(&'a self, buf: &'a mut [AABB<[f64; 2]>; 2]) -> &'a [AABB<[f64; 2]>] {
        match *self {
            Self::Empty => &[],
            Self::One(a) => {
                buf[0] = a;
                &buf[..1]
            }
            Self::Two(a, b) => {
                buf[0] = a;
                buf[1] = b;
                &buf[..2]
            }
        }
    }
}

/// Computes exact point-to-point distance in meters (or projected units) according to `crs`.
#[inline]
pub fn point_distance(a: Point<f64>, b: Point<f64>, crs: CrsMode) -> f64 {
    match crs {
        CrsMode::Projected => Euclidean.distance(a, b),
        CrsMode::Geographic => Haversine.distance(a, b),
    }
}

/// Shortest angular separation (in degrees, `[0, 180]`) between two longitudes on the circle.
#[inline]
fn circular_lon_diff_deg(a: f64, b: f64) -> f64 {
    let diff = (a - b).rem_euclid(360.0);
    diff.min(360.0 - diff)
}

/// Shortest angular separation (in degrees, `[0, 180]`) between query longitude `qx` and
/// interval `[min_lon, max_lon]`.
#[inline]
fn lon_interval_distance_deg(qx: f64, min_lon: f64, max_lon: f64) -> f64 {
    if max_lon - min_lon >= 360.0 {
        return 0.0;
    }
    // Normalize query into the same 360° wrap if it falls inside [min_lon, max_lon].
    if qx >= min_lon && qx <= max_lon {
        return 0.0;
    }
    let q_norm = (qx + 180.0).rem_euclid(360.0) - 180.0;
    if q_norm >= min_lon && q_norm <= max_lon {
        return 0.0;
    }
    circular_lon_diff_deg(qx, min_lon).min(circular_lon_diff_deg(qx, max_lon))
}

/// Computes a mathematically guaranteed lower bound on the distance (in meters for `Geographic`,
/// planar units for `Projected`) from query `(qx, qy)` to any geometry contained in `envelope`.
#[inline]
pub fn aabb_distance_lower_bound(qx: f64, qy: f64, envelope: &AABB<[f64; 2]>, crs: CrsMode) -> f64 {
    if !qx.is_finite() || !qy.is_finite() {
        return f64::INFINITY;
    }
    let lower = envelope.lower();
    let upper = envelope.upper();

    match crs {
        CrsMode::Projected => {
            let dx = if qx < lower[0] {
                lower[0] - qx
            } else if qx > upper[0] {
                qx - upper[0]
            } else {
                0.0
            };
            let dy = if qy < lower[1] {
                lower[1] - qy
            } else if qy > upper[1] {
                qy - upper[1]
            } else {
                0.0
            };
            if dx == 0.0 && dy == 0.0 {
                0.0
            } else {
                dx.hypot(dy) * LOWER_BOUND_SAFETY
            }
        }
        CrsMode::Geographic => {
            let min_lat = lower[1].clamp(-90.0, 90.0);
            let max_lat = upper[1].clamp(-90.0, 90.0);
            let q_lat = qy.clamp(-90.0, 90.0);

            let dlat_deg = if q_lat < min_lat {
                min_lat - q_lat
            } else if q_lat > max_lat {
                q_lat - max_lat
            } else {
                0.0
            };
            let dlon_deg = lon_interval_distance_deg(qx, lower[0], upper[0]);

            if dlat_deg == 0.0 && dlon_deg == 0.0 {
                return 0.0;
            }

            // Over all phi_p in [min_lat, max_lat]:
            //   cos(phi_p) >= cos(max(|min_lat|, |max_lat|)) >= 0
            // Because sin^2(x/2) is monotonically increasing on [0, pi], substituting
            // dlat_deg, dlon_deg, and cos_min into Haversine yields a strict lower bound
            // across all latitudes, poles, large extents, and antimeridian crossings.
            let max_abs_lat_rad = min_lat.abs().max(max_lat.abs()).to_radians();
            let cos_min = max_abs_lat_rad.cos().max(0.0);
            let cos_q = q_lat.to_radians().cos().max(0.0);

            let sin_dlat = (0.5 * dlat_deg.to_radians()).sin();
            let sin_dlon = (0.5 * dlon_deg.to_radians()).sin();
            let h = (sin_dlat * sin_dlat + cos_q * cos_min * sin_dlon * sin_dlon).min(1.0);
            let dist = 2.0 * EARTH_RADIUS_M * h.sqrt().asin();
            dist * LOWER_BOUND_SAFETY
        }
    }
}

/// Computes conservative R-Tree search envelope(s) guaranteed to cover all points within
/// `radius_meters` of `(qx, qy)`.
///
/// For `CrsMode::Geographic`, splits into two envelopes when the search disk crosses ±180°,
/// and widens longitude to `[-180, 180]` when the disk touches a pole or spans ≥ 180°.
pub fn search_envelopes(qx: f64, qy: f64, radius_meters: f64, crs: CrsMode) -> SearchEnvelopes {
    if !qx.is_finite() || !qy.is_finite() || !radius_meters.is_finite() || radius_meters < 0.0 {
        return SearchEnvelopes::Empty;
    }

    match crs {
        CrsMode::Projected => {
            let r = radius_meters * ENVELOPE_SAFETY;
            SearchEnvelopes::One(AABB::from_corners([qx - r, qy - r], [qx + r, qy + r]))
        }
        CrsMode::Geographic => {
            let q_lat = qy.clamp(-90.0, 90.0);
            let q_lon = (qx + 180.0).rem_euclid(360.0) - 180.0;
            let dlat_deg = (radius_meters / EARTH_RADIUS_M).to_degrees() * ENVELOPE_SAFETY;

            let min_lat = (q_lat - dlat_deg).max(-90.0);
            let max_lat = (q_lat + dlat_deg).min(90.0);

            // If the cap reaches either pole or exceeds half the Earth's circumference,
            // every longitude is reachable.
            if min_lat <= -89.9999
                || max_lat >= 89.9999
                || radius_meters >= std::f64::consts::PI * EARTH_RADIUS_M
            {
                return SearchEnvelopes::One(AABB::from_corners(
                    [-180.0, min_lat],
                    [180.0, max_lat],
                ));
            }

            // Use the minimum cosine in the latitude band [min_lat, max_lat] so the longitude
            // half-width is strictly >= the true spherical longitude extent.
            let max_abs_lat = min_lat.abs().max(max_lat.abs());
            let cos_min = max_abs_lat.to_radians().cos();
            if cos_min < 1e-6 {
                return SearchEnvelopes::One(AABB::from_corners(
                    [-180.0, min_lat],
                    [180.0, max_lat],
                ));
            }

            // Spherical law of sines / small-circle bound: sin(dlon) <= sin(r/R) / cos(lat).
            // Using dlat_deg / cos_min is strictly >= arcsin(sin(r/R)/cos(lat)) for small angles,
            // and for larger radii we compute exact spherical angular radius to be airtight.
            let ang_rad = (radius_meters / EARTH_RADIUS_M) * ENVELOPE_SAFETY;
            let ratio = ang_rad.sin() / cos_min;
            let dlon_deg = if ratio >= 1.0 {
                180.0
            } else {
                ratio.asin().to_degrees() * ENVELOPE_SAFETY
            };

            if dlon_deg >= 180.0 {
                return SearchEnvelopes::One(AABB::from_corners(
                    [-180.0, min_lat],
                    [180.0, max_lat],
                ));
            }

            let west = q_lon - dlon_deg;
            let east = q_lon + dlon_deg;
            if west < -180.0 {
                SearchEnvelopes::Two(
                    AABB::from_corners([-180.0, min_lat], [east, max_lat]),
                    AABB::from_corners([west + 360.0, min_lat], [180.0, max_lat]),
                )
            } else if east > 180.0 {
                SearchEnvelopes::Two(
                    AABB::from_corners([west, min_lat], [180.0, max_lat]),
                    AABB::from_corners([-180.0, min_lat], [east - 360.0, max_lat]),
                )
            } else {
                SearchEnvelopes::One(AABB::from_corners([west, min_lat], [east, max_lat]))
            }
        }
    }
}

/// Deterministic comparison for nearest-candidate selection:
/// smaller distance wins; exact ties break by lexicographically smaller ID, then smaller index.
#[inline]
pub fn cmp_nearest_candidate(
    dist_a: f64,
    id_a: &str,
    idx_a: usize,
    dist_b: f64,
    id_b: &str,
    idx_b: usize,
) -> Ordering {
    dist_a
        .total_cmp(&dist_b)
        .then_with(|| id_a.cmp(id_b))
        .then_with(|| idx_a.cmp(&idx_b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstar::Envelope;

    #[test]
    fn projected_lower_bound_is_exact_and_conservative() {
        let env = AABB::from_corners([10.0, 20.0], [30.0, 40.0]);
        // Inside box -> 0
        assert_eq!(
            aabb_distance_lower_bound(15.0, 25.0, &env, CrsMode::Projected),
            0.0
        );
        // Outside corner (7, 16) -> distance to (10, 20) is 5.0
        let lb = aabb_distance_lower_bound(7.0, 16.0, &env, CrsMode::Projected);
        assert!(lb <= 5.0 && lb > 4.999_999);
    }

    #[test]
    fn geographic_lower_bound_never_exceeds_true_haversine_at_high_latitudes_and_antimeridian() {
        // Test boxes spanning NZ/Wellington (~41°S), high Arctic (~78°N), polar (~89°N), and antimeridian
        let boxes = [
            AABB::from_corners([174.5, -41.5], [175.0, -41.0]), // Wellington
            AABB::from_corners([10.0, 75.0], [20.0, 82.0]),     // High Arctic
            AABB::from_corners([0.0, 85.0], [30.0, 90.0]),      // Polar cap
            AABB::from_corners([-179.8, -18.0], [-179.2, -17.0]), // Near antimeridian (west side)
        ];
        let queries = [
            (174.2, -41.3),
            (175.5, -40.5),
            (5.0, 78.0),
            (15.0, 70.0),
            (179.8, -17.5), // Across antimeridian from [-179.8, -179.2]
            (-179.0, -17.5),
        ];

        for env in &boxes {
            let lo = env.lower();
            let hi = env.upper();
            // Sample a 5x5 grid of points inside each AABB
            for &(qx, qy) in &queries {
                let lb = aabb_distance_lower_bound(qx, qy, env, CrsMode::Geographic);
                let q = Point::new(qx, qy);
                for ix in 0..=4 {
                    for iy in 0..=4 {
                        let px = lo[0] + (hi[0] - lo[0]) * (ix as f64 / 4.0);
                        let py = lo[1] + (hi[1] - lo[1]) * (iy as f64 / 4.0);
                        let exact = point_distance(q, Point::new(px, py), CrsMode::Geographic);
                        assert!(
                            lb <= exact,
                            "lower bound {lb} exceeded exact {exact} for q=({qx},{qy}) p=({px},{py}) env={env:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn geographic_search_envelopes_wrap_antimeridian_and_cover_exact_radius() {
        // Query at 179.9°E, -41.0°S with 50 km radius must wrap into negative longitudes
        let envs = search_envelopes(179.9, -41.0, 50_000.0, CrsMode::Geographic);
        match envs {
            SearchEnvelopes::Two(east, west) => {
                // Point at -179.85° (about 21 km east across the antimeridian) must be inside `west`
                assert!(west.contains_point(&[-179.85, -41.0]));
                assert!(east.contains_point(&[179.9, -41.0]));
            }
            other => panic!("expected split antimeridian envelopes, got {other:?}"),
        }

        // Non-finite / negative radius returns Empty
        assert_eq!(
            search_envelopes(f64::NAN, 0.0, 100.0, CrsMode::Geographic),
            SearchEnvelopes::Empty
        );
        assert_eq!(
            search_envelopes(0.0, 0.0, -1.0, CrsMode::Projected),
            SearchEnvelopes::Empty
        );
    }

    #[test]
    fn deterministic_tie_breaking_orders_by_distance_then_id_then_idx() {
        assert_eq!(
            cmp_nearest_candidate(10.0, "B", 0, 10.0, "A", 1),
            Ordering::Greater
        );
        assert_eq!(
            cmp_nearest_candidate(9.5, "Z", 5, 10.0, "A", 0),
            Ordering::Less
        );
        assert_eq!(
            cmp_nearest_candidate(10.0, "A", 2, 10.0, "A", 5),
            Ordering::Less
        );
    }
}
