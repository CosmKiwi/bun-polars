//! Zero-dependency ISO WKB and PostGIS EWKB reader/writer for `geo::Geometry<f64>`.
//!
//! Supports Little & Big Endian byte orders, 2D/Z/M/ZM coordinates (dropping Z/M
//! cleanly into 2D `geo::Coord<f64>`), PostGIS SRID flags, and all OGC geometry types.

use geo::{
    Coord, Geometry, GeometryCollection, LineString, MultiLineString, MultiPoint, MultiPolygon,
    Point, Polygon,
};

const EWKB_Z_FLAG: u32 = 0x8000_0000;
const EWKB_M_FLAG: u32 = 0x4000_0000;
const EWKB_SRID_FLAG: u32 = 0x2000_0000;
const MAX_WKB_DEPTH: usize = 32;

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn validate_count(&self, count: usize, min_bytes_per_elem: usize) -> Result<(), String> {
        let required = count
            .checked_mul(min_bytes_per_elem)
            .ok_or_else(|| format!("WKB element count overflow: {count}"))?;
        if required > self.remaining() {
            return Err(format!(
                "truncated WKB payload: count {count} requires at least {required} bytes, only {} remaining",
                self.remaining()
            ));
        }
        Ok(())
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        if self.pos >= self.bytes.len() {
            return Err("unexpected EOF while reading WKB byte".to_string());
        }
        let b = self.bytes[self.pos];
        self.pos += 1;
        Ok(b)
    }

    fn read_u32(&mut self, le: bool) -> Result<u32, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("unexpected EOF while reading WKB u32".to_string());
        }
        let arr: [u8; 4] = self.bytes[self.pos..self.pos + 4].try_into().unwrap();
        self.pos += 4;
        Ok(if le {
            u32::from_le_bytes(arr)
        } else {
            u32::from_be_bytes(arr)
        })
    }

    fn read_f64(&mut self, le: bool) -> Result<f64, String> {
        if self.pos + 8 > self.bytes.len() {
            return Err("unexpected EOF while reading WKB f64".to_string());
        }
        let arr: [u8; 8] = self.bytes[self.pos..self.pos + 8].try_into().unwrap();
        self.pos += 8;
        Ok(if le {
            f64::from_le_bytes(arr)
        } else {
            f64::from_be_bytes(arr)
        })
    }

    fn read_coord(&mut self, le: bool, extra_dims: usize) -> Result<Coord<f64>, String> {
        let x = self.read_f64(le)?;
        let y = self.read_f64(le)?;
        if !x.is_finite() || !y.is_finite() {
            return Err(format!(
                "WKB coordinate contains non-finite value ({x}, {y})"
            ));
        }
        for _ in 0..extra_dims {
            let _ = self.read_f64(le)?;
        }
        Ok(Coord { x, y })
    }

    fn read_ring(&mut self, le: bool, extra_dims: usize) -> Result<LineString<f64>, String> {
        let n = self.read_u32(le)? as usize;
        let coord_bytes = (2 + extra_dims) * 8;
        self.validate_count(n, coord_bytes)?;
        let mut coords = Vec::with_capacity(n);
        for _ in 0..n {
            coords.push(self.read_coord(le, extra_dims)?);
        }
        Ok(LineString::new(coords))
    }

    fn read_polygon_body(&mut self, le: bool, extra_dims: usize) -> Result<Polygon<f64>, String> {
        let num_rings = self.read_u32(le)? as usize;
        if num_rings == 0 {
            return Ok(Polygon::new(LineString::new(Vec::new()), Vec::new()));
        }
        self.validate_count(num_rings, 4)?;
        let exterior = self.read_ring(le, extra_dims)?;
        let mut interiors = Vec::with_capacity(num_rings.saturating_sub(1));
        for _ in 1..num_rings {
            interiors.push(self.read_ring(le, extra_dims)?);
        }
        Ok(Polygon::new(exterior, interiors))
    }

    fn read_geometry(&mut self, depth: usize) -> Result<Geometry<f64>, String> {
        if depth > MAX_WKB_DEPTH {
            return Err(format!(
                "WKB nesting depth exceeded limit ({MAX_WKB_DEPTH})"
            ));
        }
        let endian = self.read_u8()?;
        let le = match endian {
            1 => true,
            0 => false,
            other => return Err(format!("invalid WKB endianness byte: {other}")),
        };

        let raw_type = self.read_u32(le)?;
        let has_srid = (raw_type & EWKB_SRID_FLAG) != 0;
        let ewkb_z = (raw_type & EWKB_Z_FLAG) != 0;
        let ewkb_m = (raw_type & EWKB_M_FLAG) != 0;

        if has_srid {
            let _srid = self.read_u32(le)?;
        }

        let stripped = raw_type & !(EWKB_Z_FLAG | EWKB_M_FLAG | EWKB_SRID_FLAG);
        let iso_dim = stripped / 1000;
        let geom_type = stripped % 1000;

        let extra_dims = if ewkb_z || ewkb_m {
            usize::from(ewkb_z) + usize::from(ewkb_m)
        } else {
            match iso_dim {
                0 => 0,
                1 | 2 => 1,
                3 => 2,
                other => return Err(format!("unsupported ISO WKB dimension code: {other}")),
            }
        };

        match geom_type {
            1 => {
                let c = self.read_coord(le, extra_dims)?;
                Ok(Geometry::Point(Point::from(c)))
            }
            2 => {
                let ls = self.read_ring(le, extra_dims)?;
                Ok(Geometry::LineString(ls))
            }
            3 => {
                let poly = self.read_polygon_body(le, extra_dims)?;
                Ok(Geometry::Polygon(poly))
            }
            4 => {
                let n = self.read_u32(le)? as usize;
                self.validate_count(n, 5)?;
                let mut pts = Vec::with_capacity(n);
                for _ in 0..n {
                    match self.read_geometry(depth + 1)? {
                        Geometry::Point(p) => pts.push(p),
                        other => {
                            return Err(format!("expected Point in MultiPoint, got {other:?}"));
                        }
                    }
                }
                Ok(Geometry::MultiPoint(MultiPoint::new(pts)))
            }
            5 => {
                let n = self.read_u32(le)? as usize;
                self.validate_count(n, 5)?;
                let mut lines = Vec::with_capacity(n);
                for _ in 0..n {
                    match self.read_geometry(depth + 1)? {
                        Geometry::LineString(l) => lines.push(l),
                        other => {
                            return Err(format!(
                                "expected LineString in MultiLineString, got {other:?}"
                            ));
                        }
                    }
                }
                Ok(Geometry::MultiLineString(MultiLineString::new(lines)))
            }
            6 => {
                let n = self.read_u32(le)? as usize;
                self.validate_count(n, 5)?;
                let mut polys = Vec::with_capacity(n);
                for _ in 0..n {
                    match self.read_geometry(depth + 1)? {
                        Geometry::Polygon(p) => polys.push(p),
                        other => {
                            return Err(format!("expected Polygon in MultiPolygon, got {other:?}"));
                        }
                    }
                }
                Ok(Geometry::MultiPolygon(MultiPolygon::new(polys)))
            }
            7 => {
                let n = self.read_u32(le)? as usize;
                self.validate_count(n, 5)?;
                let mut geoms = Vec::with_capacity(n);
                for _ in 0..n {
                    geoms.push(self.read_geometry(depth + 1)?);
                }
                Ok(Geometry::GeometryCollection(GeometryCollection::new_from(
                    geoms,
                )))
            }
            other => Err(format!("unsupported WKB geometry type: {other}")),
        }
    }
}

