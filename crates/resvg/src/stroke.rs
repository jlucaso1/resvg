// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::flatten::Subpath;

type Pt = (f64, f64);

#[derive(Clone)]
pub struct StrokeParams {
    pub width: f64,
    pub cap: usvg::LineCap,
    pub join: usvg::LineJoin,
    pub miterlimit: f64,
    pub dasharray: Option<Vec<f32>>,
    pub dashoffset: f32,
}

fn sub(a: Pt, b: Pt) -> Pt {
    (a.0 - b.0, a.1 - b.1)
}
fn add(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}
fn mul(a: Pt, s: f64) -> Pt {
    (a.0 * s, a.1 * s)
}
fn len(a: Pt) -> f64 {
    (a.0 * a.0 + a.1 * a.1).sqrt()
}
fn unit(a: Pt) -> Pt {
    let l = len(a);
    if l > 0.0 && l.is_finite() {
        (a.0 / l, a.1 / l)
    } else {
        (0.0, 0.0)
    }
}
fn perp(d: Pt) -> Pt {
    (-d.1, d.0)
}
fn cross(a: Pt, b: Pt) -> f64 {
    a.0 * b.1 - a.1 * b.0
}
fn dot(a: Pt, b: Pt) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn round_arc(center: Pt, radius: f64, n_from: Pt, n_to: Pt) -> Vec<Pt> {
    let delta = cross(n_from, n_to).atan2(dot(n_from, n_to));
    let steps = ((delta.abs() / (std::f64::consts::PI / 12.0)).ceil() as usize).clamp(1, 64);
    let a0 = n_from.1.atan2(n_from.0);
    let mut out = Vec::new();
    for i in 1..steps {
        let a = a0 + delta * i as f64 / steps as f64;
        out.push(add(center, mul((a.cos(), a.sin()), radius)));
    }
    out
}

/// Join points on one side at a vertex. `side` is +1 for the left
/// normals and -1 for the right normals.
fn join_points(p: Pt, d_in: Pt, d_out: Pt, hw: f64, side: f64, params: &StrokeParams) -> Vec<Pt> {
    let n_in = mul(perp(d_in), side);
    let n_out = mul(perp(d_out), side);
    let pt_in = add(p, mul(n_in, hw));
    let pt_out = add(p, mul(n_out, hw));
    match params.join {
        usvg::LineJoin::Round => {
            let mut v = vec![pt_in];
            v.extend(round_arc(p, hw, n_in, n_out));
            v.push(pt_out);
            v
        }
        usvg::LineJoin::Bevel => vec![pt_in, pt_out],
        usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => {
            let sum = add(n_in, n_out);
            if len(sum) < 1e-12 {
                return vec![pt_in, pt_out];
            }
            let bis = unit(sum);
            let cos_half = dot(bis, n_in).clamp(1e-9, 1.0);
            let factor = 1.0 / cos_half;
            if factor <= params.miterlimit {
                vec![add(p, mul(bis, hw * factor))]
            } else if params.join == usvg::LineJoin::MiterClip && is_outer(side, d_in, d_out) {
                // Clip the miter at the limit distance along the
                // bisector, intersecting the two offset edge lines.
                let limit_dist = params.miterlimit * hw;
                let clip = |pt: Pt, d: Pt| -> Option<Pt> {
                    let denom = dot(d, bis);
                    if denom.abs() < 1e-12 {
                        return None;
                    }
                    let s = (limit_dist - dot(sub(pt, p), bis)) / denom;
                    Some(add(pt, mul(d, s)))
                };
                match (clip(pt_in, d_in), clip(pt_out, d_out)) {
                    (Some(c1), Some(c2)) => vec![c1, c2],
                    _ => vec![pt_in, pt_out],
                }
            } else {
                vec![pt_in, pt_out]
            }
        }
    }
}

fn is_outer(side: f64, d_in: Pt, d_out: Pt) -> bool {
    // The turn is toward a side when cross(d_in, d_out) has the
    // side's sign, since dot(perp(d_in), d_out) equals the cross
    // product. The outer side is the side opposite the turn.
    let turn = cross(d_in, d_out);
    if side > 0.0 { turn < 0.0 } else { turn > 0.0 }
}

