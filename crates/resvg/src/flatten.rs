// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::affine::Affine;

/// One flattened contour. Points are in the target space chosen by
/// the caller. The first point is the move-to point.
#[derive(Clone, Debug, Default)]
pub struct Subpath {
    pub points: Vec<(f64, f64)>,
    pub closed: bool,
}

fn dist_to_line(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len2.sqrt()
}

fn mid(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

fn flatten_quad(
    out: &mut Vec<(f64, f64)>,
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    tol: f64,
    depth: u32,
) {
    if depth >= 24 || dist_to_line(p1, p0, p2) <= tol {
        out.push(p2);
        return;
    }
    let a = mid(p0, p1);
    let b = mid(p1, p2);
    let m = mid(a, b);
    flatten_quad(out, p0, a, m, tol, depth + 1);
    flatten_quad(out, m, b, p2, tol, depth + 1);
}

fn flatten_cubic(
    out: &mut Vec<(f64, f64)>,
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    tol: f64,
    depth: u32,
) {
    let flat = dist_to_line(p1, p0, p3).max(dist_to_line(p2, p0, p3));
    if depth >= 24 || flat <= tol {
        out.push(p3);
        return;
    }
    let a = mid(p0, p1);
    let b = mid(p1, p2);
    let c = mid(p2, p3);
    let d = mid(a, b);
    let e = mid(b, c);
    let m = mid(d, e);
    flatten_cubic(out, p0, a, d, m, tol, depth + 1);
    flatten_cubic(out, m, e, c, p3, tol, depth + 1);
}

/// Flatten a usvg path into contours mapped through `ts`.
/// `tol` is measured in the mapped space.
pub fn flatten_path(path: &usvg::geom::path::Path, ts: Affine, tol: f64) -> Vec<Subpath> {
    let tol = if tol > 0.0 && tol.is_finite() {
        tol
    } else {
        0.25
    };
    let map = |p: usvg::Point| ts.apply(f64::from(p.x), f64::from(p.y));

    let mut out: Vec<Subpath> = Vec::new();
    let mut cur = Subpath::default();
    let mut start = (0.0, 0.0);
    let mut pos = (0.0, 0.0);
    let mut has = false;

    let push_point = |cur: &mut Subpath, p: (f64, f64)| {
        if cur.points.last() != Some(&p) {
            cur.points.push(p);
        }
    };

    for seg in path.segments() {
        match seg {
            usvg::geom::path::PathSegment::MoveTo(p) => {
                if has {
                    out.push(std::mem::take(&mut cur));
                }
                let q = map(p);
                start = q;
                pos = q;
                cur.points.push(q);
                has = true;
            }
            usvg::geom::path::PathSegment::LineTo(p) => {
                if !has {
                    continue;
                }
                let q = map(p);
                push_point(&mut cur, q);
                pos = q;
            }
            usvg::geom::path::PathSegment::QuadTo(c, p) => {
                if !has {
                    continue;
                }
                let mut pts = Vec::new();
                flatten_quad(&mut pts, pos, map(c), map(p), tol, 0);
                for q in pts {
                    push_point(&mut cur, q);
                }
                pos = map(p);
            }
            usvg::geom::path::PathSegment::CubicTo(c1, c2, p) => {
                if !has {
                    continue;
                }
                let mut pts = Vec::new();
                flatten_cubic(&mut pts, pos, map(c1), map(c2), map(p), tol, 0);
                for q in pts {
                    push_point(&mut cur, q);
                }
                pos = map(p);
            }
            usvg::geom::path::PathSegment::Close => {
                if has {
                    cur.closed = true;
                    push_point(&mut cur, start);
                    pos = start;
                }
            }
        }
    }
    if has {
        out.push(cur);
    }
    out.retain(|s| !s.points.is_empty());
    out
}

fn quantize(v: f64) -> i64 {
    // Truncate to 1/256 pixel, as tiny-skia does when it scales
    // device coordinates by 256 into fixed point.
    (v * 256.0) as i64
}

fn cheap_distance(dx: i64, dy: i64) -> i64 {
    let (dx, dy) = (dx.abs(), dy.abs());
    if dx > dy {
        dx + (dy >> 1)
    } else {
        dy + (dx >> 1)
    }
}

fn diff_to_shift(dx: i64, dy: i64, shift_aa: i32) -> i32 {
    let dist = cheap_distance(dx, dy);
    let dist = (dist + (1 << (2 + shift_aa))) >> (3 + shift_aa);
    if dist <= 0 {
        return 0;
    }
    // Tiny-skia computes (32 - leading_zeros_i32) >> 1, which is
    // the bit length of dist divided by two.
    let bit_length = 64 - (dist as u64).leading_zeros() as i32;
    bit_length >> 1
}

fn cubic_delta(a: i64, b: i64, c: i64, d: i64) -> i64 {
    let one_third = ((a * 8 - b * 15 + c * 6 + d) * 19) >> 9;
    let two_third = ((a + b * 6 - c * 15 + d * 8) * 19) >> 9;
    one_third.abs().max(two_third.abs())
}

/// Subdivide one y-monotonic quadratic piece by forward
/// differences, following tiny-skia QuadraticEdge. Returns scaled
/// points in the piece direction, starting with the first point.
fn quad_piece(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64)) -> Vec<(i64, i64)> {
    let (mut x0, mut y0) = (quantize(p0.0), quantize(p0.1));
    let (x1, y1) = (quantize(p1.0), quantize(p1.1));
    let (mut x2, mut y2) = (quantize(p2.0), quantize(p2.1));
    let swapped = y0 > y2;
    if swapped {
        std::mem::swap(&mut x0, &mut x2);
        std::mem::swap(&mut y0, &mut y2);
    }
    let dx = ((x1 << 1) - x0 - x2) >> 2;
    let dy = ((y1 << 1) - y0 - y2) >> 2;
    let mut shift = diff_to_shift(dx, dy, 2);
    if shift < 1 {
        shift = 1;
    } else if shift > 6 {
        shift = 6;
    }
    let curve_count = 1i64 << shift;
    let curve_shift = shift - 1;

    let ax = (x0 - x1 - x1 + x2) << 9;
    let ay = (y0 - y1 - y1 + y2) << 9;
    let mut qx = x0 << 10;
    let mut qy = y0 << 10;
    let mut qdx = ((x1 - x0) << 10) + (ax >> shift);
    let mut qdy = ((y1 - y0) << 10) + (ay >> shift);
    let qddx = ax >> curve_shift;
    let qddy = ay >> curve_shift;
    let q_last_x = x2 << 10;
    let q_last_y = y2 << 10;

    let mut pts = vec![(x0, y0)];
    let mut count = curve_count;
    loop {
        count -= 1;
        let (newx, newy) = if count > 0 {
            let nx = qx + (qdx >> curve_shift);
            qdx += qddx;
            let ny = qy + (qdy >> curve_shift);
            qdy += qddy;
            (nx, ny)
        } else {
            (q_last_x, q_last_y)
        };
        qx = newx;
        qy = newy;
        pts.push((qx >> 10, qy >> 10));
        if count == 0 {
            break;
        }
    }
    if swapped {
        pts.reverse();
    }
    pts
}

