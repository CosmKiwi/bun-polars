//! Parallel `earcutr` polygon triangulation returning flat render-ready buffers.

use geo::{Geometry, LineString, Polygon};

use crate::par;
use crate::wkb_io::parse_wkb;

/// Flat triangulation buffers ready for direct binary tile packing / GPU upload.
#[derive(Debug, Clone)]
pub struct TriangulationResult {
    /// Interleaved 2D vertices `[x0, y0, x1, y1, ...]`.
    pub vertices: Vec<f64>,
    /// Triangle vertex indices (3 per triangle) into `vertices` (in vertex units, i.e. `x = vertices[i*2]`).
    pub indices: Vec<u32>,
    /// Per-feature slice offsets of length `num_features + 1` into `indices`.
    pub feature_offsets: Vec<u32>,
}

fn push_ring_coords(coords: &mut Vec<f64>, ring: &LineString<f64>) {
    let pts = &ring.0;
    if pts.is_empty() {
        return;
    }
    // Earcut expects unclosed rings (drop duplicate closing vertex if present).
    let end = if pts.len() > 1 && pts.first() == pts.last() {
        pts.len() - 1
    } else {
        pts.len()
    };
    for c in &pts[..end] {
        coords.push(c.x);
        coords.push(c.y);
    }
}

fn triangulate_single_polygon(poly: &Polygon<f64>) -> Result<(Vec<f64>, Vec<u32>), String> {
    if poly.exterior().0.len() < 3 {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut coords = Vec::new();
    let mut hole_indices = Vec::new();

    push_ring_coords(&mut coords, poly.exterior());
    for hole in poly.interiors() {
        if hole.0.len() >= 3 {
            hole_indices.push(coords.len() / 2);
            push_ring_coords(&mut coords, hole);
        }
    }

    let raw_indices = earcutr::earcut(&coords, &hole_indices, 2)
        .map_err(|e| format!("earcutr triangulation failed: {e:?}"))?;
    let indices: Vec<u32> = raw_indices.into_iter().map(|i| i as u32).collect();
    Ok((coords, indices))
}

fn triangulate_geometry(geom: &Geometry<f64>) -> Result<(Vec<f64>, Vec<u32>), String> {
    match geom {
        Geometry::Polygon(p) => triangulate_single_polygon(p),
        Geometry::MultiPolygon(mp) => {
            let mut all_verts = Vec::new();
            let mut all_indices = Vec::new();
            for p in &mp.0 {
                let base_vertex = (all_verts.len() / 2) as u32;
                let (v, idx) = triangulate_single_polygon(p)?;
                all_verts.extend(v);
                all_indices.extend(idx.into_iter().map(|i| i + base_vertex));
            }
            Ok((all_verts, all_indices))
        }
        _ => Ok((Vec::new(), Vec::new())),
    }
}

type FeatureMesh = (Vec<f64>, Vec<u32>);

/// Triangulates WKB polygons in parallel and merges them into flat buffers.
pub fn triangulate_polygons_wkb(wkbs: &[Option<&[u8]>]) -> Result<TriangulationResult, String> {
    let per_feature: Vec<Result<FeatureMesh, String>> = par::map_slice(wkbs, |opt| {
        let Some(bytes) = opt else {
            return Ok((Vec::new(), Vec::new()));
        };
        let geom = parse_wkb(bytes)?;
        triangulate_geometry(&geom)
    });

    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut feature_offsets = Vec::with_capacity(wkbs.len() + 1);
    feature_offsets.push(0);

    for res in per_feature {
        let (v, idx) = res?;
        let base_vertex = (vertices.len() / 2) as u32;
        vertices.extend(v);
        indices.extend(idx.into_iter().map(|i| i + base_vertex));
        feature_offsets.push(indices.len() as u32);
    }

    Ok(TriangulationResult {
        vertices,
        indices,
        feature_offsets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wkb_io::encode_wkb;
    use geo::polygon;

    #[test]
    fn triangulates_square_and_square_with_hole() {
        let sq = polygon![(x: 0.0, y: 0.0), (x: 10.0, y: 0.0), (x: 10.0, y: 10.0), (x: 0.0, y: 10.0), (x: 0.0, y: 0.0)];
        let holed = polygon!(
            exterior: [(x: 0.0, y: 0.0), (x: 10.0, y: 0.0), (x: 10.0, y: 10.0), (x: 0.0, y: 10.0), (x: 0.0, y: 0.0)],
            interiors: [[(x: 3.0, y: 3.0), (x: 7.0, y: 3.0), (x: 7.0, y: 7.0), (x: 3.0, y: 7.0), (x: 3.0, y: 3.0)]]
        );

        let w1 = encode_wkb(&Geometry::Polygon(sq));
        let w2 = encode_wkb(&Geometry::Polygon(holed));
        let res =
            triangulate_polygons_wkb(&[Some(w1.as_slice()), None, Some(w2.as_slice())]).unwrap();

        // Square -> 2 triangles (6 indices), None -> 0, Square with 4-vertex hole -> 8 triangles (24 indices)
        assert_eq!(res.feature_offsets, vec![0, 6, 6, 30]);
        assert_eq!(res.indices.len(), 30);
        assert_eq!(res.vertices.len(), (4 + 8) * 2);
    }
}