/// Parses ISO WKB or PostGIS EWKB bytes into a 2D `geo::Geometry<f64>`.
/// Rejects trailing unread bytes and non-finite (`NaN`/`±Infinity`) coordinates.
pub fn parse_wkb(bytes: &[u8]) -> Result<Geometry<f64>, String> {
    let mut cursor = Cursor::new(bytes);
    let geom = cursor.read_geometry(0)?;
    if cursor.remaining() != 0 {
        return Err(format!(
            "trailing unread bytes in WKB payload ({} extra byte(s))",
            cursor.remaining()
        ));
    }
    Ok(geom)
}

fn write_coord(buf: &mut Vec<u8>, c: Coord<f64>) {
    buf.extend_from_slice(&c.x.to_le_bytes());
    buf.extend_from_slice(&c.y.to_le_bytes());
}

fn write_ring(buf: &mut Vec<u8>, ls: &LineString<f64>) {
    buf.extend_from_slice(&(ls.0.len() as u32).to_le_bytes());
    for &c in &ls.0 {
        write_coord(buf, c);
    }
}

fn write_polygon_body(buf: &mut Vec<u8>, poly: &Polygon<f64>) {
    let num_rings = if poly.exterior().0.is_empty() {
        0u32
    } else {
        (1 + poly.interiors().len()) as u32
    };
    buf.extend_from_slice(&num_rings.to_le_bytes());
    if num_rings > 0 {
        write_ring(buf, poly.exterior());
        for interior in poly.interiors() {
            write_ring(buf, interior);
        }
    }
}