fn dot_polygon(center: Pt, dir: Pt, hw: f64, cap: usvg::LineCap) -> Vec<Pt> {
    match cap {
        usvg::LineCap::Round => {
            let steps = 24;
            (0..steps)
                .map(|i| {
                    let a = std::f64::consts::TAU * i as f64 / steps as f64;
                    add(center, mul((a.cos(), a.sin()), hw))
                })
                .collect()
        }
        usvg::LineCap::Square => {
            let d = if len(dir) > 0.0 {
                unit(dir)
            } else {
                (1.0, 0.0)
            };
            let n = perp(d);
            vec![
                add(center, add(mul(n, hw), mul(d, hw))),
                add(center, add(mul(n, -hw), mul(d, hw))),
                add(center, add(mul(n, -hw), mul(d, -hw))),
                add(center, add(mul(n, hw), mul(d, -hw))),
            ]
        }
        usvg::LineCap::Butt => Vec::new(),
    }
}

fn cap_points(center: Pt, dir: Pt, hw: f64, cap: usvg::LineCap, left: bool) -> Vec<Pt> {
    // Intermediate arc points for a round cap, from one side to the
    // other on the outward side of `dir`. `dir` points outward
    // from the path end (away from the interior for the end cap,
    // against the first segment for the start cap, handled by the
    // caller passing the outward direction).
    if cap != usvg::LineCap::Round {
        return Vec::new();
    }
    let n = perp(dir); // direction of travel rotated; arc passes through dir.
    // Sweep from +n_side to -n_side passing through dir.
    // For the end cap the loop goes from the left side around the
    // end to the right side; for the start cap the caller reverses.
    let from = if left { n } else { mul(n, -1.0) };
    let sign = cross(from, dir).signum();
    let sign = if sign == 0.0 { 1.0 } else { sign };
    let steps = 16;
    let a0 = from.1.atan2(from.0);
    let mut out = Vec::new();
    for i in 1..steps {
        let a = a0 + sign * std::f64::consts::PI * i as f64 / steps as f64;
        out.push(add(center, mul((a.cos(), a.sin()), hw)));
    }
    out
}

fn outline_open(pts: &[Pt], params: &StrokeParams) -> Vec<Pt> {
    let hw = params.width / 2.0;
    if pts.len() < 2 {
        return match pts.first() {
            Some(&c) => dot_polygon(c, (1.0, 0.0), hw, params.cap),
            None => Vec::new(),
        };
    }
    // Distinct points.
    let mut p: Vec<Pt> = Vec::new();
    for &q in pts {
        if p.last() != Some(&q) {
            p.push(q);
        }
    }
    if p.len() < 2 {
        return dot_polygon(p[0], (1.0, 0.0), hw, params.cap);
    }
    let dirs: Vec<Pt> = p.windows(2).map(|w| unit(sub(w[1], w[0]))).collect();

    let mut left: Vec<Pt> = Vec::new();
    let mut right: Vec<Pt> = Vec::new();

    for i in 0..p.len() {
        if i == 0 {
            let n = perp(dirs[0]);
            let ext = if params.cap == usvg::LineCap::Square {
                mul(dirs[0], -hw)
            } else {
                (0.0, 0.0)
            };
            left.push(add(add(p[0], mul(n, hw)), ext));
            right.push(add(add(p[0], mul(n, -hw)), ext));
        } else if i == p.len() - 1 {
            let n = perp(dirs[dirs.len() - 1]);
            let ext = if params.cap == usvg::LineCap::Square {
                mul(dirs[dirs.len() - 1], hw)
            } else {
                (0.0, 0.0)
            };
            left.push(add(add(p[i], mul(n, hw)), ext));
            right.push(add(add(p[i], mul(n, -hw)), ext));
        } else {
            left.extend(join_points(p[i], dirs[i - 1], dirs[i], hw, 1.0, params));
            right.extend(join_points(p[i], dirs[i - 1], dirs[i], hw, -1.0, params));
        }
    }

    // End cap: outward direction is the last segment direction.
    // The loop travels along the left side to the end, around the
    // cap to the right side, then back along the right side.
    let mut outline: Vec<Pt> = Vec::new();
    outline.extend(left.iter().copied());
    outline.extend(cap_points(
        p[p.len() - 1],
        dirs[dirs.len() - 1],
        hw,
        params.cap,
        true,
    ));
    outline.extend(right.iter().rev().copied());
    // Start cap: outward direction is against the first segment.
    // The loop has arrived at the right side start and must go
    // around to the left side start, which is outline[0].
    // cap_points sweeps from the left normal through the outward
    // direction to the right normal. The loop arrives at the right
    // side start, so reverse it to travel right, outward, left.
    let mut start_cap = cap_points(p[0], mul(dirs[0], -1.0), hw, params.cap, false);
    start_cap.reverse();
    outline.extend(start_cap);
    outline
}