/// Subdivide one y-monotonic cubic piece by forward differences,
/// following tiny-skia CubicEdge. Returns scaled points in the
/// piece direction, starting with the first point.
fn cubic_piece(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64)) -> Vec<(i64, i64)> {
    let (mut x0, mut y0) = (quantize(p0.0), quantize(p0.1));
    let (mut x1, mut y1) = (quantize(p1.0), quantize(p1.1));
    let (mut x2, mut y2) = (quantize(p2.0), quantize(p2.1));
    let (mut x3, mut y3) = (quantize(p3.0), quantize(p3.1));
    let swapped = y0 > y3;
    if swapped {
        std::mem::swap(&mut x0, &mut x3);
        std::mem::swap(&mut y0, &mut y3);
        std::mem::swap(&mut x1, &mut x2);
        std::mem::swap(&mut y1, &mut y2);
    }
    let dx = cubic_delta(x0, x1, x2, x3);
    let dy = cubic_delta(y0, y1, y2, y3);
    let mut shift = diff_to_shift(dx, dy, 2) + 1;
    if shift < 1 {
        shift = 1;
    } else if shift > 6 {
        shift = 6;
    }
    let total = 1i64 << shift;
    let mut up_shift = 6i32;
    let mut down_shift = shift + up_shift - 10;
    if down_shift < 0 {
        down_shift = 0;
        up_shift = 10 - shift;
    }

    let bx = (3 * (x1 - x0)) << up_shift;
    let cx_ = (3 * (x0 - x1 - x1 + x2)) << up_shift;
    let dx_ = (x3 + 3 * (x1 - x2) - x0) << up_shift;
    let mut cx = x0 << 10;
    let mut cdx = bx + (cx_ >> shift) + (dx_ >> (2 * shift));
    let mut cddx = 2 * cx_ + ((3 * dx_) >> (shift - 1));
    let cdddx = (3 * dx_) >> (shift - 1);

    let by = (3 * (y1 - y0)) << up_shift;
    let cy_ = (3 * (y0 - y1 - y1 + y2)) << up_shift;
    let dy_ = (y3 + 3 * (y1 - y2) - y0) << up_shift;
    let mut cy = y0 << 10;
    let mut cdy = by + (cy_ >> shift) + (dy_ >> (2 * shift));
    let mut cddy = 2 * cy_ + ((3 * dy_) >> (shift - 1));
    let cdddy = (3 * dy_) >> (shift - 1);

    let c_last_x = x3 << 10;
    let c_last_y = y3 << 10;

    let mut pts = vec![(x0, y0)];
    let mut count = -total;
    loop {
        count += 1;
        let (newx, newy) = if count < 0 {
            let nx = cx + (cdx >> down_shift);
            cdx += cddx >> shift;
            cddx += cdddx;
            let ny = cy + (cdy >> down_shift);
            cdy += cddy >> shift;
            cddy += cdddy;
            (nx, ny)
        } else {
            (c_last_x, c_last_y)
        };
        let newy = newy.max(cy);
        cx = newx;
        cy = newy;
        pts.push((cx >> 10, cy >> 10));
        if count == 0 {
            break;
        }
    }
    if swapped {
        pts.reverse();
    }
    pts
}

