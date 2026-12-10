/** Minimal little-endian ISO WKB builders for test fixtures. */

export function wkbPoint(x: number, y: number): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 16);
  const view = new DataView(buf);
  view.setUint8(0, 1); // LE
  view.setUint32(1, 1, true); // Point
  view.setFloat64(5, x, true);
  view.setFloat64(13, y, true);
  return new Uint8Array(buf);
}

export function wkbLineString(coords: readonly (readonly [number, number])[]): Uint8Array {
  const buf = new ArrayBuffer(1 + 4 + 4 + coords.length * 16);
  const view = new DataView(buf);
  view.setUint8(0, 1); // LE
  view.setUint32(1, 2, true); // LineString
  view.setUint32(5, coords.length, true);
  let off = 9;
  for (const [x, y] of coords) {
    view.setFloat64(off, x, true);
    view.setFloat64(off + 8, y, true);
    off += 16;
  }
  return new Uint8Array(buf);
}

export function wkbPolygon(rings: readonly (readonly (readonly [number, number])[])[]): Uint8Array {
  let byteLen = 1 + 4 + 4;
  for (const ring of rings) {
    byteLen += 4 + ring.length * 16;
  }
  const buf = new ArrayBuffer(byteLen);
  const view = new DataView(buf);
  view.setUint8(0, 1); // LE
  view.setUint32(1, 3, true); // Polygon
  view.setUint32(5, rings.length, true);
  let off = 9;
  for (const ring of rings) {
    view.setUint32(off, ring.length, true);
    off += 4;
    for (const [x, y] of ring) {
      view.setFloat64(off, x, true);
      view.setFloat64(off + 8, y, true);
      off += 16;
    }
  }
  return new Uint8Array(buf);
}
