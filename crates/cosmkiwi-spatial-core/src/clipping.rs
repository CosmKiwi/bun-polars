//! Non-destructive line-to-polygon allocation/clipping and tile bounding-box clipping.

use geo::{
    BooleanOps, BoundingRect, Contains, Coord, Geometry, MultiLineString, MultiPolygon, Rect,
};
use rstar::AABB;

use crate::length::{CrsMode, geometry_length, linestring_length};
use crate::par;
use crate::spatial_index::SpatialIndex;
use crate::wkb_io::{encode_wkb, parse_wkb};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AllocationMode {
    #[default]
    Weights,
    Clipped,
}

impl AllocationMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "weights" => Ok(Self::Weights),
            "clipped" => Ok(Self::Clipped),
            other => Err(format!(
                "unsupported allocation mode '{other}' (expected 'weights' or 'clipped')"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoundaryMode {
    #[default]
    Split,
    First,
    AllowOverlap,
}

impl BoundaryMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "split" => Ok(Self::Split),
            "first" => Ok(Self::First),
            "allow_overlap" | "allowoverlap" => Ok(Self::AllowOverlap),
            other => Err(format!(
                "unsupported boundaryMode '{other}' (expected 'split', 'first', or 'allow_overlap')"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AllocateOpts {
    pub mode: AllocationMode,
    pub boundary_mode: BoundaryMode,
    pub include_unallocated: bool,
    pub crs: CrsMode,
}

impl Default for AllocateOpts {
    fn default() -> Self {
        Self {
            mode: AllocationMode::Weights,
            boundary_mode: BoundaryMode::Split,
            include_unallocated: false,
            crs: CrsMode::Geographic,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LineAllocationRow {
    pub row_idx: u32,
    pub poly_id: Option<String>,
    pub allocated_m: f64,
    pub share: f64,
    pub clipped_wkb: Option<Vec<u8>>,
}

fn geometry_to_multilinestring(geom: Geometry<f64>) -> Option<MultiLineString<f64>> {
    match geom {
        Geometry::LineString(ls) => Some(MultiLineString::new(vec![ls])),
        Geometry::MultiLineString(mls) => Some(mls),
        Geometry::GeometryCollection(gc) => {
            let mut lines = Vec::new();
            for g in gc.0 {
                match g {
                    Geometry::LineString(ls) => lines.push(ls),
                    Geometry::MultiLineString(mls) => lines.extend(mls.0),
                    _ => {}
                }
            }
            if lines.is_empty() {
                None
            } else {
                Some(MultiLineString::new(lines))
            }
        }
        _ => None,
    }
}

fn mls_length(mls: &MultiLineString<f64>, crs: CrsMode) -> f64 {
    mls.0.iter().map(|ls| linestring_length(ls, crs)).sum()
}

fn allocate_single_line(
    index: &SpatialIndex,
    row_idx: u32,
    mls: MultiLineString<f64>,
    opts: AllocateOpts,
) -> Vec<LineAllocationRow> {
    let total_m = mls_length(&mls, opts.crs);
    if total_m <= 0.0 || !total_m.is_finite() {
        return Vec::new();
    }

    let Some(rect) = mls.bounding_rect() else {
        return Vec::new();
    };
    let env = AABB::from_corners([rect.min().x, rect.min().y], [rect.max().x, rect.max().y]);
    let mut candidates = index.candidates_in_envelope(env);
    candidates.sort_unstable();

    if candidates.is_empty() {
        return if opts.include_unallocated {
            vec![LineAllocationRow {
                row_idx,
                poly_id: None,
                allocated_m: total_m,
                share: 1.0,
                clipped_wkb: (opts.mode == AllocationMode::Clipped)
                    .then(|| encode_wkb(&Geometry::MultiLineString(mls))),
            }]
        } else {
            Vec::new()
        };
    }

    // Fast path: wholly contained inside a single candidate polygon (~80-90% of segments).
    for &c_idx in &candidates {
        let entry = &index.polygons[c_idx];
        if entry.poly.contains(&mls) {
            return vec![LineAllocationRow {
                row_idx,
                poly_id: Some(entry.id.clone()),
                allocated_m: total_m,
                share: 1.0,
                clipped_wkb: (opts.mode == AllocationMode::Clipped)
                    .then(|| encode_wkb(&Geometry::MultiLineString(mls))),
            }];
        }
    }

    // Boundary-crossing path: boolean clip against candidate polygons.
    let mut parts: Vec<LineAllocationRow> = Vec::new();

    if opts.boundary_mode == BoundaryMode::First {
        let mut remaining = mls;
        for &c_idx in &candidates {
            if remaining.0.is_empty() {
                break;
            }
            let entry = &index.polygons[c_idx];
            let inside = entry.poly.clip(&remaining, false);
            let part_m = mls_length(&inside, opts.crs);
            if part_m > 1e-12 {
                parts.push(LineAllocationRow {
                    row_idx,
                    poly_id: Some(entry.id.clone()),
                    allocated_m: part_m,
                    share: (part_m / total_m).min(1.0),
                    clipped_wkb: (opts.mode == AllocationMode::Clipped)
                        .then(|| encode_wkb(&Geometry::MultiLineString(inside))),
                });
                remaining = entry.poly.clip(&remaining, true);
            }
        }
        if opts.include_unallocated {
            let rem_m = mls_length(&remaining, opts.crs);
            if rem_m > total_m * 1e-9 {
                parts.push(LineAllocationRow {
                    row_idx,
                    poly_id: None,
                    allocated_m: rem_m,
                    share: (rem_m / total_m).min(1.0),
                    clipped_wkb: (opts.mode == AllocationMode::Clipped)
                        .then(|| encode_wkb(&Geometry::MultiLineString(remaining))),
                });
            }
        }
        return parts;
    }

    for &c_idx in &candidates {
        let entry = &index.polygons[c_idx];
        let inside = entry.poly.clip(&mls, false);
        let part_m = mls_length(&inside, opts.crs);
        if part_m > 1e-12 {
            parts.push(LineAllocationRow {
                row_idx,
                poly_id: Some(entry.id.clone()),
                allocated_m: part_m,
                share: part_m / total_m,
                clipped_wkb: (opts.mode == AllocationMode::Clipped)
                    .then(|| encode_wkb(&Geometry::MultiLineString(inside))),
            });
        }
    }

    let sum_m: f64 = parts.iter().map(|p| p.allocated_m).sum();

    if opts.boundary_mode == BoundaryMode::Split && sum_m > total_m {
        let scale = total_m / sum_m;
        for p in &mut parts {
            p.allocated_m *= scale;
            p.share = p.allocated_m / total_m;
        }
    }

    if opts.include_unallocated {
        let allocated_total: f64 = parts.iter().map(|p| p.allocated_m).sum();
        if allocated_total < total_m * (1.0 - 1e-9) {
            let rem_m = (total_m - allocated_total).max(0.0);
            parts.push(LineAllocationRow {
                row_idx,
                poly_id: None,
                allocated_m: rem_m,
                share: rem_m / total_m,
                clipped_wkb: None,
            });
        }
    }

    parts
}

/// Allocates linear WKB geometries across intersecting polygons in `index` in parallel.
pub fn allocate_lines_to_polygons(
    index: &SpatialIndex,
    wkbs: &[Option<&[u8]>],
    opts: AllocateOpts,
) -> Result<Vec<LineAllocationRow>, String> {
    let row_indices: Vec<usize> = (0..wkbs.len()).collect();
    let per_row: Vec<Result<Vec<LineAllocationRow>, String>> = par::map_slice(&row_indices, |&i| {
        let Some(bytes) = wkbs[i] else {
            return Ok(Vec::new());
        };
        let geom = parse_wkb(bytes)?;
        let Some(mls) = geometry_to_multilinestring(geom) else {
            return Ok(Vec::new());
        };
        Ok(allocate_single_line(index, i as u32, mls, opts))
    });

    let mut out = Vec::new();
    for res in per_row {
        out.extend(res?);
    }
    Ok(out)
}

/// Clips WKB geometries against a bounding box `[min_x, min_y, max_x, max_y]` in parallel.
pub fn clip_to_bounds(
    wkbs: &[Option<&[u8]>],
    bounds: [f64; 4],
) -> Result<Vec<Option<Vec<u8>>>, String> {
    let [min_x, min_y, max_x, max_y] = bounds;
    let rect = Rect::new(Coord { x: min_x, y: min_y }, Coord { x: max_x, y: max_y });
    let clip_mp = MultiPolygon::new(vec![rect.to_polygon()]);

    let results = par::map_slice(wkbs, |opt| {
        let Some(bytes) = opt else {
            return Ok(None);
        };
        let geom = parse_wkb(bytes)?;
        let clipped: Option<Geometry<f64>> = match geom {
            Geometry::Point(p) => rect.contains(&p).then_some(Geometry::Point(p)),
            Geometry::LineString(ls) => {
                let mls = clip_mp.clip(&MultiLineString::new(vec![ls]), false);
                if mls.0.is_empty()
                    || geometry_length(&Geometry::MultiLineString(mls.clone()), CrsMode::Projected)
                        == 0.0
                {
                    None
                } else {
                    Some(Geometry::MultiLineString(mls))
                }
            }
            Geometry::MultiLineString(mls) => {
                let res = clip_mp.clip(&mls, false);
                if res.0.is_empty() {
                    None
                } else {
                    Some(Geometry::MultiLineString(res))
                }
            }
            Geometry::Polygon(poly) => {
                let res = clip_mp.intersection(&MultiPolygon::new(vec![poly]));
                if res.0.is_empty() {
                    None
                } else {
                    Some(Geometry::MultiPolygon(res))
                }
            }
            Geometry::MultiPolygon(mp) => {
                let res = clip_mp.intersection(&mp);
                if res.0.is_empty() {
                    None
                } else {
                    Some(Geometry::MultiPolygon(res))
                }
            }
            other => Some(other),
        };
        Ok(clipped.map(|g| encode_wkb(&g)))
    });

    results.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{LineString, polygon};

    #[test]
    fn allocates_crossing_line_with_remainder_and_fast_path() {
        let p1 = polygon![(x: 0.0, y: 0.0), (x: 10.0, y: 0.0), (x: 10.0, y: 10.0), (x: 0.0, y: 10.0), (x: 0.0, y: 0.0)];
        let p2 = polygon![(x: 10.0, y: 0.0), (x: 20.0, y: 0.0), (x: 20.0, y: 10.0), (x: 10.0, y: 10.0), (x: 10.0, y: 0.0)];

        let w1 = encode_wkb(&Geometry::Polygon(p1));
        let w2 = encode_wkb(&Geometry::Polygon(p2));
        let idx = SpatialIndex::from_wkb(
            vec!["A".to_string(), "B".to_string()],
            &[Some(w1.as_slice()), Some(w2.as_slice())],
        )
        .unwrap();

        // Line 0: wholly inside A (fast path)
        let l0 = encode_wkb(&Geometry::LineString(LineString::from(vec![
            (2.0, 5.0),
            (8.0, 5.0),
        ])));
        // Line 1: spans A (5m), B (10m), and outside (5m) -> total 20m
        let l1 = encode_wkb(&Geometry::LineString(LineString::from(vec![
            (5.0, 5.0),
            (25.0, 5.0),
        ])));

        let rows = allocate_lines_to_polygons(
            &idx,
            &[Some(l0.as_slice()), Some(l1.as_slice())],
            AllocateOpts {
                mode: AllocationMode::Clipped,
                boundary_mode: BoundaryMode::Split,
                include_unallocated: true,
                crs: CrsMode::Projected,
            },
        )
        .unwrap();

        assert_eq!(rows.len(), 4);
        // Line 0
        assert_eq!(rows[0].row_idx, 0);
        assert_eq!(rows[0].poly_id.as_deref(), Some("A"));
        assert!((rows[0].share - 1.0).abs() < 1e-9);
        // Line 1: 0.25 in A, 0.5 in B, 0.25 unallocated
        let l1_rows: Vec<&LineAllocationRow> = rows.iter().filter(|r| r.row_idx == 1).collect();
        let sum_share: f64 = l1_rows.iter().map(|r| r.share).sum();
        assert!((sum_share - 1.0).abs() < 1e-9);
        assert!(
            l1_rows
                .iter()
                .any(|r| r.poly_id.as_deref() == Some("A") && (r.share - 0.25).abs() < 1e-6)
        );
        assert!(
            l1_rows
                .iter()
                .any(|r| r.poly_id.as_deref() == Some("B") && (r.share - 0.5).abs() < 1e-6)
        );
        assert!(
            l1_rows
                .iter()
                .any(|r| r.poly_id.is_none() && (r.share - 0.25).abs() < 1e-6)
        );
    }
}