fn outline_closed(pts: &[Pt], params: &StrokeParams) -> Vec<Subpath> {
    let hw = params.width / 2.0;
    let mut p: Vec<Pt> = Vec::new();
    for &q in pts {
        if p.last() != Some(&q) {
            p.push(q);
        }
    }
    // Drop a duplicated closing point.
    if p.len() > 2 && p.first() == p.last() {
        p.pop();
    }
    if p.len() < 3 {
        let mut out = Vec::new();
        if p.len() >= 2 {
            let o = outline_open(&p, params);
            if o.len() >= 2 {
                out.push(Subpath {
                    points: o,
                    closed: true,
                });
            }
        }
        return out;
    }
    let n = p.len();
    let mut left: Vec<Pt> = Vec::new();
    let mut right: Vec<Pt> = Vec::new();
    for i in 0..n {
        let prev = p[(i + n - 1) % n];
        let next = p[(i + 1) % n];
        let d_in = unit(sub(p[i], prev));
        let d_out = unit(sub(next, p[i]));
        left.extend(join_points(p[i], d_in, d_out, hw, 1.0, params));
        right.extend(join_points(p[i], d_in, d_out, hw, -1.0, params));
    }
    let mut out = Vec::new();
    if left.len() >= 2 {
        out.push(Subpath {
            points: left,
            closed: true,
        });
    }
    if right.len() >= 2 {
        right.reverse();
        out.push(Subpath {
            points: right,
            closed: true,
        });
    }
    out
}

enum Piece {
    Line(Vec<Pt>),
    Dot(Pt, Pt),
}

fn dash_pieces(pts: &[Pt], closed: bool, params: &StrokeParams) -> Vec<Piece> {
    let Some(dasharray) = &params.dasharray else {
        return Vec::new();
    };
    let mut pattern: Vec<f64> = dasharray
        .iter()
        .map(|v| f64::from(*v))
        .filter(|v| *v >= 0.0)
        .collect();
    if pattern.is_empty() {
        return Vec::new();
    }
    if pattern.len() % 2 == 1 {
        let dup = pattern.clone();
        pattern.extend(dup);
    }
    let total: f64 = pattern.iter().sum();
    if total <= 0.0 {
        return Vec::new();
    }

    let mut line_pts: Vec<Pt> = pts.to_vec();
    if closed && line_pts.len() > 2 {
        if line_pts.first() == line_pts.last() {
            // Already closed by repetition.
        } else {
            line_pts.push(line_pts[0]);
        }
    }
    // Segments with at least one distinct endpoint move.
    let mut segs: Vec<(Pt, Pt, f64, Pt)> = Vec::new();
    for w in line_pts.windows(2) {
        let l = len(sub(w[1], w[0]));
        if l > 0.0 {
            segs.push((w[0], w[1], l, unit(sub(w[1], w[0]))));
        }
    }
    if segs.is_empty() {
        return match pts.first() {
            Some(&c) => vec![Piece::Dot(c, (1.0, 0.0))],
            None => Vec::new(),
        };
    }

    // Starting pattern position from the offset.
    let mut phase = f64::from(params.dashoffset).rem_euclid(total);
    let mut pat_i = 0usize;
    while pat_i + 1 < pattern.len() && phase >= pattern[pat_i] {
        phase -= pattern[pat_i];
        pat_i += 1;
    }
    let mut pat_remain = pattern[pat_i] - phase;

    let mut pieces: Vec<Piece> = Vec::new();
    let mut current: Option<Vec<Pt>> = Vec::new().into();
    let mut seg_i = 0usize;
    let mut along = 0.0f64;

    let at = |seg_i: usize, along: f64, segs: &[(Pt, Pt, f64, Pt)]| -> Pt {
        let s = &segs[seg_i];
        add(s.0, mul(s.3, along))
    };

    let mut guard = 0usize;
    while seg_i < segs.len() {
        guard += 1;
        if guard > 10_000_000 {
            break;
        }
        // Advance through zero-length pattern entries, emitting
        // dots for zero-length on entries.
        while pat_remain <= 0.0 {
            let is_on = pat_i % 2 == 0;
            if is_on && pattern[pat_i] == 0.0 {
                let pos = at(seg_i, along, &segs);
                pieces.push(Piece::Dot(pos, segs[seg_i].3));
            }
            pat_i = (pat_i + 1) % pattern.len();
            pat_remain = pattern[pat_i];
            if pat_remain <= 0.0 {
                // Avoid spinning when the rest of the cycle is
                // also zero at this same spot; the positive entry
                // will be reached within one cycle.
                continue;
            }
            break;
        }
        if pat_remain <= 0.0 {
            break;
        }
        let on = pat_i % 2 == 0;
        let seg_remain = segs[seg_i].2 - along;
        let step = pat_remain.min(seg_remain);
        if step <= 0.0 {
            seg_i += 1;
            along = 0.0;
            continue;
        }
        if on {
            let start = at(seg_i, along, &segs);
            let end = at(seg_i, along + step, &segs);
            let cur = current.get_or_insert_with(Vec::new);
            if cur.last() != Some(&start) {
                cur.push(start);
            }
            if cur.last() != Some(&end) {
                cur.push(end);
            }
        }
        along += step;
        pat_remain -= step;
        if along >= segs[seg_i].2 - 1e-12 {
            seg_i += 1;
            along = 0.0;
        }
        if pat_remain <= 1e-12 {
            pat_remain = 0.0;
            if !on {
                if let Some(cur) = current.take() {
                    if cur.len() >= 2 {
                        pieces.push(Piece::Line(cur));
                    }
                }
            }
        }
    }
    if let Some(cur) = current.take() {
        if cur.len() >= 2 {
            pieces.push(Piece::Line(cur));
        }
    }
    pieces
}