fn split_quad(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    t: f64,
) -> (((f64, f64), (f64, f64)), ((f64, f64), (f64, f64))) {
    let q0 = (p0.0 + (p1.0 - p0.0) * t, p0.1 + (p1.1 - p0.1) * t);
    let q1 = (p1.0 + (p2.0 - p1.0) * t, p1.1 + (p2.1 - p1.1) * t);
    let mpt = (q0.0 + (q1.0 - q0.0) * t, q0.1 + (q1.1 - q0.1) * t);
    ((q0, mpt), (q1, mpt))
}

fn split_cubic_at(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    t: f64,
) -> (
    ((f64, f64), (f64, f64), (f64, f64), (f64, f64)),
    ((f64, f64), (f64, f64), (f64, f64), (f64, f64)),
) {
    let lerp = |a: (f64, f64), b: (f64, f64)| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let q0 = lerp(p0, p1);
    let q1 = lerp(p1, p2);
    let q2 = lerp(p2, p3);
    let r0 = lerp(q0, q1);
    let r1 = lerp(q1, q2);
    let m = lerp(r0, r1);
    ((p0, q0, r0, m), (m, r1, q2, p3))
}

/// Flatten a path for filling, subdividing curves the way the
/// tiny-skia scan converter does. Points are scaled integers
/// divided by 256, returned as f64 device coordinates.
pub fn flatten_path_tiny(path: &usvg::geom::path::Path, ts: Affine) -> Vec<Subpath> {
    // Map through the transform in f32, as the old backend's
    // path transform did, so device points quantize to the
    // same 1/256 units.
    let (sx, ky, kx, sy, tx, ty) = (
        ts.a as f32,
        ts.b as f32,
        ts.c as f32,
        ts.d as f32,
        ts.e as f32,
        ts.f as f32,
    );
    let map = |p: usvg::Point| {
        (
            f64::from(p.x * sx + p.y * kx + tx),
            f64::from(p.x * ky + p.y * sy + ty),
        )
    };
    let to_f64 = |pts: &[(i64, i64)]| -> Vec<(f64, f64)> {
        pts.iter()
            .map(|&(x, y)| (x as f64 / 256.0, y as f64 / 256.0))
            .collect()
    };

    let mut out: Vec<Subpath> = Vec::new();
    let mut cur = Subpath::default();
    let mut start = (0.0, 0.0);
    let mut pos = (0.0, 0.0);
    let mut has = false;

    let push_point = |cur: &mut Subpath, p: (f64, f64)| {
        if cur.points.last() != Some(&p) {
            cur.points.push(p);
        }
    };

    for seg in path.segments() {
        match seg {
            usvg::geom::path::PathSegment::MoveTo(p) => {
                if has {
                    out.push(std::mem::take(&mut cur));
                }
                let q = map(p);
                start = q;
                pos = q;
                cur.points.push(q);
                has = true;
            }
            usvg::geom::path::PathSegment::LineTo(p) => {
                if !has {
                    continue;
                }
                let q = map(p);
                push_point(&mut cur, q);
                pos = q;
            }
            usvg::geom::path::PathSegment::QuadTo(c, p) => {
                if !has {
                    continue;
                }
                let c = map(c);
                let end = map(p);
                let denom = pos.1 - 2.0 * c.1 + end.1;
                let mut pieces: Vec<((f64, f64), (f64, f64), (f64, f64))> = Vec::new();
                if denom != 0.0 {
                    let t = (pos.1 - c.1) / denom;
                    if t > 0.0 && t < 1.0 {
                        let ((q0, m), (q1, _)) = split_quad(pos, c, end, t);
                        pieces.push((pos, q0, m));
                        pieces.push((m, q1, end));
                    }
                }
                if pieces.is_empty() {
                    pieces.push((pos, c, end));
                }
                for (a, b, d) in pieces {
                    for q in to_f64(&quad_piece(a, b, d)) {
                        push_point(&mut cur, q);
                    }
                }
                pos = end;
            }
            usvg::geom::path::PathSegment::CubicTo(c1, c2, p) => {
                if !has {
                    continue;
                }
                let c1 = map(c1);
                let c2 = map(c2);
                let end = map(p);
                // Y extrema from the derivative quadratic.
                let d0 = c1.1 - pos.1;
                let d1 = c2.1 - c1.1;
                let d2 = end.1 - c2.1;
                let (qa, qb, qc) = (d0 - 2.0 * d1 + d2, 2.0 * (d1 - d0), d0);
                let mut roots: Vec<f64> = Vec::new();
                if qa.abs() < 1e-300 {
                    if qb != 0.0 {
                        let t = -qc / qb;
                        if t > 0.0 && t < 1.0 {
                            roots.push(t);
                        }
                    }
                } else {
                    let disc = qb * qb - 4.0 * qa * qc;
                    if disc >= 0.0 {
                        let sq = disc.sqrt();
                        for t in [(-qb - sq) / (2.0 * qa), (-qb + sq) / (2.0 * qa)] {
                            if t > 0.0 && t < 1.0 {
                                roots.push(t);
                            }
                        }
                    }
                }
                roots.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                roots.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
                let mut pieces: Vec<((f64, f64), (f64, f64), (f64, f64), (f64, f64))> = Vec::new();
                if roots.is_empty() {
                    pieces.push((pos, c1, c2, end));
                } else {
                    let mut rest = (pos, c1, c2, end);
                    let mut done = 0.0f64;
                    for t in roots {
                        let lt = (t - done) / (1.0 - done);
                        let (left, right) = split_cubic_at(rest.0, rest.1, rest.2, rest.3, lt);
                        pieces.push(left);
                        rest = right;
                        done = t;
                    }
                    pieces.push(rest);
                }
                for (a, b, cc, d) in pieces {
                    for q in to_f64(&cubic_piece(a, b, cc, d)) {
                        push_point(&mut cur, q);
                    }
                }
                pos = end;
            }
            usvg::geom::path::PathSegment::Close => {
                if has {
                    cur.closed = true;
                    push_point(&mut cur, start);
                    pos = start;
                }
            }
        }
    }
    if has {
        out.push(cur);
    }
    out.retain(|s| !s.points.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path() -> usvg::geom::path::Path {
        let mut b = usvg::geom::path::PathBuilder::new();
        b.move_to(0.0, 0.0);
        b.quad_to(50.0, 100.0, 100.0, 0.0);
        b.close();
        b.finish().unwrap()
    }

    #[test]
    fn quad_flattens_to_curve_points() {
        let subs = flatten_path(&path(), Affine::IDENTITY, 0.25);
        assert_eq!(subs.len(), 1);
        assert!(subs[0].closed);
        // Apex of the quadratic is (50, 50).
        let ymax = subs[0].points.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        assert!((ymax - 50.0).abs() < 0.5, "ymax {ymax}");
        assert!(subs[0].points.len() > 4);
    }

    #[test]
    fn tiny_quad_subdivides_on_grid() {
        let subs = flatten_path_tiny(&path(), Affine::IDENTITY);
        assert_eq!(subs.len(), 1);
        assert!(subs[0].closed);
        let ymax = subs[0].points.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        assert!((ymax - 50.0).abs() < 0.5, "ymax {ymax}");
        assert!(subs[0].points.len() > 4);
        for p in &subs[0].points {
            assert_eq!(p.0 * 256.0, (p.0 * 256.0).round());
            assert_eq!(p.1 * 256.0, (p.1 * 256.0).round());
        }
    }

    #[test]
    fn transform_applies_to_points() {
        let ts = Affine {
            a: 2.0,
            b: 0.0,
            c: 0.0,
            d: 2.0,
            e: 5.0,
            f: 5.0,
        };
        let subs = flatten_path(&path(), ts, 0.25);
        assert_eq!(subs[0].points[0], (5.0, 5.0));
    }
}
