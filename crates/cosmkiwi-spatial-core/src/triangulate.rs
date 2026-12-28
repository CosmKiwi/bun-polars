//! Parallel `geo::TriangulateEarcut` (`earcut`) polygon triangulation returning flat render-ready buffers.

use geo::{Geometry, Polygon, TriangulateEarcut};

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

pub(crate) fn triangulate_single_polygon(poly: &Polygon<f64>) -> (Vec<f64>, Vec<u32>) {
    if poly.exterior().0.len() < 3 {
        return (Vec::new(), Vec::new());
    }
    let raw = poly.earcut_triangulation();
    let vertices: Vec<f64> = raw.vertices.into_iter().flatten().collect();
    let indices: Vec<u32> = raw.triangle_indices.into_iter().map(|i| i as u32).collect();
    (vertices, indices)
}

fn triangulate_geometry(geom: &Geometry<f64>) -> (Vec<f64>, Vec<u32>) {
    match geom {
        Geometry::Polygon(p) => triangulate_single_polygon(p),
        Geometry::MultiPolygon(mp) => {
            let mut all_verts = Vec::new();
            let mut all_indices = Vec::new();
            for p in &mp.0 {
                let base_vertex = (all_verts.len() / 2) as u32;
                let (v, idx) = triangulate_single_polygon(p);
                all_verts.extend(v);
                all_indices.extend(idx.into_iter().map(|i| i + base_vertex));
            }
            (all_verts, all_indices)
        }
        _ => (Vec::new(), Vec::new()),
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
        Ok(triangulate_geometry(&geom))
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