/// Convert flattened user-space subpaths into stroke outline
/// polygons, still in user space.
pub fn stroke_to_polygons(subs: &[Subpath], params: &StrokeParams) -> Vec<Subpath> {
    let mut out = Vec::new();
    for sub in subs {
        if sub.points.is_empty() {
            continue;
        }
        if params.dasharray.as_ref().is_some_and(|d| !d.is_empty()) {
            let pieces = dash_pieces(&sub.points, sub.closed, params);
            if pieces.is_empty() {
                continue;
            }
            for piece in pieces {
                match piece {
                    Piece::Line(pts) => {
                        let outline = outline_open(&pts, params);
                        if outline.len() >= 2 {
                            out.push(Subpath {
                                points: outline,
                                closed: true,
                            });
                        }
                    }
                    Piece::Dot(c, dir) => {
                        let outline = dot_polygon(c, dir, params.width / 2.0, params.cap);
                        if outline.len() >= 2 {
                            out.push(Subpath {
                                points: outline,
                                closed: true,
                            });
                        }
                    }
                }
            }
            continue;
        }
        if sub.closed {
            out.extend(outline_closed(&sub.points, params));
        } else {
            let outline = outline_open(&sub.points, params);
            if outline.len() >= 2 {
                out.push(Subpath {
                    points: outline,
                    closed: true,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> StrokeParams {
        StrokeParams {
            width: 2.0,
            cap: usvg::LineCap::Butt,
            join: usvg::LineJoin::Miter,
            miterlimit: 4.0,
            dasharray: None,
            dashoffset: 0.0,
        }
    }

    #[test]
    fn horizontal_line_outline() {
        let subs = vec![Subpath {
            points: vec![(0.0, 0.0), (10.0, 0.0)],
            closed: false,
        }];
        let out = stroke_to_polygons(&subs, &params());
        assert_eq!(out.len(), 1);
        let pts = &out[0].points;
        assert!(pts.contains(&(0.0, -1.0)));
        assert!(pts.contains(&(0.0, 1.0)));
        assert!(pts.contains(&(10.0, -1.0)));
        assert!(pts.contains(&(10.0, 1.0)));
    }

    #[test]
    fn closed_rect_has_outer_and_inner_loops() {
        let subs = vec![Subpath {
            points: vec![
                (0.0, 0.0),
                (10.0, 0.0),
                (10.0, 10.0),
                (0.0, 10.0),
                (0.0, 0.0),
            ],
            closed: true,
        }];
        let out = stroke_to_polygons(&subs, &params());
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn dash_splits_line() {
        let mut p = params();
        p.dasharray = Some(vec![2.0, 2.0]);
        let subs = vec![Subpath {
            points: vec![(0.0, 0.0), (10.0, 0.0)],
            closed: false,
        }];
        let out = stroke_to_polygons(&subs, &p);
        // Dashes covering [0,2], [4,6], [8,10].
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn square_cap_extends() {
        let mut p = params();
        p.cap = usvg::LineCap::Square;
        let subs = vec![Subpath {
            points: vec![(0.0, 0.0), (10.0, 0.0)],
            closed: false,
        }];
        let out = stroke_to_polygons(&subs, &p);
        let pts = &out[0].points;
        assert!(pts.contains(&(-1.0, -1.0)), "pts {pts:?}");
        assert!(pts.contains(&(11.0, 1.0)));
    }
}