/// Encodes a 2D `geo::Geometry<f64>` into little-endian ISO WKB bytes.
pub fn encode_wkb(geom: &Geometry<f64>) -> Vec<u8> {
    let mut buf = Vec::new();
    write_geom(&mut buf, geom);
    buf
}

fn write_geom(buf: &mut Vec<u8>, geom: &Geometry<f64>) {
    match geom {
        Geometry::Point(p) => {
            buf.push(1);
            buf.extend_from_slice(&1u32.to_le_bytes());
            write_coord(buf, p.0);
        }
        Geometry::LineString(ls) => {
            buf.push(1);
            buf.extend_from_slice(&2u32.to_le_bytes());
            write_ring(buf, ls);
        }
        Geometry::Polygon(poly) => {
            buf.push(1);
            buf.extend_from_slice(&3u32.to_le_bytes());
            write_polygon_body(buf, poly);
        }
        Geometry::MultiPoint(mp) => {
            buf.push(1);
            buf.extend_from_slice(&4u32.to_le_bytes());
            buf.extend_from_slice(&(mp.0.len() as u32).to_le_bytes());
            for p in &mp.0 {
                write_geom(buf, &Geometry::Point(*p));
            }
        }
        Geometry::MultiLineString(mls) => {
            buf.push(1);
            buf.extend_from_slice(&5u32.to_le_bytes());
            buf.extend_from_slice(&(mls.0.len() as u32).to_le_bytes());
            for ls in &mls.0 {
                write_geom(buf, &Geometry::LineString(ls.clone()));
            }
        }
        Geometry::MultiPolygon(mp) => {
            buf.push(1);
            buf.extend_from_slice(&6u32.to_le_bytes());
            buf.extend_from_slice(&(mp.0.len() as u32).to_le_bytes());
            for poly in &mp.0 {
                write_geom(buf, &Geometry::Polygon(poly.clone()));
            }
        }
        Geometry::GeometryCollection(gc) => {
            buf.push(1);
            buf.extend_from_slice(&7u32.to_le_bytes());
            buf.extend_from_slice(&(gc.0.len() as u32).to_le_bytes());
            for g in &gc.0 {
                write_geom(buf, g);
            }
        }
        Geometry::Rect(r) => {
            write_geom(buf, &Geometry::Polygon(r.to_polygon()));
        }
        Geometry::Line(l) => {
            write_geom(
                buf,
                &Geometry::LineString(LineString::new(vec![l.start, l.end])),
            );
        }
        Geometry::Triangle(t) => {
            write_geom(buf, &Geometry::Polygon(t.to_polygon()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::polygon;

    #[test]
    fn roundtrip_iso_wkb_polygon_with_hole() {
        let poly = polygon!(
            exterior: [(x: 0.0, y: 0.0), (x: 10.0, y: 0.0), (x: 10.0, y: 10.0), (x: 0.0, y: 10.0), (x: 0.0, y: 0.0)],
            interiors: [
                [(x: 2.0, y: 2.0), (x: 4.0, y: 2.0), (x: 4.0, y: 4.0), (x: 2.0, y: 4.0), (x: 2.0, y: 2.0)]
            ]
        );
        let bytes = encode_wkb(&Geometry::Polygon(poly.clone()));
        let parsed = parse_wkb(&bytes).unwrap();
        assert_eq!(parsed, Geometry::Polygon(poly));
    }

    #[test]
    fn parses_postgis_ewkb_point_with_srid_and_z() {
        let mut buf = Vec::new();
        buf.push(1); // little-endian
        buf.extend_from_slice(&(1u32 | EWKB_SRID_FLAG | EWKB_Z_FLAG).to_le_bytes());
        buf.extend_from_slice(&4326u32.to_le_bytes());
        buf.extend_from_slice(&174.7762f64.to_le_bytes());
        buf.extend_from_slice(&(-41.2865f64).to_le_bytes());
        buf.extend_from_slice(&15.0f64.to_le_bytes()); // Z dropped cleanly

        let parsed = parse_wkb(&buf).unwrap();
        assert_eq!(parsed, Geometry::Point(Point::new(174.7762, -41.2865)));
    }

    #[test]
    fn rejects_oom_bomb_counts_and_excessive_recursion_without_panicking() {
        // Empty and truncated headers
        assert!(parse_wkb(&[]).is_err());
        assert!(parse_wkb(&[1, 1, 0]).is_err());
        // Invalid endian byte
        assert!(parse_wkb(&[9, 1, 0, 0, 0]).is_err());

        // LineString with u32::MAX point count (OOM bomb if unchecked)
        let mut oom_line = vec![1u8];
        oom_line.extend_from_slice(&2u32.to_le_bytes());
        oom_line.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_wkb(&oom_line).is_err());

        // Polygon with u32::MAX ring count
        let mut oom_poly = vec![1u8];
        oom_poly.extend_from_slice(&3u32.to_le_bytes());
        oom_poly.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_wkb(&oom_poly).is_err());

        // MultiPoint with u32::MAX child count
        let mut oom_mp = vec![1u8];
        oom_mp.extend_from_slice(&4u32.to_le_bytes());
        oom_mp.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_wkb(&oom_mp).is_err());

        // 40-deep nested GeometryCollection exceeds MAX_WKB_DEPTH (32)
        let mut deep = Vec::new();
        for _ in 0..40 {
            deep.push(1u8);
            deep.extend_from_slice(&7u32.to_le_bytes());
            deep.extend_from_slice(&1u32.to_le_bytes());
        }
        deep.push(1u8);
        deep.extend_from_slice(&1u32.to_le_bytes());
        deep.extend_from_slice(&0.0f64.to_le_bytes());
        deep.extend_from_slice(&0.0f64.to_le_bytes());
        assert!(parse_wkb(&deep).unwrap_err().contains("nesting depth"));
    }

    #[test]
    fn fuzz_malformed_wkb_inputs_never_panic() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next_byte = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state & 0xFF) as u8
        };

        for len in 0..64 {
            for _ in 0..16 {
                let mut bytes: Vec<u8> = (0..len).map(|_| next_byte()).collect();
                if !bytes.is_empty() {
                    bytes[0] &= 1; // bias toward valid endian bytes to exercise deeper parser paths
                }
                let _ = parse_wkb(&bytes);
            }
        }
    }

    #[test]
    fn rejects_trailing_bytes_and_non_finite_coordinates() {
        let valid_pt = encode_wkb(&Geometry::Point(Point::new(174.77, -41.29)));
        assert!(parse_wkb(&valid_pt).is_ok());

        // Trailing extra byte rejected
        let mut with_trailing = valid_pt.clone();
        with_trailing.push(0x42);
        let err = parse_wkb(&with_trailing).unwrap_err();
        assert!(err.contains("trailing"));

        // NaN coordinate rejected
        let mut nan_pt = valid_pt.clone();
        nan_pt[5..13].copy_from_slice(&f64::NAN.to_le_bytes());
        assert!(parse_wkb(&nan_pt).unwrap_err().contains("non-finite"));

        // Infinity coordinate rejected
        let mut inf_pt = valid_pt;
        inf_pt[13..21].copy_from_slice(&f64::INFINITY.to_le_bytes());
        assert!(parse_wkb(&inf_pt).unwrap_err().contains("non-finite"));
    }
}
