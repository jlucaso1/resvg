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
