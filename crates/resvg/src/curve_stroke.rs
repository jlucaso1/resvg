// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Curve stroking following the Skia stroke algorithm (SkStroke)
// as implemented by the tiny-skia-path stroker, reimplemented
// against fork-owned point types. The previous backend stroked
// flattened polylines. This stroker works on the original
// segments, so curved stroke outlines match the reference
// geometry, including its quad and cubic offset approximations.

use std::ops::{Add, Mul, Neg, Sub};

const SCALAR_NEARLY_ZERO: f32 = 1.0 / (1 << 12) as f32;
const SCALAR_ROOT_2_OVER_2: f32 = 0.707106781;
const FLOAT_PI: f32 = 3.14159265;

trait StrokeScalar: Copy {
    fn half(self) -> Self;
    fn sqr(self) -> Self;
    fn invert(self) -> Self;
    fn bound(self, min: Self, max: Self) -> Self;
    fn is_nearly_zero(self) -> bool;
    fn is_nearly_zero_within_tolerance(self, tolerance: Self) -> bool;
}

impl StrokeScalar for f32 {
    fn half(self) -> f32 {
        self * 0.5
    }

    fn sqr(self) -> f32 {
        self * self
    }

    fn invert(self) -> f32 {
        1.0 / self
    }

    fn bound(self, min: f32, max: f32) -> f32 {
        max.min(self).max(min)
    }

    fn is_nearly_zero(self) -> bool {
        self.is_nearly_zero_within_tolerance(SCALAR_NEARLY_ZERO)
    }

    fn is_nearly_zero_within_tolerance(self, tolerance: f32) -> bool {
        self.abs() <= tolerance
    }
}

/// A value clamped to 0..=1.
#[derive(Copy, Clone, Default, Debug, PartialEq)]
struct NF(f32);

impl NF {
    const ZERO: Self = NF(0.0);
    const ONE: Self = NF(1.0);

    fn new(v: f32) -> Option<Self> {
        if v.is_finite() && (0.0..=1.0).contains(&v) {
            Some(NF(v))
        } else {
            None
        }
    }

    fn new_clamped(v: f32) -> Self {
        NF(v.bound(0.0, 1.0))
    }

    fn get(self) -> f32 {
        self.0
    }
}

impl PartialOrd for NF {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(
            self.0
                .partial_cmp(&other.0)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    }
}

/// A value strictly inside 0..1.
#[derive(Copy, Clone, Default, Debug, PartialEq)]
struct NFE(f32);

impl NFE {
    const ANY: Self = Self::HALF;
    const HALF: Self = NFE(0.5);

    fn new(n: f32) -> Option<Self> {
        if n > 0.0 && n < 1.0 && n.is_finite() {
            Some(NFE(n))
        } else {
            None
        }
    }

    fn new_bounded(n: f32) -> Self {
        NFE(n.bound(f32::EPSILON, 1.0 - f32::EPSILON))
    }

    fn get(self) -> f32 {
        self.0
    }

    fn to_normalized(self) -> NF {
        NF(self.0)
    }
}

#[derive(Copy, Clone, Default, Debug, PartialEq)]
struct Pt {
    x: f32,
    y: f32,
}

impl Pt {
    fn from_xy(x: f32, y: f32) -> Self {
        Pt { x, y }
    }

    fn zero() -> Self {
        Pt { x: 0.0, y: 0.0 }
    }

    fn is_zero(&self) -> bool {
        self.x == 0.0 && self.y == 0.0
    }

    fn is_finite(&self) -> bool {
        (self.x * self.y).is_finite()
    }

    fn almost_equal(&self, other: Pt) -> bool {
        !(*self - other).can_normalize()
    }

    fn equals_within_tolerance(&self, other: Pt, tolerance: f32) -> bool {
        (self.x - other.x).is_nearly_zero_within_tolerance(tolerance)
            && (self.y - other.y).is_nearly_zero_within_tolerance(tolerance)
    }

    fn normalize(&mut self) -> bool {
        self.set_length_from(self.x, self.y, 1.0)
    }

    fn set_normalize(&mut self, x: f32, y: f32) -> bool {
        self.set_length_from(x, y, 1.0)
    }

    fn can_normalize(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && (self.x != 0.0 || self.y != 0.0)
    }

    fn length(&self) -> f32 {
        let mag2 = self.x * self.x + self.y * self.y;
        if mag2.is_finite() {
            mag2.sqrt()
        } else {
            let xx = f64::from(self.x);
            let yy = f64::from(self.y);
            (xx * xx + yy * yy).sqrt() as f32
        }
    }

    fn set_length(&mut self, length: f32) -> bool {
        self.set_length_from(self.x, self.y, length)
    }

    fn set_length_from(&mut self, x: f32, y: f32, length: f32) -> bool {
        set_point_length(self, x, y, length)
    }

    fn dot(&self, other: Pt) -> f32 {
        self.x * other.x + self.y * other.y
    }

    fn cross(&self, other: Pt) -> f32 {
        self.x * other.y - self.y * other.x
    }

    fn distance_to_sqd(&self, pt: Pt) -> f32 {
        let dx = self.x - pt.x;
        let dy = self.y - pt.y;
        dx * dx + dy * dy
    }

    fn length_sqd(&self) -> f32 {
        self.dot(*self)
    }

    fn scale(&mut self, scale: f32) {
        self.x *= scale;
        self.y *= scale;
    }

    fn scaled(&self, scale: f32) -> Self {
        Pt::from_xy(self.x * scale, self.y * scale)
    }

    fn swap_coords(&mut self) {
        std::mem::swap(&mut self.x, &mut self.y);
    }

    fn rotate_cw(&mut self) {
        self.swap_coords();
        self.x = -self.x;
    }

    fn rotate_ccw(&mut self) {
        self.swap_coords();
        self.y = -self.y;
    }
}

fn set_point_length(pt: &mut Pt, mut x: f32, mut y: f32, length: f32) -> bool {
    let xx = f64::from(x);
    let yy = f64::from(y);
    let dmag = (xx * xx + yy * yy).sqrt();
    let dscale = f64::from(length) / dmag;
    x *= dscale as f32;
    y *= dscale as f32;

    if !x.is_finite() || !y.is_finite() || (x == 0.0 && y == 0.0) {
        *pt = Pt::zero();
        return false;
    }

    *pt = Pt::from_xy(x, y);
    true
}

impl Neg for Pt {
    type Output = Pt;

    fn neg(self) -> Pt {
        Pt {
            x: -self.x,
            y: -self.y,
        }
    }
}

impl Add for Pt {
    type Output = Pt;

    fn add(self, other: Pt) -> Pt {
        Pt::from_xy(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Pt {
    type Output = Pt;

    fn sub(self, other: Pt) -> Pt {
        Pt::from_xy(self.x - other.x, self.y - other.y)
    }
}

impl Mul<Pt> for Pt {
    type Output = Pt;

    fn mul(self, other: Pt) -> Pt {
        Pt::from_xy(self.x * other.x, self.y * other.y)
    }
}

impl Mul<f32> for Pt {
    type Output = Pt;

    fn mul(self, scale: f32) -> Pt {
        Pt::from_xy(self.x * scale, self.y * scale)
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Seg {
    MoveTo(Pt),
    LineTo(Pt),
    QuadTo(Pt, Pt),
    CubicTo(Pt, Pt, Pt),
    Close,
}

#[derive(Clone)]
struct SegIter<'a> {
    segs: &'a [Seg],
    verb_index: usize,
    is_auto_close: bool,
    last_move_to: Pt,
    last_point: Pt,
}

impl<'a> SegIter<'a> {
    fn new(segs: &'a [Seg]) -> Self {
        SegIter {
            segs,
            verb_index: 0,
            is_auto_close: false,
            last_move_to: Pt::zero(),
            last_point: Pt::zero(),
        }
    }

    fn auto_close(&mut self) -> Seg {
        if self.is_auto_close && self.last_point != self.last_move_to {
            self.verb_index -= 1;
            Seg::LineTo(self.last_move_to)
        } else {
            Seg::Close
        }
    }

    fn next_verb(&self) -> Option<Verb> {
        self.segs.get(self.verb_index).map(|seg| match seg {
            Seg::MoveTo(_) => Verb::Move,
            Seg::LineTo(_) => Verb::Line,
            Seg::QuadTo(_, _) => Verb::Quad,
            Seg::CubicTo(_, _, _) => Verb::Cubic,
            Seg::Close => Verb::Close,
        })
    }

    fn has_valid_tangent(&self) -> bool {
        let mut iter = self.clone();
        while let Some(segment) = iter.next() {
            match segment {
                Seg::MoveTo(_) => return false,
                Seg::LineTo(p) => {
                    if iter.last_point == p {
                        continue;
                    }
                    return true;
                }
                Seg::QuadTo(p1, p2) => {
                    if iter.last_point == p1 && iter.last_point == p2 {
                        continue;
                    }
                    return true;
                }
                Seg::CubicTo(p1, p2, p3) => {
                    if iter.last_point == p1 && iter.last_point == p2 && iter.last_point == p3 {
                        continue;
                    }
                    return true;
                }
                Seg::Close => return false,
            }
        }
        false
    }
}

impl Iterator for SegIter<'_> {
    type Item = Seg;

    fn next(&mut self) -> Option<Seg> {
        if self.verb_index < self.segs.len() {
            let seg = self.segs[self.verb_index];
            self.verb_index += 1;
            match seg {
                Seg::MoveTo(p) => {
                    self.last_move_to = p;
                    self.last_point = p;
                    Some(seg)
                }
                Seg::LineTo(p) => {
                    self.last_point = p;
                    Some(seg)
                }
                Seg::QuadTo(_, p2) => {
                    self.last_point = p2;
                    Some(seg)
                }
                Seg::CubicTo(_, _, p3) => {
                    self.last_point = p3;
                    Some(seg)
                }
                Seg::Close => {
                    let seg = self.auto_close();
                    self.last_point = self.last_move_to;
                    Some(seg)
                }
            }
        } else {
            None
        }
    }
}

#[derive(Copy, Clone, PartialEq, Debug)]
enum Verb {
    Move,
    Line,
    Quad,
    Cubic,
    Close,
}

#[derive(Default)]
struct Builder {
    verbs: Vec<Verb>,
    points: Vec<Pt>,
    last_move_to_index: usize,
    move_to_required: bool,
}

impl Builder {
    fn new() -> Self {
        Builder {
            move_to_required: true,
            ..Builder::default()
        }
    }

    fn clear(&mut self) {
        self.verbs.clear();
        self.points.clear();
        self.last_move_to_index = 0;
        self.move_to_required = true;
    }

    fn is_empty(&self) -> bool {
        self.verbs.is_empty()
    }

    fn move_to(&mut self, x: f32, y: f32) {
        if let Some(Verb::Move) = self.verbs.last() {
            let last_idx = self.points.len() - 1;
            self.points[last_idx] = Pt::from_xy(x, y);
        } else {
            self.last_move_to_index = self.points.len();
            self.move_to_required = false;
            self.verbs.push(Verb::Move);
            self.points.push(Pt::from_xy(x, y));
        }
    }

    fn inject_move_to_if_needed(&mut self) {
        if self.move_to_required {
            match self.points.get(self.last_move_to_index).copied() {
                Some(p) => self.move_to(p.x, p.y),
                None => self.move_to(0.0, 0.0),
            }
        }
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.inject_move_to_if_needed();
        self.verbs.push(Verb::Line);
        self.points.push(Pt::from_xy(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.inject_move_to_if_needed();
        self.verbs.push(Verb::Quad);
        self.points.push(Pt::from_xy(x1, y1));
        self.points.push(Pt::from_xy(x, y));
    }

    fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.inject_move_to_if_needed();
        self.verbs.push(Verb::Cubic);
        self.points.push(Pt::from_xy(x1, y1));
        self.points.push(Pt::from_xy(x2, y2));
        self.points.push(Pt::from_xy(x, y));
    }

    fn conic_to(&mut self, x1: f32, y1: f32, x: f32, y: f32, weight: f32) {
        if !(weight > 0.0) {
            self.line_to(x, y);
        } else if !weight.is_finite() {
            self.line_to(x1, y1);
            self.line_to(x, y);
        } else if weight == 1.0 {
            self.quad_to(x1, y1, x, y);
        } else {
            self.inject_move_to_if_needed();
            let last = self.last_point().unwrap();
            let quadder =
                AutoConicToQuads::compute(last, Pt::from_xy(x1, y1), Pt::from_xy(x, y), weight);
            if let Some(quadder) = quadder {
                let mut offset = 1;
                for _ in 0..quadder.len {
                    let pt1 = quadder.points[offset];
                    let pt2 = quadder.points[offset + 1];
                    self.quad_to(pt1.x, pt1.y, pt2.x, pt2.y);
                    offset += 2;
                }
            }
        }
    }

    fn conic_points_to(&mut self, pt1: Pt, pt2: Pt, weight: f32) {
        self.conic_to(pt1.x, pt1.y, pt2.x, pt2.y, weight);
    }

    fn quad_to_pt(&mut self, p1: Pt, p2: Pt) {
        self.quad_to(p1.x, p1.y, p2.x, p2.y);
    }

    fn cubic_to_pt(&mut self, p1: Pt, p2: Pt, p3: Pt) {
        self.cubic_to(p1.x, p1.y, p2.x, p2.y, p3.x, p3.y);
    }

    fn close(&mut self) {
        if !self.verbs.is_empty() && self.verbs.last() != Some(&Verb::Close) {
            self.verbs.push(Verb::Close);
        }
        self.move_to_required = true;
    }

    fn last_point(&self) -> Option<Pt> {
        self.points.last().copied()
    }

    fn set_last_point(&mut self, pt: Pt) {
        match self.points.last_mut() {
            Some(last) => *last = pt,
            None => self.move_to(pt.x, pt.y),
        }
    }

    fn is_zero_length_since_point(&self, start_pt_index: usize) -> bool {
        let count = self.points.len() - start_pt_index;
        if count < 2 {
            return true;
        }
        let first = self.points[start_pt_index];
        for i in 1..count {
            if first != self.points[start_pt_index + i] {
                return false;
            }
        }
        true
    }

    fn push_oval(&mut self, left: f32, top: f32, right: f32, bottom: f32) {
        let cx = left.half() + right.half();
        let cy = top.half() + bottom.half();
        let oval_points = [
            Pt::from_xy(cx, bottom),
            Pt::from_xy(left, cy),
            Pt::from_xy(cx, top),
            Pt::from_xy(right, cy),
        ];
        let rect_points = [
            Pt::from_xy(right, bottom),
            Pt::from_xy(left, bottom),
            Pt::from_xy(left, top),
            Pt::from_xy(right, top),
        ];
        self.move_to(oval_points[3].x, oval_points[3].y);
        for (p1, p2) in rect_points.iter().zip(oval_points.iter()) {
            self.conic_points_to(*p1, *p2, SCALAR_ROOT_2_OVER_2);
        }
        self.close();
    }

    fn push_circle(&mut self, x: f32, y: f32, r: f32) {
        if let Some(rect) = usvg::Rect::from_xywh(x - r, y - r, r + r, r + r) {
            self.push_oval(rect.left(), rect.top(), rect.right(), rect.bottom());
        }
    }

    fn push_path_builder(&mut self, other: &Builder) {
        if other.is_empty() {
            return;
        }
        if self.last_move_to_index != 0 {
            self.last_move_to_index = self.points.len() + other.last_move_to_index;
        }
        self.verbs.extend_from_slice(&other.verbs);
        self.points.extend_from_slice(&other.points);
    }

    fn reverse_path_to(&mut self, other: &Builder) {
        if other.is_empty() {
            return;
        }
        debug_assert_eq!(other.verbs[0], Verb::Move);
        let mut points_offset = other.points.len() - 1;
        for verb in other.verbs.iter().rev() {
            match verb {
                Verb::Move => break,
                Verb::Line => {
                    let pt = other.points[points_offset - 1];
                    points_offset -= 1;
                    self.line_to(pt.x, pt.y);
                }
                Verb::Quad => {
                    let pt1 = other.points[points_offset - 1];
                    let pt2 = other.points[points_offset - 2];
                    points_offset -= 2;
                    self.quad_to(pt1.x, pt1.y, pt2.x, pt2.y);
                }
                Verb::Cubic => {
                    let pt1 = other.points[points_offset - 1];
                    let pt2 = other.points[points_offset - 2];
                    let pt3 = other.points[points_offset - 3];
                    points_offset -= 3;
                    self.cubic_to(pt1.x, pt1.y, pt2.x, pt2.y, pt3.x, pt3.y);
                }
                Verb::Close => {}
            }
        }
    }

    fn finish_segments(&self) -> Vec<Seg> {
        let mut out = Vec::new();
        let mut idx = 0usize;
        for verb in &self.verbs {
            match verb {
                Verb::Move => {
                    out.push(Seg::MoveTo(self.points[idx]));
                    idx += 1;
                }
                Verb::Line => {
                    out.push(Seg::LineTo(self.points[idx]));
                    idx += 1;
                }
                Verb::Quad => {
                    out.push(Seg::QuadTo(self.points[idx], self.points[idx + 1]));
                    idx += 2;
                }
                Verb::Cubic => {
                    out.push(Seg::CubicTo(
                        self.points[idx],
                        self.points[idx + 1],
                        self.points[idx + 2],
                    ));
                    idx += 3;
                }
                Verb::Close => out.push(Seg::Close),
            }
        }
        out
    }
}

fn interp(v0: Pt, v1: Pt, t: f32) -> Pt {
    v0 + (v1 - v0) * t
}

fn times_2(value: Pt) -> Pt {
    value + value
}

#[derive(Clone, Copy, Default)]
struct QuadCoeff {
    a: Pt,
    b: Pt,
    c: Pt,
}

impl QuadCoeff {
    fn from_points(points: &[Pt; 3]) -> Self {
        let c = points[0];
        let b = times_2(points[1] - c);
        let a = points[2] - times_2(points[1]) + c;
        QuadCoeff { a, b, c }
    }

    fn eval(&self, t: f32) -> Pt {
        (self.a * t + self.b) * t + self.c
    }
}

#[derive(Clone, Copy, Default)]
struct CubicCoeff {
    a: Pt,
    b: Pt,
    c: Pt,
    d: Pt,
}

impl CubicCoeff {
    fn from_points(points: &[Pt; 4]) -> Self {
        let (p0, p1, p2, p3) = (points[0], points[1], points[2], points[3]);
        CubicCoeff {
            a: p3 + (p1 - p2) * 3.0 - p0,
            b: (p2 - times_2(p1) + p0) * 3.0,
            c: (p1 - p0) * 3.0,
            d: p0,
        }
    }

    fn eval(&self, t: f32) -> Pt {
        ((self.a * t + self.b) * t + self.c) * t + self.d
    }
}

fn new_t_values() -> [NFE; 3] {
    [NFE::ANY; 3]
}

fn find_unit_quad_roots(a: f32, b: f32, c: f32, roots: &mut [NFE; 3]) -> usize {
    if a == 0.0 {
        if let Some(r) = valid_unit_divide(-c, b) {
            roots[0] = r;
            return 1;
        } else {
            return 0;
        }
    }

    let mut dr = f64::from(b) * f64::from(b) - 4.0 * f64::from(a) * f64::from(c);
    if dr < 0.0 {
        return 0;
    }
    dr = dr.sqrt();
    let r = dr as f32;
    if !r.is_finite() {
        return 0;
    }

    let q = if b < 0.0 {
        -(b - r) / 2.0
    } else {
        -(b + r) / 2.0
    };

    let mut roots_offset = 0;
    if let Some(r) = valid_unit_divide(q, a) {
        roots[roots_offset] = r;
        roots_offset += 1;
    }
    if let Some(r) = valid_unit_divide(c, q) {
        roots[roots_offset] = r;
        roots_offset += 1;
    }

    if roots_offset == 2 {
        if roots[0].get() > roots[1].get() {
            roots.swap(0, 1);
        } else if roots[0] == roots[1] {
            roots_offset -= 1;
        }
    }
    roots_offset
}

fn chop_quad_at(src: &[Pt], t: NFE, dst: &mut [Pt; 5]) {
    let (p0, p1, p2) = (src[0], src[1], src[2]);
    let tt = t.get();
    let p01 = interp(p0, p1, tt);
    let p12 = interp(p1, p2, tt);
    dst[0] = p0;
    dst[1] = p01;
    dst[2] = interp(p01, p12, tt);
    dst[3] = p12;
    dst[4] = p2;
}

fn chop_cubic_at2(src: &[Pt; 4], t: NFE, dst: &mut [Pt]) {
    let tt = t.get();
    let ab = interp(src[0], src[1], tt);
    let bc = interp(src[1], src[2], tt);
    let cd = interp(src[2], src[3], tt);
    let abc = interp(ab, bc, tt);
    let bcd = interp(bc, cd, tt);
    let abcd = interp(abc, bcd, tt);
    dst[0] = src[0];
    dst[1] = ab;
    dst[2] = abc;
    dst[3] = abcd;
    dst[4] = bcd;
    dst[5] = cd;
    dst[6] = src[3];
}

fn valid_unit_divide(mut num_val: f32, mut denom: f32) -> Option<NFE> {
    if num_val < 0.0 {
        num_val = -num_val;
        denom = -denom;
    }
    if denom == 0.0 || num_val == 0.0 || num_val >= denom {
        return None;
    }
    NFE::new(num_val / denom)
}

fn find_quad_max_curvature(src: &[Pt; 3]) -> NF {
    let ax = src[1].x - src[0].x;
    let ay = src[1].y - src[0].y;
    let bx = src[0].x - src[1].x - src[1].x + src[2].x;
    let by = src[0].y - src[1].y - src[1].y + src[2].y;

    let mut num_val = -(ax * bx + ay * by);
    let mut denom = bx * bx + by * by;
    if denom < 0.0 {
        num_val = -num_val;
        denom = -denom;
    }

    if num_val <= 0.0 {
        return NF::ZERO;
    }
    if num_val >= denom {
        return NF::ONE;
    }
    NF::new(num_val / denom).unwrap()
}

fn eval_quad_at(src: &[Pt; 3], t: NF) -> Pt {
    QuadCoeff::from_points(src).eval(t.get())
}

fn eval_quad_tangent_at(src: &[Pt; 3], tol: NF) -> Pt {
    if (tol == NF::ZERO && src[0] == src[1]) || (tol == NF::ONE && src[1] == src[2]) {
        return src[2] - src[0];
    }
    let b = src[1] - src[0];
    let a = src[2] - src[1] - b;
    let t = a * tol.get() + b;
    times_2(t)
}

fn find_cubic_max_curvature<'a>(src: &[Pt; 4], t_values: &'a mut [NF; 3]) -> &'a [NF] {
    let mut coeff_x = formulate_f1_dot_f2(&[src[0].x, src[1].x, src[2].x, src[3].x]);
    let coeff_y = formulate_f1_dot_f2(&[src[0].y, src[1].y, src[2].y, src[3].y]);
    for i in 0..4 {
        coeff_x[i] += coeff_y[i];
    }
    let len = solve_cubic_poly(&coeff_x, t_values);
    &t_values[0..len]
}

fn formulate_f1_dot_f2(src: &[f32; 4]) -> [f32; 4] {
    let a = src[1] - src[0];
    let b = src[2] - 2.0 * src[1] + src[0];
    let c = src[3] + 3.0 * (src[1] - src[2]) - src[0];
    [c * c, 3.0 * b * c, 2.0 * b * b + c * a, a * b]
}

fn solve_cubic_poly(coeff: &[f32; 4], t_values: &mut [NF; 3]) -> usize {
    if coeff[0].is_nearly_zero() {
        let mut tmp_t = new_t_values();
        let count = find_unit_quad_roots(coeff[1], coeff[2], coeff[3], &mut tmp_t);
        for i in 0..count {
            t_values[i] = tmp_t[i].to_normalized();
        }
        return count;
    }

    let inva = coeff[0].invert();
    let a = coeff[1] * inva;
    let b = coeff[2] * inva;
    let c = coeff[3] * inva;

    let q = (a * a - b * 3.0) / 9.0;
    let r = (2.0 * a * a * a - 9.0 * a * b + 27.0 * c) / 54.0;

    let q3 = q * q * q;
    let r2_minus_q3 = r * r - q3;
    let adiv3 = a / 3.0;

    if r2_minus_q3 < 0.0 {
        let theta = (r / q3.sqrt()).bound(-1.0, 1.0).acos();
        let neg2_root_q = -2.0 * q.sqrt();

        t_values[0] = NF::new_clamped(neg2_root_q * (theta / 3.0).cos() - adiv3);
        t_values[1] = NF::new_clamped(neg2_root_q * ((theta + 2.0 * FLOAT_PI) / 3.0).cos() - adiv3);
        t_values[2] = NF::new_clamped(neg2_root_q * ((theta - 2.0 * FLOAT_PI) / 3.0).cos() - adiv3);

        sort_array3(t_values);
        collapse_duplicates3(t_values)
    } else {
        let mut a = r.abs() + r2_minus_q3.sqrt();
        a = scalar_cube_root(a);
        if r > 0.0 {
            a = -a;
        }
        if a != 0.0 {
            a += q / a;
        }
        t_values[0] = NF::new_clamped(a - adiv3);
        1
    }
}

fn sort_array3(array: &mut [NF; 3]) {
    if array[0] > array[1] {
        array.swap(0, 1);
    }
    if array[1] > array[2] {
        array.swap(1, 2);
    }
    if array[0] > array[1] {
        array.swap(0, 1);
    }
}

fn collapse_duplicates3(array: &mut [NF; 3]) -> usize {
    let mut len = 3;
    if array[1] == array[2] {
        len = 2;
    }
    if array[0] == array[1] {
        len = 1;
    }
    len
}

fn scalar_cube_root(x: f32) -> f32 {
    x.powf(0.3333333)
}

fn eval_cubic_pos_at(src: &[Pt; 4], t: NF) -> Pt {
    CubicCoeff::from_points(src).eval(t.get())
}

fn eval_cubic_tangent_at(src: &[Pt; 4], t: NF) -> Pt {
    if (t.get() == 0.0 && src[0] == src[1]) || (t.get() == 1.0 && src[2] == src[3]) {
        let mut tangent = if t.get() == 0.0 {
            src[2] - src[0]
        } else {
            src[3] - src[1]
        };
        if tangent.x == 0.0 && tangent.y == 0.0 {
            tangent = src[3] - src[0];
        }
        tangent
    } else {
        eval_cubic_derivative(src, t)
    }
}

fn eval_cubic_derivative(src: &[Pt; 4], t: NF) -> Pt {
    let coeff = QuadCoeff {
        a: src[3] + (src[1] - src[2]) * 3.0 - src[0],
        b: times_2(src[2] - times_2(src[1]) + src[0]),
        c: src[1] - src[0],
    };
    coeff.eval(t.get())
}

fn find_cubic_inflections<'a>(src: &[Pt; 4], t_values: &'a mut [NFE; 3]) -> &'a [NFE] {
    let ax = src[1].x - src[0].x;
    let ay = src[1].y - src[0].y;
    let bx = src[2].x - 2.0 * src[1].x + src[0].x;
    let by = src[2].y - 2.0 * src[1].y + src[0].y;
    let cx = src[3].x + 3.0 * (src[1].x - src[2].x) - src[0].x;
    let cy = src[3].y + 3.0 * (src[1].y - src[2].y) - src[0].y;

    let len = find_unit_quad_roots(
        bx * cy - by * cx,
        ax * cy - ay * cx,
        ax * by - ay * bx,
        t_values,
    );
    &t_values[0..len]
}

fn find_cubic_cusp(src: &[Pt; 4]) -> Option<NFE> {
    if src[0] == src[1] {
        return None;
    }
    if src[2] == src[3] {
        return None;
    }
    if on_same_side(src, 0, 2) || on_same_side(src, 2, 0) {
        return None;
    }
    let mut t_values = [NF::ZERO; 3];
    let max_curvature = find_cubic_max_curvature(src, &mut t_values).to_vec();
    for test_t in max_curvature {
        if 0.0 >= test_t.get() || test_t.get() >= 1.0 {
            continue;
        }
        let d_pt = eval_cubic_derivative(src, test_t);
        let d_pt_magnitude = d_pt.length_sqd();
        let precision = calc_cubic_precision(src);
        if d_pt_magnitude < precision {
            return Some(NFE::new_bounded(test_t.get()));
        }
    }
    None
}

fn on_same_side(src: &[Pt; 4], test_index: usize, line_index: usize) -> bool {
    let origin = src[line_index];
    let line = src[line_index + 1] - origin;
    let mut crosses = [0.0, 0.0];
    for index in 0..2 {
        let test_line = src[test_index + index] - origin;
        crosses[index] = line.cross(test_line);
    }
    crosses[0] * crosses[1] >= 0.0
}

fn calc_cubic_precision(src: &[Pt; 4]) -> f32 {
    (src[1].distance_to_sqd(src[0])
        + src[2].distance_to_sqd(src[1])
        + src[3].distance_to_sqd(src[2]))
        * 1e-8
}

#[derive(Copy, Clone, PartialEq, Debug)]
enum PathDirection {
    CW,
    CCW,
}

#[derive(Copy, Clone, Default, Debug)]
struct Conic {
    points: [Pt; 3],
    weight: f32,
}

impl Conic {
    fn new(pt0: Pt, pt1: Pt, pt2: Pt, weight: f32) -> Self {
        Conic {
            points: [pt0, pt1, pt2],
            weight,
        }
    }

    fn from_points(points: &[Pt], weight: f32) -> Self {
        Conic {
            points: [points[0], points[1], points[2]],
            weight,
        }
    }

    fn compute_quad_pow2(&self, tolerance: f32) -> Option<u8> {
        if tolerance < 0.0 || !tolerance.is_finite() {
            return None;
        }
        if !self.points[0].is_finite() || !self.points[1].is_finite() || !self.points[2].is_finite()
        {
            return None;
        }
        const MAX_CONIC_TO_QUAD_POW2: usize = 4;
        let a = self.weight - 1.0;
        let k = a / (4.0 * (2.0 + a));
        let x = k * (self.points[0].x - 2.0 * self.points[1].x + self.points[2].x);
        let y = k * (self.points[0].y - 2.0 * self.points[1].y + self.points[2].y);

        let mut error = (x * x + y * y).sqrt();
        let mut pow2 = 0;
        for _ in 0..MAX_CONIC_TO_QUAD_POW2 {
            if error <= tolerance {
                break;
            }
            error *= 0.25;
            pow2 += 1;
        }
        Some(pow2.max(1))
    }

    fn chop_into_quads_pow2(&self, pow2: u8, points: &mut [Pt]) -> u8 {
        debug_assert!(pow2 < 5);
        points[0] = self.points[0];
        subdivide(self, &mut points[1..], pow2);
        let quad_count = 1 << pow2;
        let pt_count = 2 * quad_count + 1;
        if points.iter().take(pt_count).any(|n| !n.is_finite()) {
            for p in points.iter_mut().take(pt_count - 1).skip(1) {
                *p = self.points[1];
            }
        }
        1 << pow2
    }

    fn chop(&self) -> (Conic, Conic) {
        let scale = (1.0 + self.weight).invert();
        let new_w = subdivide_weight_value(self.weight);

        let p0 = self.points[0];
        let p1 = self.points[1];
        let p2 = self.points[2];

        let wp1 = p1 * self.weight;
        let m = (p0 + times_2(wp1) + p2) * scale * 0.5;
        let mut m_pt = m;
        if !m_pt.is_finite() {
            let w_d = f64::from(self.weight);
            let w_2 = w_d * 2.0;
            let scale_half = 1.0 / (1.0 + w_d) * 0.5;
            m_pt.x = ((f64::from(self.points[0].x)
                + w_2 * f64::from(self.points[1].x)
                + f64::from(self.points[2].x))
                * scale_half) as f32;
            m_pt.y = ((f64::from(self.points[0].y)
                + w_2 * f64::from(self.points[1].y)
                + f64::from(self.points[2].y))
                * scale_half) as f32;
        }

        (
            Conic {
                points: [self.points[0], (p0 + wp1) * scale, m_pt],
                weight: new_w,
            },
            Conic {
                points: [m_pt, (wp1 + p2) * scale, self.points[2]],
                weight: new_w,
            },
        )
    }

    fn build_unit_arc(
        u_start: Pt,
        u_stop: Pt,
        dir: PathDirection,
        user_transform: usvg::Transform,
        dst: &mut [Conic; 5],
    ) -> Option<&[Conic]> {
        let x = u_start.dot(u_stop);
        let mut y = u_start.cross(u_stop);

        let abs_y = y.abs();

        if abs_y <= SCALAR_NEARLY_ZERO
            && x > 0.0
            && ((y >= 0.0 && dir == PathDirection::CW) || (y <= 0.0 && dir == PathDirection::CCW))
        {
            return None;
        }

        if dir == PathDirection::CCW {
            y = -y;
        }

        let mut quadrant = 0;
        if y == 0.0 {
            quadrant = 2;
        } else if x == 0.0 {
            quadrant = if y > 0.0 { 1 } else { 3 };
        } else {
            if y < 0.0 {
                quadrant += 2;
            }
            if (x < 0.0) != (y < 0.0) {
                quadrant += 1;
            }
        }

        let quadrant_points = [
            Pt::from_xy(1.0, 0.0),
            Pt::from_xy(1.0, 1.0),
            Pt::from_xy(0.0, 1.0),
            Pt::from_xy(-1.0, 1.0),
            Pt::from_xy(-1.0, 0.0),
            Pt::from_xy(-1.0, -1.0),
            Pt::from_xy(0.0, -1.0),
            Pt::from_xy(1.0, -1.0),
        ];

        const QUADRANT_WEIGHT: f32 = SCALAR_ROOT_2_OVER_2;

        let mut conic_count = quadrant;
        for i in 0..conic_count {
            dst[i] = Conic::from_points(&quadrant_points[i * 2..], QUADRANT_WEIGHT);
        }

        let final_pt = Pt::from_xy(x, y);
        let last_q = quadrant_points[quadrant * 2];
        let dot = last_q.dot(final_pt);

        if dot < 1.0 {
            let mut off_curve = Pt::from_xy(last_q.x + x, last_q.y + y);
            let cos_theta_over_2 = ((1.0 + dot) / 2.0).sqrt();
            off_curve.set_length(cos_theta_over_2.invert());
            if !last_q.almost_equal(off_curve) {
                dst[conic_count] = Conic::new(last_q, off_curve, final_pt, cos_theta_over_2);
                conic_count += 1;
            }
        }

        let mut transform =
            usvg::Transform::from_row(u_start.x, u_start.y, -u_start.y, u_start.x, 0.0, 0.0);
        if dir == PathDirection::CCW {
            transform = transform.pre_scale(1.0, -1.0);
        }
        transform = transform.post_concat(user_transform);

        for conic in dst.iter_mut().take(conic_count) {
            let mut pts: [usvg::Point; 3] =
                std::array::from_fn(|i| usvg::Point::from_xy(conic.points[i].x, conic.points[i].y));
            transform.map_points(&mut pts);
            for i in 0..3 {
                conic.points[i] = Pt::from_xy(pts[i].x, pts[i].y);
            }
        }

        if conic_count == 0 {
            None
        } else {
            Some(&dst[0..conic_count])
        }
    }
}

fn subdivide_weight_value(w: f32) -> f32 {
    (0.5 + w * 0.5).sqrt()
}

fn between(a: f32, b: f32, c: f32) -> bool {
    (a - b) * (c - b) <= 0.0
}

fn subdivide<'a>(src: &Conic, mut points: &'a mut [Pt], mut level: u8) -> &'a mut [Pt] {
    if level == 0 {
        points[0] = src.points[1];
        points[1] = src.points[2];
        &mut points[2..]
    } else {
        let mut dst = src.chop();

        let start_y = src.points[0].y;
        let end_y = src.points[2].y;
        if between(start_y, src.points[1].y, end_y) {
            let mid_y = dst.0.points[2].y;
            if !between(start_y, mid_y, end_y) {
                let closer_y = if (mid_y - start_y).abs() < (mid_y - end_y).abs() {
                    start_y
                } else {
                    end_y
                };
                dst.0.points[2].y = closer_y;
                dst.1.points[0].y = closer_y;
            }
            if !between(start_y, dst.0.points[1].y, dst.0.points[2].y) {
                dst.0.points[1].y = start_y;
            }
            if !between(dst.1.points[0].y, dst.1.points[1].y, end_y) {
                dst.1.points[1].y = end_y;
            }
        }

        level -= 1;
        points = subdivide(&dst.0, points, level);
        subdivide(&dst.1, points, level)
    }
}

struct AutoConicToQuads {
    points: [Pt; 64],
    len: u8,
}

impl AutoConicToQuads {
    fn compute(pt0: Pt, pt1: Pt, pt2: Pt, weight: f32) -> Option<Self> {
        let conic = Conic::new(pt0, pt1, pt2, weight);
        let pow2 = conic.compute_quad_pow2(0.25)?;
        let mut points = [Pt::zero(); 64];
        let len = conic.chop_into_quads_pow2(pow2, &mut points);
        Some(AutoConicToQuads { points, len })
    }
}

struct SwappableBuilders<'a> {
    inner: &'a mut Builder,
    outer: &'a mut Builder,
}

impl SwappableBuilders<'_> {
    fn swap(&mut self) {
        std::mem::swap(&mut self.inner, &mut self.outer);
    }
}

type CapProc = fn(Pt, Pt, Pt, Option<&Builder>, &mut Builder);

type JoinProc = fn(Pt, Pt, Pt, f32, f32, bool, bool, SwappableBuilders);

#[derive(Copy, Clone, PartialEq, PartialOrd, Debug)]
enum ReductionType {
    Point,
    Line,
    Quad,
    Degenerate,
    Degenerate2,
    Degenerate3,
}

#[derive(Copy, Clone, PartialEq, Debug)]
#[repr(i32)]
enum StrokeType {
    Outer = 1,
    Inner = -1,
}

#[derive(Copy, Clone, PartialEq, Debug)]
enum ResultType {
    Split,
    Degenerate,
    Quad,
}

#[derive(Copy, Clone, PartialEq, Debug)]
enum IntersectRayType {
    CtrlPt,
    ResultType,
}

const QUAD_RECURSIVE_LIMIT: usize = 3;
const RECURSIVE_LIMITS: [i32; 4] = [5 * 3, 26 * 3, 11 * 3, 11 * 3];

struct Stroker {
    radius: f32,
    inv_miter_limit: f32,
    res_scale: f32,
    inv_res_scale: f32,
    inv_res_scale_squared: f32,

    first_normal: Pt,
    prev_normal: Pt,
    first_unit_normal: Pt,
    prev_unit_normal: Pt,

    first_pt: Pt,
    prev_pt: Pt,

    first_outer_pt: Pt,
    first_outer_pt_index_in_contour: usize,
    segment_count: i32,
    prev_is_line: bool,

    capper: CapProc,
    joiner: JoinProc,

    inner: Builder,
    outer: Builder,
    cusper: Builder,

    stroke_type: StrokeType,

    recursion_depth: i32,
    found_tangents: bool,
    join_completed: bool,
}

impl Default for Stroker {
    fn default() -> Self {
        Stroker {
            radius: 0.0,
            inv_miter_limit: 0.0,
            res_scale: 1.0,
            inv_res_scale: 1.0,
            inv_res_scale_squared: 1.0,
            first_normal: Pt::zero(),
            prev_normal: Pt::zero(),
            first_unit_normal: Pt::zero(),
            prev_unit_normal: Pt::zero(),
            first_pt: Pt::zero(),
            prev_pt: Pt::zero(),
            first_outer_pt: Pt::zero(),
            first_outer_pt_index_in_contour: 0,
            segment_count: -1,
            prev_is_line: false,
            capper: butt_capper,
            joiner: miter_joiner,
            inner: Builder::default(),
            outer: Builder::default(),
            cusper: Builder::default(),
            stroke_type: StrokeType::Outer,
            recursion_depth: 0,
            found_tangents: false,
            join_completed: false,
        }
    }
}

impl Stroker {
    fn new() -> Self {
        Stroker::default()
    }

    fn stroke_inner(
        &mut self,
        segs: &[Seg],
        width: f32,
        miter_limit: f32,
        line_cap: usvg::LineCap,
        mut line_join: usvg::LineJoin,
        res_scale: f32,
    ) -> Option<Vec<Seg>> {
        let mut inv_miter_limit = 0.0;

        if line_join == usvg::LineJoin::Miter {
            if miter_limit <= 1.0 {
                line_join = usvg::LineJoin::Bevel;
            } else {
                inv_miter_limit = miter_limit.invert();
            }
        }

        if line_join == usvg::LineJoin::MiterClip {
            inv_miter_limit = miter_limit.invert();
        }

        self.res_scale = res_scale;
        self.inv_res_scale = (res_scale * 4.0).invert();
        self.inv_res_scale_squared = self.inv_res_scale.sqr();

        self.radius = width.half();
        self.inv_miter_limit = inv_miter_limit;

        self.first_normal = Pt::zero();
        self.prev_normal = Pt::zero();
        self.first_unit_normal = Pt::zero();
        self.prev_unit_normal = Pt::zero();

        self.first_pt = Pt::zero();
        self.prev_pt = Pt::zero();

        self.first_outer_pt = Pt::zero();
        self.first_outer_pt_index_in_contour = 0;
        self.segment_count = -1;
        self.prev_is_line = false;

        self.capper = cap_factory(line_cap);
        self.joiner = join_factory(line_join);

        self.inner.clear();
        self.outer.clear();
        self.cusper.clear();

        self.stroke_type = StrokeType::Outer;

        self.recursion_depth = 0;
        self.found_tangents = false;
        self.join_completed = false;

        let mut last_segment_is_line = false;
        let mut iter = SegIter::new(segs);
        iter.is_auto_close = true;
        while let Some(segment) = iter.next() {
            match segment {
                Seg::MoveTo(p) => {
                    self.move_to(p);
                }
                Seg::LineTo(p) => {
                    self.line_to(p, Some(&iter));
                    last_segment_is_line = true;
                }
                Seg::QuadTo(p1, p2) => {
                    self.quad_to(p1, p2);
                    last_segment_is_line = false;
                }
                Seg::CubicTo(p1, p2, p3) => {
                    self.cubic_to(p1, p2, p3);
                    last_segment_is_line = false;
                }
                Seg::Close => {
                    if line_cap != usvg::LineCap::Butt {
                        if self.has_only_move_to() {
                            self.line_to(self.move_to_pt(), None);
                            last_segment_is_line = true;
                            continue;
                        }
                        if self.is_current_contour_empty() {
                            last_segment_is_line = true;
                            continue;
                        }
                    }
                    self.close(last_segment_is_line);
                }
            }
        }

        self.finish(last_segment_is_line)
    }

    fn builders(&mut self) -> SwappableBuilders<'_> {
        SwappableBuilders {
            inner: &mut self.inner,
            outer: &mut self.outer,
        }
    }

    fn move_to_pt(&self) -> Pt {
        self.first_pt
    }

    fn move_to(&mut self, p: Pt) {
        if self.segment_count > 0 {
            self.finish_contour(false, false);
        }
        self.segment_count = 0;
        self.first_pt = p;
        self.prev_pt = p;
        self.join_completed = false;
    }

    fn line_to(&mut self, p: Pt, iter: Option<&SegIter>) {
        let teeny_line = self
            .prev_pt
            .equals_within_tolerance(p, SCALAR_NEARLY_ZERO * self.inv_res_scale);
        if fn_ptr_eq(self.capper, butt_capper) && teeny_line {
            return;
        }
        if teeny_line && (self.join_completed || iter.map(|i| i.has_valid_tangent()) == Some(true))
        {
            return;
        }

        let mut normal = Pt::zero();
        let mut unit_normal = Pt::zero();
        if !self.pre_join_to(p, true, &mut normal, &mut unit_normal) {
            return;
        }

        self.outer.line_to(p.x + normal.x, p.y + normal.y);
        self.inner.line_to(p.x - normal.x, p.y - normal.y);

        self.post_join_to(p, normal, unit_normal);
    }

    fn quad_to(&mut self, p1: Pt, p2: Pt) {
        let quad = [self.prev_pt, p1, p2];
        let (reduction, reduction_type) = check_quad_linear(&quad);
        if reduction_type == ReductionType::Point {
            self.line_to(p2, None);
            return;
        }
        if reduction_type == ReductionType::Line {
            self.line_to(p2, None);
            return;
        }
        if reduction_type == ReductionType::Degenerate {
            self.line_to(reduction, None);
            let save_joiner = self.joiner;
            self.joiner = round_joiner;
            self.line_to(p2, None);
            self.joiner = save_joiner;
            return;
        }

        debug_assert_eq!(reduction_type, ReductionType::Quad);

        let mut normal_ab = Pt::zero();
        let mut unit_ab = Pt::zero();
        let mut normal_bc = Pt::zero();
        let mut unit_bc = Pt::zero();
        if !self.pre_join_to(p1, false, &mut normal_ab, &mut unit_ab) {
            self.line_to(p2, None);
            return;
        }

        let mut quad_points = QuadConstruct::default();
        self.init_quad(StrokeType::Outer, NF::ZERO, NF::ONE, &mut quad_points);
        self.quad_stroke(&quad, &mut quad_points);
        self.init_quad(StrokeType::Inner, NF::ZERO, NF::ONE, &mut quad_points);
        self.quad_stroke(&quad, &mut quad_points);

        let ok = set_normal_unit_normal(
            quad[1],
            quad[2],
            self.res_scale,
            self.radius,
            &mut normal_bc,
            &mut unit_bc,
        );
        if !ok {
            normal_bc = normal_ab;
            unit_bc = unit_ab;
        }

        self.post_join_to(p2, normal_bc, unit_bc);
    }

    fn cubic_to(&mut self, pt1: Pt, pt2: Pt, pt3: Pt) {
        let cubic = [self.prev_pt, pt1, pt2, pt3];
        let mut reduction = [Pt::zero(); 3];
        let mut tangent_pt = Pt::zero();
        let reduction_type = check_cubic_linear(&cubic, &mut reduction, Some(&mut tangent_pt));
        if reduction_type == ReductionType::Point {
            self.line_to(pt3, None);
            return;
        }
        if reduction_type == ReductionType::Line {
            self.line_to(pt3, None);
            return;
        }
        if ReductionType::Degenerate <= reduction_type
            && ReductionType::Degenerate3 >= reduction_type
        {
            self.line_to(reduction[0], None);
            let save_joiner = self.joiner;
            self.joiner = round_joiner;
            if ReductionType::Degenerate2 <= reduction_type {
                self.line_to(reduction[1], None);
            }
            if ReductionType::Degenerate3 == reduction_type {
                self.line_to(reduction[2], None);
            }
            self.line_to(pt3, None);
            self.joiner = save_joiner;
            return;
        }

        debug_assert_eq!(reduction_type, ReductionType::Quad);
        let mut normal_ab = Pt::zero();
        let mut unit_ab = Pt::zero();
        let mut normal_cd = Pt::zero();
        let mut unit_cd = Pt::zero();
        if !self.pre_join_to(tangent_pt, false, &mut normal_ab, &mut unit_ab) {
            self.line_to(pt3, None);
            return;
        }

        let mut t_values = new_t_values();
        let t_values = find_cubic_inflections(&cubic, &mut t_values).to_vec();
        let mut last_t = NF::ZERO;
        for index in 0..=t_values.len() {
            let next_t = t_values
                .get(index)
                .copied()
                .map(|n| n.to_normalized())
                .unwrap_or(NF::ONE);

            let mut quad_points = QuadConstruct::default();
            self.init_quad(StrokeType::Outer, last_t, next_t, &mut quad_points);
            self.cubic_stroke(&cubic, &mut quad_points);
            self.init_quad(StrokeType::Inner, last_t, next_t, &mut quad_points);
            self.cubic_stroke(&cubic, &mut quad_points);
            last_t = next_t;
        }

        if let Some(cusp) = find_cubic_cusp(&cubic) {
            let cusp_loc = eval_cubic_pos_at(&cubic, cusp.to_normalized());
            self.cusper.push_circle(cusp_loc.x, cusp_loc.y, self.radius);
        }

        self.set_cubic_end_normal(&cubic, normal_ab, unit_ab, &mut normal_cd, &mut unit_cd);

        self.post_join_to(pt3, normal_cd, unit_cd);
    }

    fn cubic_stroke(&mut self, cubic: &[Pt; 4], quad_points: &mut QuadConstruct) -> bool {
        if !self.found_tangents {
            let result_type = self.tangents_meet(cubic, quad_points);
            if result_type != ResultType::Quad {
                let ok = points_within_dist(
                    quad_points.quad[0],
                    quad_points.quad[2],
                    self.inv_res_scale,
                );
                if (result_type == ResultType::Degenerate || ok)
                    && self.cubic_mid_on_line(cubic, quad_points)
                {
                    self.add_degenerate_line(quad_points);
                    return true;
                }
            } else {
                self.found_tangents = true;
            }
        }

        if self.found_tangents {
            let result_type = self.compare_quad_cubic(cubic, quad_points);
            if result_type == ResultType::Quad {
                let stroke = quad_points.quad;
                if self.stroke_type == StrokeType::Outer {
                    self.outer
                        .quad_to(stroke[1].x, stroke[1].y, stroke[2].x, stroke[2].y);
                } else {
                    self.inner
                        .quad_to(stroke[1].x, stroke[1].y, stroke[2].x, stroke[2].y);
                }
                return true;
            }

            if result_type == ResultType::Degenerate {
                if !quad_points.opposite_tangents {
                    self.add_degenerate_line(quad_points);
                    return true;
                }
            }
        }

        if !quad_points.quad[2].x.is_finite() || !quad_points.quad[2].x.is_finite() {
            return false;
        }

        self.recursion_depth += 1;
        if self.recursion_depth > RECURSIVE_LIMITS[self.found_tangents as usize] {
            return false;
        }

        let mut half = QuadConstruct::default();
        if !half.init_with_start(quad_points) {
            self.add_degenerate_line(quad_points);
            self.recursion_depth -= 1;
            return true;
        }

        if !self.cubic_stroke(cubic, &mut half) {
            return false;
        }

        if !half.init_with_end(quad_points) {
            self.add_degenerate_line(quad_points);
            self.recursion_depth -= 1;
            return true;
        }

        if !self.cubic_stroke(cubic, &mut half) {
            return false;
        }

        self.recursion_depth -= 1;
        true
    }

    fn cubic_mid_on_line(&self, cubic: &[Pt; 4], quad_points: &mut QuadConstruct) -> bool {
        let mut stroke_mid = Pt::zero();
        self.cubic_quad_mid(cubic, quad_points, &mut stroke_mid);
        let dist = pt_to_line(stroke_mid, quad_points.quad[0], quad_points.quad[2]);
        dist < self.inv_res_scale_squared
    }

    fn cubic_quad_mid(&self, cubic: &[Pt; 4], quad_points: &mut QuadConstruct, mid: &mut Pt) {
        let mut cubic_mid_pt = Pt::zero();
        self.cubic_perp_ray(cubic, quad_points.mid_t, &mut cubic_mid_pt, mid, None);
    }

    fn cubic_perp_ray(
        &self,
        cubic: &[Pt; 4],
        t: NF,
        t_pt: &mut Pt,
        on_pt: &mut Pt,
        tangent: Option<&mut Pt>,
    ) {
        *t_pt = eval_cubic_pos_at(cubic, t);
        let mut dxy = eval_cubic_tangent_at(cubic, t);

        let mut chopped = [Pt::zero(); 7];
        if dxy.x == 0.0 && dxy.y == 0.0 {
            let mut c_points: &[Pt] = cubic;
            if t.get().is_nearly_zero() {
                dxy = cubic[2] - cubic[0];
            } else if (1.0 - t.get()).is_nearly_zero() {
                dxy = cubic[3] - cubic[1];
            } else {
                let t = NFE::new(t.get()).unwrap();
                chop_cubic_at2(cubic, t, &mut chopped);
                dxy = chopped[3] - chopped[2];
                if dxy.x == 0.0 && dxy.y == 0.0 {
                    dxy = chopped[3] - chopped[1];
                    c_points = &chopped;
                }
            }

            if dxy.x == 0.0 && dxy.y == 0.0 {
                dxy = c_points[3] - c_points[0];
            }
        }

        self.set_ray_points(*t_pt, &mut dxy, on_pt, tangent);
    }

    fn set_cubic_end_normal(
        &mut self,
        cubic: &[Pt; 4],
        normal_ab: Pt,
        unit_normal_ab: Pt,
        normal_cd: &mut Pt,
        unit_normal_cd: &mut Pt,
    ) {
        let mut ab = cubic[1] - cubic[0];
        let mut cd = cubic[3] - cubic[2];

        let mut degenerate_ab = degenerate_vector(ab);
        let mut degenerate_cb = degenerate_vector(cd);

        if degenerate_ab && degenerate_cb {
            *normal_cd = normal_ab;
            *unit_normal_cd = unit_normal_ab;
            return;
        }

        if degenerate_ab {
            ab = cubic[2] - cubic[0];
            degenerate_ab = degenerate_vector(ab);
        }

        if degenerate_cb {
            cd = cubic[3] - cubic[1];
            degenerate_cb = degenerate_vector(cd);
        }

        if degenerate_ab || degenerate_cb {
            *normal_cd = normal_ab;
            *unit_normal_cd = unit_normal_ab;
            return;
        }

        let res = set_normal_unit_normal2(cd, self.radius, normal_cd, unit_normal_cd);
        debug_assert!(res);
    }

    fn compare_quad_cubic(&self, cubic: &[Pt; 4], quad_points: &mut QuadConstruct) -> ResultType {
        self.cubic_quad_ends(cubic, quad_points);
        let result_type = self.intersect_ray(IntersectRayType::CtrlPt, quad_points);
        if result_type != ResultType::Quad {
            return result_type;
        }

        let mut ray0 = Pt::zero();
        let mut ray1 = Pt::zero();
        self.cubic_perp_ray(cubic, quad_points.mid_t, &mut ray1, &mut ray0, None);
        let stroke = quad_points.quad;
        self.stroke_close_enough(&stroke, &[ray0, ray1], quad_points)
    }

    fn cubic_quad_ends(&self, cubic: &[Pt; 4], quad_points: &mut QuadConstruct) {
        if !quad_points.start_set {
            let mut cubic_start_pt = Pt::zero();
            self.cubic_perp_ray(
                cubic,
                quad_points.start_t,
                &mut cubic_start_pt,
                &mut quad_points.quad[0],
                Some(&mut quad_points.tangent_start),
            );
            quad_points.start_set = true;
        }

        if !quad_points.end_set {
            let mut cubic_end_pt = Pt::zero();
            self.cubic_perp_ray(
                cubic,
                quad_points.end_t,
                &mut cubic_end_pt,
                &mut quad_points.quad[2],
                Some(&mut quad_points.tangent_end),
            );
            quad_points.end_set = true;
        }
    }

    fn close(&mut self, is_line: bool) {
        self.finish_contour(true, is_line);
    }

    fn finish_contour(&mut self, close: bool, curr_is_line: bool) {
        if self.segment_count > 0 {
            if close {
                (self.joiner)(
                    self.prev_unit_normal,
                    self.prev_pt,
                    self.first_unit_normal,
                    self.radius,
                    self.inv_miter_limit,
                    self.prev_is_line,
                    curr_is_line,
                    self.builders(),
                );
                self.outer.close();

                let pt = self.inner.last_point().unwrap_or_default();
                self.outer.move_to(pt.x, pt.y);
                self.outer.reverse_path_to(&self.inner);
                self.outer.close();
            } else {
                let pt = self.inner.last_point().unwrap_or_default();
                let other_path = if curr_is_line {
                    Some(&self.inner)
                } else {
                    None
                };
                (self.capper)(
                    self.prev_pt,
                    self.prev_normal,
                    pt,
                    other_path,
                    &mut self.outer,
                );
                self.outer.reverse_path_to(&self.inner);

                let other_path = if self.prev_is_line {
                    Some(&self.inner)
                } else {
                    None
                };
                (self.capper)(
                    self.first_pt,
                    -self.first_normal,
                    self.first_outer_pt,
                    other_path,
                    &mut self.outer,
                );
                self.outer.close();
            }

            if !self.cusper.is_empty() {
                self.outer.push_path_builder(&self.cusper);
                self.cusper.clear();
            }
        }

        self.inner.clear();
        self.segment_count = -1;
        self.first_outer_pt_index_in_contour = self.outer.points.len();
    }

    fn pre_join_to(
        &mut self,
        p: Pt,
        curr_is_line: bool,
        normal: &mut Pt,
        unit_normal: &mut Pt,
    ) -> bool {
        debug_assert!(self.segment_count >= 0);

        let prev_x = self.prev_pt.x;
        let prev_y = self.prev_pt.y;

        let normal_set = set_normal_unit_normal(
            self.prev_pt,
            p,
            self.res_scale,
            self.radius,
            normal,
            unit_normal,
        );
        if !normal_set {
            if fn_ptr_eq(self.capper, butt_capper) {
                return false;
            }
            *normal = Pt::from_xy(self.radius, 0.0);
            *unit_normal = Pt::from_xy(1.0, 0.0);
        }

        if self.segment_count == 0 {
            self.first_normal = *normal;
            self.first_unit_normal = *unit_normal;
            self.first_outer_pt = Pt::from_xy(prev_x + normal.x, prev_y + normal.y);

            self.outer
                .move_to(self.first_outer_pt.x, self.first_outer_pt.y);
            self.inner.move_to(prev_x - normal.x, prev_y - normal.y);
        } else {
            (self.joiner)(
                self.prev_unit_normal,
                self.prev_pt,
                *unit_normal,
                self.radius,
                self.inv_miter_limit,
                self.prev_is_line,
                curr_is_line,
                self.builders(),
            );
        }
        self.prev_is_line = curr_is_line;
        true
    }

    fn post_join_to(&mut self, p: Pt, normal: Pt, unit_normal: Pt) {
        self.join_completed = true;
        self.prev_pt = p;
        self.prev_unit_normal = unit_normal;
        self.prev_normal = normal;
        self.segment_count += 1;
    }

    fn init_quad(
        &mut self,
        stroke_type: StrokeType,
        start: NF,
        end: NF,
        quad_points: &mut QuadConstruct,
    ) {
        self.stroke_type = stroke_type;
        self.found_tangents = false;
        quad_points.init(start, end);
    }

    fn quad_stroke(&mut self, quad: &[Pt; 3], quad_points: &mut QuadConstruct) -> bool {
        let result_type = self.compare_quad_quad(quad, quad_points);
        if result_type == ResultType::Quad {
            if self.stroke_type == StrokeType::Outer {
                self.outer.quad_to(
                    quad_points.quad[1].x,
                    quad_points.quad[1].y,
                    quad_points.quad[2].x,
                    quad_points.quad[2].y,
                );
            } else {
                self.inner.quad_to(
                    quad_points.quad[1].x,
                    quad_points.quad[1].y,
                    quad_points.quad[2].x,
                    quad_points.quad[2].y,
                );
            }
            return true;
        }

        if result_type == ResultType::Degenerate {
            self.add_degenerate_line(quad_points);
            return true;
        }

        self.recursion_depth += 1;
        if self.recursion_depth > RECURSIVE_LIMITS[QUAD_RECURSIVE_LIMIT] {
            return false;
        }

        let mut half = QuadConstruct::default();
        half.init_with_start(quad_points);
        if !self.quad_stroke(quad, &mut half) {
            return false;
        }

        half.init_with_end(quad_points);
        if !self.quad_stroke(quad, &mut half) {
            return false;
        }

        self.recursion_depth -= 1;
        true
    }

    fn compare_quad_quad(&mut self, quad: &[Pt; 3], quad_points: &mut QuadConstruct) -> ResultType {
        if !quad_points.start_set {
            let mut quad_start_pt = Pt::zero();
            self.quad_perp_ray(
                quad,
                quad_points.start_t,
                &mut quad_start_pt,
                &mut quad_points.quad[0],
                Some(&mut quad_points.tangent_start),
            );
            quad_points.start_set = true;
        }

        if !quad_points.end_set {
            let mut quad_end_pt = Pt::zero();
            self.quad_perp_ray(
                quad,
                quad_points.end_t,
                &mut quad_end_pt,
                &mut quad_points.quad[2],
                Some(&mut quad_points.tangent_end),
            );
            quad_points.end_set = true;
        }

        let result_type = self.intersect_ray(IntersectRayType::CtrlPt, quad_points);
        if result_type != ResultType::Quad {
            return result_type;
        }

        let mut ray0 = Pt::zero();
        let mut ray1 = Pt::zero();
        self.quad_perp_ray(quad, quad_points.mid_t, &mut ray1, &mut ray0, None);
        let stroke = quad_points.quad;
        self.stroke_close_enough(&stroke, &[ray0, ray1], quad_points)
    }

    fn set_ray_points(&self, tp: Pt, dxy: &mut Pt, on_p: &mut Pt, mut tangent: Option<&mut Pt>) {
        if !dxy.set_length(self.radius) {
            *dxy = Pt::from_xy(self.radius, 0.0);
        }

        let axis_flip = self.stroke_type as i32 as f32;
        on_p.x = tp.x + axis_flip * dxy.y;
        on_p.y = tp.y - axis_flip * dxy.x;

        if let Some(tangent) = tangent.as_deref_mut() {
            tangent.x = on_p.x + dxy.x;
            tangent.y = on_p.y + dxy.y;
        }
    }

    fn quad_perp_ray(
        &self,
        quad: &[Pt; 3],
        t: NF,
        tp: &mut Pt,
        on_p: &mut Pt,
        tangent: Option<&mut Pt>,
    ) {
        *tp = eval_quad_at(quad, t);
        let mut dxy = eval_quad_tangent_at(quad, t);

        if dxy.is_zero() {
            dxy = quad[2] - quad[0];
        }

        self.set_ray_points(*tp, &mut dxy, on_p, tangent);
    }

    fn add_degenerate_line(&mut self, quad_points: &QuadConstruct) {
        if self.stroke_type == StrokeType::Outer {
            self.outer
                .line_to(quad_points.quad[2].x, quad_points.quad[2].y);
        } else {
            self.inner
                .line_to(quad_points.quad[2].x, quad_points.quad[2].y);
        }
    }

    fn stroke_close_enough(
        &self,
        stroke: &[Pt; 3],
        ray: &[Pt; 2],
        quad_points: &mut QuadConstruct,
    ) -> ResultType {
        let half = NF::new_clamped(0.5);
        let stroke_mid = eval_quad_at(stroke, half);
        if points_within_dist(ray[0], stroke_mid, self.inv_res_scale) {
            if sharp_angle(&quad_points.quad) {
                return ResultType::Split;
            }
            return ResultType::Quad;
        }

        if !pt_in_quad_bounds(stroke, ray[0], self.inv_res_scale) {
            return ResultType::Split;
        }

        let mut roots = new_t_values();
        let roots = intersect_quad_ray(ray, stroke, &mut roots).to_vec();
        if roots.len() != 1 {
            return ResultType::Split;
        }

        let quad_pt = eval_quad_at(stroke, roots[0].to_normalized());
        let error = self.inv_res_scale * (1.0 - (roots[0].get() - 0.5).abs() * 2.0);
        if points_within_dist(ray[0], quad_pt, error) {
            if sharp_angle(&quad_points.quad) {
                return ResultType::Split;
            }
            return ResultType::Quad;
        }

        ResultType::Split
    }

    fn intersect_ray(
        &self,
        intersect_ray_type: IntersectRayType,
        quad_points: &mut QuadConstruct,
    ) -> ResultType {
        let start = quad_points.quad[0];
        let end = quad_points.quad[2];
        let a_len = quad_points.tangent_start - start;
        let b_len = quad_points.tangent_end - end;

        let denom = a_len.cross(b_len);
        if denom == 0.0 || !denom.is_finite() {
            quad_points.opposite_tangents = a_len.dot(b_len) < 0.0;
            return ResultType::Degenerate;
        }

        quad_points.opposite_tangents = false;
        let ab0 = start - end;
        let mut num_a = b_len.cross(ab0);
        let num_b = a_len.cross(ab0);
        if (num_a >= 0.0) == (num_b >= 0.0) {
            let dist1 = pt_to_line(start, end, quad_points.tangent_end);
            let dist2 = pt_to_line(end, start, quad_points.tangent_start);
            if dist1.max(dist2) <= self.inv_res_scale_squared {
                return ResultType::Degenerate;
            }
            return ResultType::Split;
        }

        num_a /= denom;
        let valid_divide = num_a > num_a - 1.0;
        if valid_divide {
            if intersect_ray_type == IntersectRayType::CtrlPt {
                quad_points.quad[1].x =
                    start.x * (1.0 - num_a) + quad_points.tangent_start.x * num_a;
                quad_points.quad[1].y =
                    start.y * (1.0 - num_a) + quad_points.tangent_start.y * num_a;
            }
            return ResultType::Quad;
        }

        quad_points.opposite_tangents = a_len.dot(b_len) < 0.0;
        ResultType::Degenerate
    }

    fn tangents_meet(&self, cubic: &[Pt; 4], quad_points: &mut QuadConstruct) -> ResultType {
        self.cubic_quad_ends(cubic, quad_points);
        self.intersect_ray(IntersectRayType::ResultType, quad_points)
    }

    fn finish(&mut self, is_line: bool) -> Option<Vec<Seg>> {
        self.finish_contour(false, is_line);
        let mut buf = Builder::new();
        std::mem::swap(&mut self.outer, &mut buf);
        if buf.is_empty() {
            None
        } else {
            Some(buf.finish_segments())
        }
    }

    fn has_only_move_to(&self) -> bool {
        self.segment_count == 0
    }

    fn is_current_contour_empty(&self) -> bool {
        self.inner.is_zero_length_since_point(0)
            && self
                .outer
                .is_zero_length_since_point(self.first_outer_pt_index_in_contour)
    }
}

fn cap_factory(cap: usvg::LineCap) -> CapProc {
    match cap {
        usvg::LineCap::Butt => butt_capper,
        usvg::LineCap::Round => round_capper,
        usvg::LineCap::Square => square_capper,
    }
}

fn butt_capper(_: Pt, _: Pt, stop: Pt, _: Option<&Builder>, path: &mut Builder) {
    path.line_to(stop.x, stop.y);
}

fn round_capper(pivot: Pt, normal: Pt, stop: Pt, _: Option<&Builder>, path: &mut Builder) {
    let mut parallel = normal;
    parallel.rotate_cw();

    let projected_center = pivot + parallel;

    path.conic_points_to(
        projected_center + normal,
        projected_center,
        SCALAR_ROOT_2_OVER_2,
    );
    path.conic_points_to(projected_center - normal, stop, SCALAR_ROOT_2_OVER_2);
}

fn square_capper(
    pivot: Pt,
    normal: Pt,
    stop: Pt,
    other_path: Option<&Builder>,
    path: &mut Builder,
) {
    let mut parallel = normal;
    parallel.rotate_cw();

    if other_path.is_some() {
        path.set_last_point(Pt::from_xy(
            pivot.x + normal.x + parallel.x,
            pivot.y + normal.y + parallel.y,
        ));
        path.line_to(
            pivot.x - normal.x + parallel.x,
            pivot.y - normal.y + parallel.y,
        );
    } else {
        path.line_to(
            pivot.x + normal.x + parallel.x,
            pivot.y + normal.y + parallel.y,
        );
        path.line_to(
            pivot.x - normal.x + parallel.x,
            pivot.y - normal.y + parallel.y,
        );
        path.line_to(stop.x, stop.y);
    }
}

fn join_factory(join: usvg::LineJoin) -> JoinProc {
    match join {
        usvg::LineJoin::Miter => miter_joiner,
        usvg::LineJoin::MiterClip => miter_clip_joiner,
        usvg::LineJoin::Round => round_joiner,
        usvg::LineJoin::Bevel => bevel_joiner,
    }
}

fn is_clockwise(before: Pt, after: Pt) -> bool {
    before.x * after.y > before.y * after.x
}

#[derive(Copy, Clone, PartialEq, Debug)]
enum AngleType {
    Nearly180,
    Sharp,
    Shallow,
    NearlyLine,
}

fn dot_to_angle_type(dot: f32) -> AngleType {
    if dot >= 0.0 {
        if (1.0 - dot).is_nearly_zero() {
            AngleType::NearlyLine
        } else {
            AngleType::Shallow
        }
    } else if (1.0 + dot).is_nearly_zero() {
        AngleType::Nearly180
    } else {
        AngleType::Sharp
    }
}

fn handle_inner_join(pivot: Pt, after: Pt, inner: &mut Builder) {
    inner.line_to(pivot.x, pivot.y);
    inner.line_to(pivot.x - after.x, pivot.y - after.y);
}

fn bevel_joiner(
    before_unit_normal: Pt,
    pivot: Pt,
    after_unit_normal: Pt,
    radius: f32,
    _: f32,
    _: bool,
    _: bool,
    mut builders: SwappableBuilders,
) {
    let mut after = after_unit_normal.scaled(radius);

    if !is_clockwise(before_unit_normal, after_unit_normal) {
        builders.swap();
        after = -after;
    }

    builders.outer.line_to(pivot.x + after.x, pivot.y + after.y);
    handle_inner_join(pivot, after, builders.inner);
}

fn round_joiner(
    before_unit_normal: Pt,
    pivot: Pt,
    after_unit_normal: Pt,
    radius: f32,
    _: f32,
    _: bool,
    _: bool,
    mut builders: SwappableBuilders,
) {
    let dot_prod = before_unit_normal.dot(after_unit_normal);
    let angle_type = dot_to_angle_type(dot_prod);

    if angle_type == AngleType::NearlyLine {
        return;
    }

    let mut before = before_unit_normal;
    let mut after = after_unit_normal;
    let mut dir = PathDirection::CW;

    if !is_clockwise(before, after) {
        builders.swap();
        before = -before;
        after = -after;
        dir = PathDirection::CCW;
    }

    let ts = usvg::Transform::from_row(radius, 0.0, 0.0, radius, pivot.x, pivot.y);

    let mut conics = [Conic::default(); 5];
    let conics = Conic::build_unit_arc(before, after, dir, ts, &mut conics).map(|c| c.to_vec());
    if let Some(conics) = conics {
        for conic in &conics {
            builders
                .outer
                .conic_points_to(conic.points[1], conic.points[2], conic.weight);
        }

        after.scale(radius);
        handle_inner_join(pivot, after, builders.inner);
    }
}

fn miter_joiner(
    before_unit_normal: Pt,
    pivot: Pt,
    after_unit_normal: Pt,
    radius: f32,
    inv_miter_limit: f32,
    prev_is_line: bool,
    curr_is_line: bool,
    builders: SwappableBuilders,
) {
    miter_joiner_inner(
        before_unit_normal,
        pivot,
        after_unit_normal,
        radius,
        inv_miter_limit,
        false,
        prev_is_line,
        curr_is_line,
        builders,
    );
}

fn miter_clip_joiner(
    before_unit_normal: Pt,
    pivot: Pt,
    after_unit_normal: Pt,
    radius: f32,
    inv_miter_limit: f32,
    prev_is_line: bool,
    curr_is_line: bool,
    builders: SwappableBuilders,
) {
    miter_joiner_inner(
        before_unit_normal,
        pivot,
        after_unit_normal,
        radius,
        inv_miter_limit,
        true,
        prev_is_line,
        curr_is_line,
        builders,
    );
}

fn miter_joiner_inner(
    before_unit_normal: Pt,
    pivot: Pt,
    after_unit_normal: Pt,
    radius: f32,
    inv_miter_limit: f32,
    miter_clip: bool,
    prev_is_line: bool,
    mut curr_is_line: bool,
    mut builders: SwappableBuilders,
) {
    fn do_blunt_or_clipped(
        builders: SwappableBuilders,
        pivot: Pt,
        radius: f32,
        prev_is_line: bool,
        curr_is_line: bool,
        mut before: Pt,
        mut mid: Pt,
        mut after: Pt,
        inv_miter_limit: f32,
        miter_clip: bool,
    ) {
        after.scale(radius);

        if miter_clip {
            mid.normalize();

            let cos_beta = before.dot(mid);
            let sin_beta = before.cross(mid);

            let x = if sin_beta.abs() <= SCALAR_NEARLY_ZERO {
                1.0 / inv_miter_limit
            } else {
                ((1.0 / inv_miter_limit) - cos_beta) / sin_beta
            };

            before.scale(radius);

            let mut before_tangent = before;
            before_tangent.rotate_cw();

            let mut after_tangent = after;
            after_tangent.rotate_ccw();

            let c1 = pivot + before + before_tangent.scaled(x);
            let c2 = pivot + after + after_tangent.scaled(x);

            if prev_is_line {
                builders.outer.set_last_point(c1);
            } else {
                builders.outer.line_to(c1.x, c1.y);
            }

            builders.outer.line_to(c2.x, c2.y);
        }

        if !curr_is_line {
            builders.outer.line_to(pivot.x + after.x, pivot.y + after.y);
        }

        handle_inner_join(pivot, after, builders.inner);
    }

    fn do_miter(
        builders: SwappableBuilders,
        pivot: Pt,
        radius: f32,
        prev_is_line: bool,
        curr_is_line: bool,
        mid: Pt,
        mut after: Pt,
    ) {
        after.scale(radius);

        if prev_is_line {
            builders
                .outer
                .set_last_point(Pt::from_xy(pivot.x + mid.x, pivot.y + mid.y));
        } else {
            builders.outer.line_to(pivot.x + mid.x, pivot.y + mid.y);
        }

        if !curr_is_line {
            builders.outer.line_to(pivot.x + after.x, pivot.y + after.y);
        }

        handle_inner_join(pivot, after, builders.inner);
    }

    let dot_prod = before_unit_normal.dot(after_unit_normal);
    let angle_type = dot_to_angle_type(dot_prod);
    let mut before = before_unit_normal;
    let mut after = after_unit_normal;
    let mut mid;

    if angle_type == AngleType::NearlyLine {
        return;
    }

    if angle_type == AngleType::Nearly180 {
        curr_is_line = false;
        mid = (after - before).scaled(radius / 2.0);
        do_blunt_or_clipped(
            builders,
            pivot,
            radius,
            prev_is_line,
            curr_is_line,
            before,
            mid,
            after,
            inv_miter_limit,
            miter_clip,
        );
        return;
    }

    let ccw = !is_clockwise(before, after);
    if ccw {
        builders.swap();
        before = -before;
        after = -after;
    }

    if dot_prod == 0.0 && inv_miter_limit <= SCALAR_ROOT_2_OVER_2 {
        mid = (before + after).scaled(radius);
        do_miter(
            builders,
            pivot,
            radius,
            prev_is_line,
            curr_is_line,
            mid,
            after,
        );
        return;
    }

    if angle_type == AngleType::Sharp {
        mid = Pt::from_xy(after.y - before.y, before.x - after.x);
        if ccw {
            mid = -mid;
        }
    } else {
        mid = Pt::from_xy(before.x + after.x, before.y + after.y);
    }

    let sin_half_angle = (1.0 + dot_prod).half().sqrt();
    if sin_half_angle < inv_miter_limit {
        curr_is_line = false;
        do_blunt_or_clipped(
            builders,
            pivot,
            radius,
            prev_is_line,
            curr_is_line,
            before,
            mid,
            after,
            inv_miter_limit,
            miter_clip,
        );
        return;
    }

    mid.set_length(radius / sin_half_angle);
    do_miter(
        builders,
        pivot,
        radius,
        prev_is_line,
        curr_is_line,
        mid,
        after,
    );
}

fn set_normal_unit_normal(
    before: Pt,
    after: Pt,
    scale: f32,
    radius: f32,
    normal: &mut Pt,
    unit_normal: &mut Pt,
) -> bool {
    if !unit_normal.set_normalize((after.x - before.x) * scale, (after.y - before.y) * scale) {
        return false;
    }

    unit_normal.rotate_ccw();
    *normal = unit_normal.scaled(radius);
    true
}

fn set_normal_unit_normal2(vec: Pt, radius: f32, normal: &mut Pt, unit_normal: &mut Pt) -> bool {
    if !unit_normal.set_normalize(vec.x, vec.y) {
        return false;
    }

    unit_normal.rotate_ccw();
    *normal = unit_normal.scaled(radius);
    true
}

fn fn_ptr_eq(f1: CapProc, f2: CapProc) -> bool {
    std::ptr::eq(f1 as *const (), f2 as *const ())
}

#[derive(Debug)]
struct QuadConstruct {
    quad: [Pt; 3],
    tangent_start: Pt,
    tangent_end: Pt,
    start_t: NF,
    mid_t: NF,
    end_t: NF,
    start_set: bool,
    end_set: bool,
    opposite_tangents: bool,
}

impl Default for QuadConstruct {
    fn default() -> Self {
        QuadConstruct {
            quad: Default::default(),
            tangent_start: Pt::default(),
            tangent_end: Pt::default(),
            start_t: NF::ZERO,
            mid_t: NF::ZERO,
            end_t: NF::ZERO,
            start_set: false,
            end_set: false,
            opposite_tangents: false,
        }
    }
}

impl QuadConstruct {
    fn init(&mut self, start: NF, end: NF) -> bool {
        self.start_t = start;
        self.mid_t = NF::new_clamped((start.get() + end.get()).half());
        self.end_t = end;
        self.start_set = false;
        self.end_set = false;
        self.start_t < self.mid_t && self.mid_t < self.end_t
    }

    fn init_with_start(&mut self, parent: &Self) -> bool {
        if !self.init(parent.start_t, parent.mid_t) {
            return false;
        }
        self.quad[0] = parent.quad[0];
        self.tangent_start = parent.tangent_start;
        self.start_set = true;
        true
    }

    fn init_with_end(&mut self, parent: &Self) -> bool {
        if !self.init(parent.mid_t, parent.end_t) {
            return false;
        }
        self.quad[2] = parent.quad[2];
        self.tangent_end = parent.tangent_end;
        self.end_set = true;
        true
    }
}

fn check_quad_linear(quad: &[Pt; 3]) -> (Pt, ReductionType) {
    let degenerate_ab = degenerate_vector(quad[1] - quad[0]);
    let degenerate_bc = degenerate_vector(quad[2] - quad[1]);
    if degenerate_ab & degenerate_bc {
        return (Pt::zero(), ReductionType::Point);
    }
    if degenerate_ab | degenerate_bc {
        return (Pt::zero(), ReductionType::Line);
    }
    if !quad_in_line(quad) {
        return (Pt::zero(), ReductionType::Quad);
    }
    let t = find_quad_max_curvature(quad);
    if t == NF::ZERO || t == NF::ONE {
        return (Pt::zero(), ReductionType::Line);
    }
    (eval_quad_at(quad, t), ReductionType::Degenerate)
}

fn degenerate_vector(v: Pt) -> bool {
    !v.can_normalize()
}

fn quad_in_line(quad: &[Pt; 3]) -> bool {
    let mut pt_max = -1.0;
    let mut outer1 = 0;
    let mut outer2 = 0;
    for index in 0..2 {
        for inner in index + 1..3 {
            let test_diff = quad[inner] - quad[index];
            let test_max = test_diff.x.abs().max(test_diff.y.abs());
            if pt_max < test_max {
                outer1 = index;
                outer2 = inner;
                pt_max = test_max;
            }
        }
    }

    debug_assert!(outer1 <= 1);
    debug_assert!(outer2 >= 1 && outer2 <= 2);
    debug_assert!(outer1 < outer2);

    let mid = outer1 ^ outer2 ^ 3;
    const CURVATURE_SLOP: f32 = 0.000005;
    let line_slop = pt_max * pt_max * CURVATURE_SLOP;
    pt_to_line(quad[mid], quad[outer1], quad[outer2]) <= line_slop
}

fn pt_to_line(pt: Pt, line_start: Pt, line_end: Pt) -> f32 {
    let dxy = line_end - line_start;
    let ab0 = pt - line_start;
    let num_val = dxy.dot(ab0);
    let denom = dxy.dot(dxy);
    let t = num_val / denom;
    if t >= 0.0 && t <= 1.0 {
        let hit = Pt::from_xy(
            line_start.x * (1.0 - t) + line_end.x * t,
            line_start.y * (1.0 - t) + line_end.y * t,
        );
        hit.distance_to_sqd(pt)
    } else {
        pt.distance_to_sqd(line_start)
    }
}

fn intersect_quad_ray<'a>(line: &[Pt; 2], quad: &[Pt; 3], roots: &'a mut [NFE; 3]) -> &'a [NFE] {
    let vec = line[1] - line[0];
    let mut r = [0.0; 3];
    for n in 0..3 {
        r[n] = (quad[n].y - line[0].y) * vec.x - (quad[n].x - line[0].x) * vec.y;
    }
    let mut a = r[2];
    let mut b = r[1];
    let c = r[0];
    a += c - 2.0 * b;
    b -= c;

    let len = find_unit_quad_roots(a, 2.0 * b, c, roots);
    &roots[0..len]
}

fn points_within_dist(near_pt: Pt, far_pt: Pt, limit: f32) -> bool {
    near_pt.distance_to_sqd(far_pt) <= limit * limit
}

fn sharp_angle(quad: &[Pt; 3]) -> bool {
    let mut smaller = quad[1] - quad[0];
    let mut larger = quad[1] - quad[2];
    let smaller_len = smaller.length_sqd();
    let mut larger_len = larger.length_sqd();
    if smaller_len > larger_len {
        std::mem::swap(&mut smaller, &mut larger);
        larger_len = smaller_len;
    }

    if !smaller.set_length(larger_len) {
        return false;
    }

    let dot = smaller.dot(larger);
    dot > 0.0
}

fn pt_in_quad_bounds(quad: &[Pt; 3], pt: Pt, inv_res_scale: f32) -> bool {
    let x_min = quad[0].x.min(quad[1].x).min(quad[2].x);
    if pt.x + inv_res_scale < x_min {
        return false;
    }

    let x_max = quad[0].x.max(quad[1].x).max(quad[2].x);
    if pt.x - inv_res_scale > x_max {
        return false;
    }

    let y_min = quad[0].y.min(quad[1].y).min(quad[2].y);
    if pt.y + inv_res_scale < y_min {
        return false;
    }

    let y_max = quad[0].y.max(quad[1].y).max(quad[2].y);
    if pt.y - inv_res_scale > y_max {
        return false;
    }

    true
}

fn check_cubic_linear(
    cubic: &[Pt; 4],
    reduction: &mut [Pt; 3],
    tangent_pt: Option<&mut Pt>,
) -> ReductionType {
    let degenerate_ab = degenerate_vector(cubic[1] - cubic[0]);
    let degenerate_bc = degenerate_vector(cubic[2] - cubic[1]);
    let degenerate_cd = degenerate_vector(cubic[3] - cubic[2]);
    if degenerate_ab & degenerate_bc & degenerate_cd {
        return ReductionType::Point;
    }

    if degenerate_ab as i32 + degenerate_bc as i32 + degenerate_cd as i32 == 2 {
        return ReductionType::Line;
    }

    if !cubic_in_line(cubic) {
        if let Some(tangent_pt) = tangent_pt {
            *tangent_pt = if degenerate_ab { cubic[2] } else { cubic[1] };
        }
        return ReductionType::Quad;
    }

    let mut t_values = [NF::ZERO; 3];
    let t_values = find_cubic_max_curvature(cubic, &mut t_values).to_vec();
    let mut r_count = 0;
    for t in t_values {
        if 0.0 >= t.get() || t.get() >= 1.0 {
            continue;
        }
        reduction[r_count] = eval_cubic_pos_at(cubic, t);
        if reduction[r_count] != cubic[0] && reduction[r_count] != cubic[3] {
            r_count += 1;
        }
    }

    match r_count {
        0 => ReductionType::Line,
        1 => ReductionType::Degenerate,
        2 => ReductionType::Degenerate2,
        3 => ReductionType::Degenerate3,
        _ => unreachable!(),
    }
}

fn cubic_in_line(cubic: &[Pt; 4]) -> bool {
    let mut pt_max = -1.0;
    let mut outer1 = 0;
    let mut outer2 = 0;
    for index in 0..3 {
        for inner in index + 1..4 {
            let test_diff = cubic[inner] - cubic[index];
            let test_max = test_diff.x.abs().max(test_diff.y.abs());
            if pt_max < test_max {
                outer1 = index;
                outer2 = inner;
                pt_max = test_max;
            }
        }
    }
    debug_assert!(outer1 <= 2);
    debug_assert!(outer2 >= 1 && outer2 <= 3);
    debug_assert!(outer1 < outer2);
    let mid1 = (1 + (2 >> outer2)) >> outer1;
    debug_assert!(mid1 <= 2);
    debug_assert!(outer1 != mid1 && outer2 != mid1);
    let mid2 = outer1 ^ outer2 ^ mid1;
    debug_assert!(mid2 >= 1 && mid2 <= 3);
    debug_assert!(mid2 != outer1 && mid2 != outer2 && mid2 != mid1);
    let line_slop = pt_max * pt_max * 0.00001;

    pt_to_line(cubic[mid1], cubic[outer1], cubic[outer2]) <= line_slop
        && pt_to_line(cubic[mid2], cubic[outer1], cubic[outer2]) <= line_slop
}

/// Resolution scale for stroking under `transform`, as in the
/// old backend: the larger column length, or 1 when degenerate.
pub fn compute_resolution_scale(transform: usvg::Transform) -> f32 {
    let sx = Pt::from_xy(transform.sx, transform.kx).length();
    let sy = Pt::from_xy(transform.ky, transform.sy).length();
    if sx.is_finite() && sy.is_finite() {
        let scale = sx.max(sy);
        if scale > 0.0 {
            return scale;
        }
    }
    1.0
}

/// Stroke `path` in user space and return the outline path,
/// also in user space. `dash` is the dash array and offset to
/// apply first; an invalid dash specification strokes solid,
/// as in the old backend. Returns `None` when stroking fails
/// or the width is not positive and finite.
pub fn stroke_outline(
    path: &usvg::geom::path::Path,
    width: f32,
    cap: usvg::LineCap,
    join: usvg::LineJoin,
    miter_limit: f32,
    res_scale: f32,
    dash: Option<(&[f32], f32)>,
) -> Option<usvg::geom::path::Path> {
    if !(width > 0.0) || !width.is_finite() {
        return None;
    }
    let segs: Vec<Seg> = path
        .segments()
        .map(|seg| match seg {
            usvg::geom::path::PathSegment::MoveTo(p) => Seg::MoveTo(Pt::from_xy(p.x, p.y)),
            usvg::geom::path::PathSegment::LineTo(p) => Seg::LineTo(Pt::from_xy(p.x, p.y)),
            usvg::geom::path::PathSegment::QuadTo(p1, p2) => {
                Seg::QuadTo(Pt::from_xy(p1.x, p1.y), Pt::from_xy(p2.x, p2.y))
            }
            usvg::geom::path::PathSegment::CubicTo(p1, p2, p3) => Seg::CubicTo(
                Pt::from_xy(p1.x, p1.y),
                Pt::from_xy(p2.x, p2.y),
                Pt::from_xy(p3.x, p3.y),
            ),
            usvg::geom::path::PathSegment::Close => Seg::Close,
        })
        .collect();

    let dashed_owned;
    let segs: &[Seg] = match dash {
        Some((array, offset)) => match StrokeDash::new(array.to_vec(), offset) {
            Some(dash) => {
                dashed_owned = dash_impl(&segs, &dash, res_scale)?;
                &dashed_owned
            }
            None => &segs,
        },
        None => &segs,
    };

    let outline = Stroker::new().stroke_inner(segs, width, miter_limit, cap, join, res_scale)?;

    let mut builder = usvg::geom::path::PathBuilder::new();
    for seg in outline {
        match seg {
            Seg::MoveTo(p) => builder.move_to(p.x, p.y),
            Seg::LineTo(p) => builder.line_to(p.x, p.y),
            Seg::QuadTo(p1, p2) => builder.quad_to(p1.x, p1.y, p2.x, p2.y),
            Seg::CubicTo(p1, p2, p3) => builder.cubic_to(p1.x, p1.y, p2.x, p2.y, p3.x, p3.y),
            Seg::Close => builder.close(),
        }
    }
    builder.finish()
}

// Antialiased hairline stroking, following the Skia hairline
// walker (SkScan_Hairline) as implemented by the tiny-skia
// scan module. Used for solid strokes at most one device
// pixel wide, where the old backend drew hairlines instead
// of stroking outlines.

type FDot6 = i32;
type FDot16 = i32;

const FDOT16_ONE: FDot16 = 1 << 16;
const FDOT16_HALF: FDot16 = 1 << 15;

fn fdot6_from_f32(n: f32) -> FDot6 {
    (n * 64.0) as i32
}

fn fdot6_floor(n: FDot6) -> i32 {
    n >> 6
}

fn fdot6_ceil(n: FDot6) -> i32 {
    (n + 63) >> 6
}

fn fdot6_round(n: FDot6) -> i32 {
    (n + 32) >> 6
}

fn fdot6_to_fdot16(n: FDot6) -> FDot16 {
    n << 10
}

fn fdot16_floor_to_i32(x: FDot16) -> i32 {
    x >> 16
}

fn fdot16_ceil_to_i32(x: FDot16) -> i32 {
    (x + FDOT16_ONE - 1) >> 16
}

fn fdot16_fast_div(a: FDot6, b: FDot6) -> FDot16 {
    debug_assert!(b != 0);
    a.wrapping_shl(16) / b
}

fn fdot6_small_scale(value: u8, dot6: FDot6) -> u8 {
    ((i32::from(value) * dot6) >> 6) as u8
}

fn i32_to_alpha(a: i32) -> u8 {
    (a & 0xff) as u8
}

fn saturate_from_f32(x: f32) -> i32 {
    const MAX_FITS: f32 = 2147483520.0;
    const MIN_FITS: f32 = -MAX_FITS;
    let x = if x < MAX_FITS { x } else { MAX_FITS };
    let x = if x > MIN_FITS { x } else { MIN_FITS };
    x as i32
}

/// Coverage sink for the hairline walker. Alpha values are
/// coverage bytes in 0..255, matching the old backend blitter
/// runs.
pub trait HairBlitter {
    fn blit_v(&mut self, x: u32, y: u32, height: u32, alpha: u8);
    fn blit_anti_h(
        &mut self,
        x: u32,
        y: u32,
        aa: &mut [u8],
        runs: &mut [Option<std::num::NonZeroU16>],
    );
    fn blit_anti_h2(&mut self, x: u32, y: u32, alpha0: u8, alpha1: u8);
    fn blit_anti_v2(&mut self, x: u32, y: u32, alpha0: u8, alpha1: u8);
}

fn alpha_runs_break_at(aa: &mut [u8], runs: &mut [Option<std::num::NonZeroU16>], mut x: i32) {
    let mut alpha_i = 0usize;
    let mut run_i = 0usize;
    while x > 0 {
        let n = runs[run_i].unwrap().get();
        let n_usize = usize::from(n);
        let n_i32 = i32::from(n);
        if x < n_i32 {
            aa[alpha_i + x as usize] = aa[alpha_i];
            runs[0] = std::num::NonZeroU16::new(x as u16);
            runs[x as usize] = std::num::NonZeroU16::new((n_i32 - x) as u16);
            break;
        }
        run_i += n_usize;
        alpha_i += n_usize;
        x -= n_i32;
    }
}

fn compute_anti_width(runs: &[Option<std::num::NonZeroU16>]) -> u32 {
    let mut i = 0usize;
    let mut width = 0u32;
    while let Some(count) = runs[i] {
        width += u32::from(count.get());
        i += usize::from(count.get());
    }
    width
}

struct RectClipBlitter<'a> {
    blitter: &'a mut dyn HairBlitter,
    clip: usvg::IntRect,
}

impl HairBlitter for RectClipBlitter<'_> {
    fn blit_anti_h(
        &mut self,
        x: u32,
        y: u32,
        mut antialias: &mut [u8],
        mut runs: &mut [Option<std::num::NonZeroU16>],
    ) {
        fn y_in_rect(y: u32, rect: usvg::IntRect) -> bool {
            (y as i32 - rect.top()) < rect.height() as i32
        }

        if !y_in_rect(y, self.clip) || x >= self.clip.right() as u32 {
            return;
        }

        let mut x0 = x as i32;
        let mut x1 = x0 + compute_anti_width(runs) as i32;

        if x1 <= self.clip.left() {
            return;
        }

        debug_assert!(x0 < x1);
        if x0 < self.clip.left() {
            let dx = self.clip.left() - x0;
            alpha_runs_break_at(antialias, runs, dx);
            antialias = &mut antialias[dx as usize..];
            runs = &mut runs[dx as usize..];
            x0 = self.clip.left();
        }

        debug_assert!(x0 < x1 && runs[(x1 - x0) as usize].is_none());
        if x1 > self.clip.right() {
            x1 = self.clip.right();
            alpha_runs_break_at(antialias, runs, x1 - x0);
            runs[(x1 - x0) as usize] = None;
        }

        debug_assert!(x0 < x1 && runs[(x1 - x0) as usize].is_none());
        debug_assert!(compute_anti_width(runs) as i32 == x1 - x0);

        self.blitter.blit_anti_h(x0 as u32, y, antialias, runs);
    }

    fn blit_v(&mut self, x: u32, y: u32, height: u32, alpha: u8) {
        fn x_in_rect(x: u32, rect: usvg::IntRect) -> bool {
            (x as i32 - rect.left()) < rect.width() as i32
        }

        if !x_in_rect(x, self.clip) {
            return;
        }

        let mut y0 = y as i32;
        let mut y1 = y0 + height as i32;

        if y0 < self.clip.top() {
            y0 = self.clip.top();
        }
        if y1 > self.clip.bottom() {
            y1 = self.clip.bottom();
        }

        if y0 < y1 {
            self.blitter.blit_v(x, y0 as u32, (y1 - y0) as u32, alpha);
        }
    }

    fn blit_anti_h2(&mut self, x: u32, y: u32, alpha0: u8, alpha1: u8) {
        self.blit_anti_h(
            x,
            y,
            &mut [alpha0, alpha1],
            &mut [
                std::num::NonZeroU16::new(1),
                std::num::NonZeroU16::new(1),
                None,
            ],
        );
    }

    fn blit_anti_v2(&mut self, x: u32, y: u32, alpha0: u8, alpha1: u8) {
        self.blit_anti_h(
            x,
            y,
            &mut [alpha0],
            &mut [std::num::NonZeroU16::new(1), None],
        );
        self.blit_anti_h(
            x,
            y + 1,
            &mut [alpha1],
            &mut [std::num::NonZeroU16::new(1), None],
        );
    }
}

fn call_hline_blitter(
    mut x: u32,
    y: Option<u32>,
    mut count: u32,
    alpha: u8,
    blitter: &mut dyn HairBlitter,
) {
    const HLINE_STACK_BUFFER: usize = 100;

    loop {
        let mut n = count.min(HLINE_STACK_BUFFER as u32);
        debug_assert!(n <= u16::MAX as u32);
        let mut aa = vec![alpha; n as usize];
        let mut runs: Vec<Option<std::num::NonZeroU16>> = vec![None; n as usize + 1];
        runs[0] = std::num::NonZeroU16::new(n as u16);
        if let Some(y) = y {
            blitter.blit_anti_h(x, y, &mut aa, &mut runs);
        }
        x += n;

        if n >= count || count == 0 {
            break;
        }
        count -= n;
        n = count;
    }
}

#[derive(Copy, Clone, Debug)]
struct ClipRect {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
}

impl ClipRect {
    fn left(&self) -> f32 {
        self.l
    }
    fn top(&self) -> f32 {
        self.t
    }
    fn right(&self) -> f32 {
        self.r
    }
    fn bottom(&self) -> f32 {
        self.b
    }
    fn width(&self) -> f32 {
        self.r - self.l
    }
    fn height(&self) -> f32 {
        self.b - self.t
    }
    fn from_ltrb(l: f32, t: f32, r: f32, b: f32) -> Option<Self> {
        if r > l && b > t {
            Some(ClipRect { l, t, r, b })
        } else {
            None
        }
    }
    fn outset(&self, dx: f32, dy: f32) -> Self {
        ClipRect {
            l: self.l - dx,
            t: self.t - dy,
            r: self.r + dx,
            b: self.b + dy,
        }
    }
}

fn sect_with_horizontal(src: &[Pt; 2], y: f32) -> f32 {
    let dy = src[1].y - src[0].y;
    if dy.is_nearly_zero() {
        (src[0].x + src[1].x) * 0.5
    } else {
        let x0 = f64::from(src[0].x);
        let y0 = f64::from(src[0].y);
        let x1 = f64::from(src[1].x);
        let y1 = f64::from(src[1].y);
        let result = x0 + (f64::from(y) - y0) * (x1 - x0) / (y1 - y0);
        pin_unsorted_f64(result, x0, x1) as f32
    }
}

fn sect_with_vertical(src: &[Pt; 2], x: f32) -> f32 {
    let dx = src[1].x - src[0].x;
    if dx.is_nearly_zero() {
        (src[0].y + src[1].y) * 0.5
    } else {
        let x0 = f64::from(src[0].x);
        let y0 = f64::from(src[0].y);
        let x1 = f64::from(src[1].x);
        let y1 = f64::from(src[1].y);
        let result = y0 + (f64::from(x) - x0) * (y1 - y0) / (x1 - x0);
        result as f32
    }
}

fn sect_clamp_with_vertical(src: &[Pt; 2], x: f32) -> f32 {
    let y = sect_with_vertical(src, x);
    pin_unsorted_f32(y, src[0].y, src[1].y)
}

fn pin_unsorted_f32(value: f32, mut limit0: f32, mut limit1: f32) -> f32 {
    if limit1 < limit0 {
        std::mem::swap(&mut limit0, &mut limit1);
    }
    debug_assert!(limit0 <= limit1);
    if value < limit0 {
        limit0
    } else if value > limit1 {
        limit1
    } else {
        value
    }
}

fn pin_unsorted_f64(value: f64, mut limit0: f64, mut limit1: f64) -> f64 {
    if limit1 < limit0 {
        std::mem::swap(&mut limit0, &mut limit1);
    }
    debug_assert!(limit0 <= limit1);
    if value < limit0 {
        limit0
    } else if value > limit1 {
        limit1
    } else {
        value
    }
}

fn nested_lt(a: f32, b: f32, dim: f32) -> bool {
    a <= b && (a < b || dim > 0.0)
}

fn contains_no_empty_check(outer: &ClipRect, inner: &ClipRect) -> bool {
    outer.left() <= inner.left()
        && outer.top() <= inner.top()
        && outer.right() >= inner.right()
        && outer.bottom() >= inner.bottom()
}

fn line_intersect(src: &[Pt; 2], clip: &ClipRect, dst: &mut [Pt; 2]) -> bool {
    let bounds = ClipRect::from_ltrb(
        src[0].x.min(src[1].x),
        src[0].y.min(src[1].y),
        src[0].x.max(src[1].x),
        src[0].y.max(src[1].y),
    );

    if let Some(bounds) = bounds {
        if contains_no_empty_check(clip, &bounds) {
            dst.copy_from_slice(src);
            return true;
        }

        if nested_lt(bounds.right(), clip.left(), bounds.width())
            || nested_lt(clip.right(), bounds.left(), bounds.width())
            || nested_lt(bounds.bottom(), clip.top(), bounds.height())
            || nested_lt(clip.bottom(), bounds.top(), bounds.height())
        {
            return false;
        }
    }

    let (index0, index1) = if src[0].y < src[1].y { (0, 1) } else { (1, 0) };

    let mut tmp = *src;

    if tmp[index0].y < clip.top() {
        tmp[index0] = Pt::from_xy(sect_with_horizontal(src, clip.top()), clip.top());
    }

    if tmp[index1].y > clip.bottom() {
        tmp[index1] = Pt::from_xy(sect_with_horizontal(src, clip.bottom()), clip.bottom());
    }

    let (index0, index1) = if tmp[0].x < tmp[1].x { (0, 1) } else { (1, 0) };

    if tmp[index1].x <= clip.left() || tmp[index0].x >= clip.right() {
        if tmp[0].x != tmp[1].x || tmp[0].x < clip.left() || tmp[0].x > clip.right() {
            return false;
        }
    }

    if tmp[index0].x < clip.left() {
        tmp[index0] = Pt::from_xy(clip.left(), sect_with_vertical(src, clip.left()));
    }

    if tmp[index1].x > clip.right() {
        tmp[index1] = Pt::from_xy(clip.right(), sect_with_vertical(src, clip.right()));
    }

    dst.copy_from_slice(&tmp);
    true
}

fn anti_hair_line_rgn(points: &[Pt], clip: Option<usvg::IntRect>, blitter: &mut dyn HairBlitter) {
    let max = 32767.0;
    let fixed_bounds = ClipRect::from_ltrb(-max, -max, max, max).unwrap();

    let clip_bounds = clip.map(|c| {
        ClipRect {
            l: c.left() as f32,
            t: c.top() as f32,
            r: c.right() as f32,
            b: c.bottom() as f32,
        }
        .outset(1.0, 1.0)
    });

    for i in 0..points.len() - 1 {
        let mut pts = [Pt::zero(); 2];

        if !line_intersect(&[points[i], points[i + 1]], &fixed_bounds, &mut pts) {
            continue;
        }

        if let Some(clip_bounds) = clip_bounds {
            let tmp = pts;
            if !line_intersect(&tmp, &clip_bounds, &mut pts) {
                continue;
            }
        }

        let x0 = fdot6_from_f32(pts[0].x);
        let y0 = fdot6_from_f32(pts[0].y);
        let x1 = fdot6_from_f32(pts[1].x);
        let y1 = fdot6_from_f32(pts[1].y);

        if let Some(clip) = clip {
            let left = x0.min(x1);
            let top = y0.min(y1);
            let right = x0.max(x1);
            let bottom = y0.max(y1);

            let ir = usvg::IntRect::from_ltrb(
                fdot6_floor(left) - 1,
                fdot6_floor(top) - 1,
                fdot6_ceil(right) + 1,
                fdot6_ceil(bottom) + 1,
            );
            let ir = match ir {
                Some(v) => v,
                None => return,
            };

            if clip.intersect(&ir).is_none() {
                continue;
            }

            if !clip.contains(&ir) {
                if let Some(subclip) = clip.intersect(&ir) {
                    do_anti_hairline(x0, y0, x1, y1, Some(subclip), blitter);
                }
                continue;
            }
        }

        do_anti_hairline(x0, y0, x1, y1, None, blitter);
    }
}

#[derive(Copy, Clone, Debug)]
enum BlitterKind {
    HLine,
    Horish,
    VLine,
    Vertish,
}

fn bad_int(x: i32) -> i32 {
    x & -x
}

fn any_bad_ints(a: i32, b: i32, c: i32, d: i32) -> i32 {
    (bad_int(a) | bad_int(b) | bad_int(c) | bad_int(d)) >> 31
}

fn contribution_64(ordinate: FDot6) -> i32 {
    let result = ((ordinate - 1) & 63) + 1;
    debug_assert!(result > 0 && result <= 64);
    result
}

fn hair_draw_cap(
    blitter: &mut dyn HairBlitter,
    kind: BlitterKind,
    x: u32,
    mut fy: FDot16,
    slope: FDot16,
    mod64: i32,
) -> FDot16 {
    fy += FDOT16_ONE / 2;
    fy = fy.max(0);
    match kind {
        BlitterKind::HLine => {
            let y = (fy >> 16) as u32;
            let a = i32_to_alpha(fy >> 8);

            let mut ma = fdot6_small_scale(a, mod64);
            if ma != 0 {
                call_hline_blitter(x, Some(y), 1, ma, blitter);
            }

            ma = fdot6_small_scale(255 - a, mod64);
            if ma != 0 {
                call_hline_blitter(x, y.checked_sub(1), 1, ma, blitter);
            }

            fy - FDOT16_ONE / 2
        }
        BlitterKind::Horish => {
            let lower_y = (fy >> 16) as u32;
            let a = i32_to_alpha(fy >> 8);
            let a0 = fdot6_small_scale(255 - a, mod64);
            let a1 = fdot6_small_scale(a, mod64);
            blitter.blit_anti_v2(x, lower_y.max(1) - 1, a0, a1);

            fy + slope - FDOT16_ONE / 2
        }
        BlitterKind::VLine => {
            let x_px = (fy >> 16) as u32;
            let a = i32_to_alpha(fy >> 8);

            let mut ma = fdot6_small_scale(a, mod64);
            if ma != 0 {
                blitter.blit_v(x_px, x, 1, ma);
            }

            ma = fdot6_small_scale(255 - a, mod64);
            if ma != 0 {
                blitter.blit_v(x_px.max(1) - 1, x, 1, ma);
            }

            fy - FDOT16_ONE / 2
        }
        BlitterKind::Vertish => {
            let x_px = (fy >> 16) as u32;
            let a = i32_to_alpha(fy >> 8);
            blitter.blit_anti_h2(
                x_px.max(1) - 1,
                x,
                fdot6_small_scale(255 - a, mod64),
                fdot6_small_scale(a, mod64),
            );

            fy + slope - FDOT16_ONE / 2
        }
    }
}

fn hair_draw_line(
    blitter: &mut dyn HairBlitter,
    kind: BlitterKind,
    mut x: u32,
    stop_x: u32,
    mut fy: FDot16,
    slope: FDot16,
) -> FDot16 {
    fy += FDOT16_ONE / 2;
    match kind {
        BlitterKind::HLine => {
            let count = stop_x - x;
            fy = fy.max(0);
            let y = (fy >> 16) as u32;
            let mut a = i32_to_alpha(fy >> 8);

            if a != 0 {
                call_hline_blitter(x, Some(y), count, a, blitter);
            }

            a = 255 - a;
            if a != 0 {
                call_hline_blitter(x, y.checked_sub(1), count, a, blitter);
            }

            fy - FDOT16_ONE / 2
        }
        BlitterKind::Horish => {
            debug_assert!(x < stop_x);
            loop {
                fy = fy.max(0);
                let lower_y = (fy >> 16) as u32;
                let a = i32_to_alpha(fy >> 8);
                blitter.blit_anti_v2(x, lower_y.max(1) - 1, 255 - a, a);
                fy += slope;

                x += 1;
                if x >= stop_x {
                    break;
                }
            }
            fy - FDOT16_ONE / 2
        }
        BlitterKind::VLine => {
            let count = stop_x - x;
            fy = fy.max(0);
            let x_px = (fy >> 16) as u32;
            let mut a = i32_to_alpha(fy >> 8);

            if a != 0 {
                blitter.blit_v(x_px, x, count, a);
            }

            a = 255 - a;
            if a != 0 {
                blitter.blit_v(x_px.max(1) - 1, x, count, a);
            }

            fy - FDOT16_ONE / 2
        }
        BlitterKind::Vertish => {
            debug_assert!(x < stop_x);
            loop {
                fy = fy.max(0);
                let x_px = (fy >> 16) as u32;
                let a = i32_to_alpha(fy >> 8);
                blitter.blit_anti_h2(x_px.max(1) - 1, x, 255 - a, a);
                fy += slope;

                x += 1;
                if x >= stop_x {
                    break;
                }
            }
            fy - FDOT16_ONE / 2
        }
    }
}

fn do_anti_hairline(
    mut x0: FDot6,
    mut y0: FDot6,
    mut x1: FDot6,
    mut y1: FDot6,
    mut clip_opt: Option<usvg::IntRect>,
    blitter: &mut dyn HairBlitter,
) {
    if any_bad_ints(x0, y0, x1, y1) != 0 {
        return;
    }

    debug_assert!(fdot6_can_convert_to_fdot16(x0));
    debug_assert!(fdot6_can_convert_to_fdot16(y0));
    debug_assert!(fdot6_can_convert_to_fdot16(x1));
    debug_assert!(fdot6_can_convert_to_fdot16(y1));

    if (x1 - x0).abs() > fdot6_from_i32(511) || (y1 - y0).abs() > fdot6_from_i32(511) {
        let hx = (x0 >> 1) + (x1 >> 1);
        let hy = (y0 >> 1) + (y1 >> 1);
        do_anti_hairline(x0, y0, hx, hy, clip_opt, blitter);
        do_anti_hairline(hx, hy, x1, y1, clip_opt, blitter);
        return;
    }

    let mut scale_start;
    let mut scale_stop;
    let mut istart;
    let mut istop;
    let mut fstart;
    let slope;
    let blitter_kind;

    if (x1 - x0).abs() > (y1 - y0).abs() {
        if x0 > x1 {
            std::mem::swap(&mut x0, &mut x1);
            std::mem::swap(&mut y0, &mut y1);
        }

        istart = fdot6_floor(x0);
        istop = fdot6_ceil(x1);
        fstart = fdot6_to_fdot16(y0);
        if y0 == y1 {
            slope = 0;
            blitter_kind = BlitterKind::HLine;
        } else {
            slope = fdot16_fast_div(y1 - y0, x1 - x0);
            debug_assert!(slope >= -FDOT16_ONE && slope <= FDOT16_ONE);
            fstart += (slope * (32 - (x0 & 63)) + 32) >> 6;
            blitter_kind = BlitterKind::Horish;
        }

        debug_assert!(istop > istart);
        if istop - istart == 1 {
            scale_start = x1 - x0;
            debug_assert!(scale_start >= 0 && scale_start <= 64);
            scale_stop = 0;
        } else {
            scale_start = 64 - (x0 & 63);
            scale_stop = x1 & 63;
        }

        if let Some(clip) = clip_opt {
            if istart >= clip.right() || istop <= clip.left() {
                return;
            }

            if istart < clip.left() {
                fstart += slope * (clip.left() - istart);
                istart = clip.left();
                scale_start = 64;
                if istop - istart == 1 {
                    scale_start = contribution_64(x1);
                    scale_stop = 0;
                }
            }

            if istop > clip.right() {
                istop = clip.right();
                scale_stop = 0;
            }

            debug_assert!(istart <= istop);
            if istart == istop {
                return;
            }

            let (mut top, mut bottom) = if slope >= 0 {
                let top = fdot16_floor_to_i32(fstart - FDOT16_HALF);
                let bottom =
                    fdot16_ceil_to_i32(fstart + (istop - istart - 1) * slope + FDOT16_HALF);
                (top, bottom)
            } else {
                let bottom = fdot16_ceil_to_i32(fstart + FDOT16_HALF);
                let top = fdot16_floor_to_i32(fstart + (istop - istart - 1) * slope - FDOT16_HALF);
                (top, bottom)
            };

            top -= 1;
            bottom += 1;

            if top >= clip.bottom() || bottom <= clip.top() {
                return;
            }

            if clip.top() <= top && clip.bottom() >= bottom {
                clip_opt = None;
            }
        }
    } else {
        if y0 > y1 {
            std::mem::swap(&mut x0, &mut x1);
            std::mem::swap(&mut y0, &mut y1);
        }

        istart = fdot6_floor(y0);
        istop = fdot6_ceil(y1);
        fstart = fdot6_to_fdot16(x0);
        if x0 == x1 {
            if y0 == y1 {
                return;
            }
            slope = 0;
            blitter_kind = BlitterKind::VLine;
        } else {
            slope = fdot16_fast_div(x1 - x0, y1 - y0);
            debug_assert!(slope <= FDOT16_ONE && slope >= -FDOT16_ONE);
            fstart += (slope * (32 - (y0 & 63)) + 32) >> 6;
            blitter_kind = BlitterKind::Vertish;
        }

        debug_assert!(istop > istart);
        if istop - istart == 1 {
            scale_start = y1 - y0;
            debug_assert!(scale_start >= 0 && scale_start <= 64);
            scale_stop = 0;
        } else {
            scale_start = 64 - (y0 & 63);
            scale_stop = y1 & 63;
        }

        if let Some(clip) = clip_opt {
            if istart >= clip.bottom() || istop <= clip.top() {
                return;
            }

            if istart < clip.top() {
                fstart += slope * (clip.top() - istart);
                istart = clip.top();
                scale_start = 64;
                if istop - istart == 1 {
                    scale_start = contribution_64(y1);
                    scale_stop = 0;
                }
            }
            if istop > clip.bottom() {
                istop = clip.bottom();
                scale_stop = 0;
            }

            debug_assert!(istart <= istop);
            if istart == istop {
                return;
            }

            let (mut left, mut right) = if slope >= 0 {
                let left = fdot16_floor_to_i32(fstart - FDOT16_HALF);
                let right = fdot16_ceil_to_i32(fstart + (istop - istart - 1) * slope + FDOT16_HALF);
                (left, right)
            } else {
                let right = fdot16_ceil_to_i32(fstart + FDOT16_HALF);
                let left = fdot16_floor_to_i32(fstart + (istop - istart - 1) * slope - FDOT16_HALF);
                (left, right)
            };

            left -= 1;
            right += 1;

            if left >= clip.right() || right <= clip.left() {
                return;
            }

            if clip.left() <= left && clip.right() >= right {
                clip_opt = None;
            }
        }
    }

    let mut clip_blitter;
    let blitter: &mut dyn HairBlitter = if let Some(clip) = clip_opt {
        clip_blitter = RectClipBlitter { blitter, clip };
        &mut clip_blitter
    } else {
        blitter
    };

    debug_assert!(istart >= 0);
    let mut istart = istart as u32;

    debug_assert!(istop >= 0);
    let istop = istop as u32;

    fstart = hair_draw_cap(blitter, blitter_kind, istart, fstart, slope, scale_start);
    istart += 1;
    let full_spans = istop - istart - (scale_stop > 0) as u32;
    if full_spans > 0 {
        fstart = hair_draw_line(
            blitter,
            blitter_kind,
            istart,
            istart + full_spans,
            fstart,
            slope,
        );
    }

    if scale_stop > 0 {
        hair_draw_cap(blitter, blitter_kind, istop - 1, fstart, slope, scale_stop);
    }
}

fn fdot6_from_i32(n: i32) -> FDot6 {
    debug_assert!(n as i16 as i32 == n);
    n << 6
}

fn fdot6_can_convert_to_fdot16(n: FDot6) -> bool {
    let max_dot6 = i32::MAX >> (16 - 6);
    n.abs() <= max_dot6
}

const MAX_CUBIC_SUBDIVIDE_LEVEL: u8 = 9;
const MAX_QUAD_SUBDIVIDE_LEVEL: u8 = 5;

fn extend_pts(
    line_cap: usvg::LineCap,
    prev_verb: Verb,
    next_verb: Option<Verb>,
    points: &mut [Pt],
) {
    debug_assert!(!points.is_empty());
    debug_assert!(line_cap != usvg::LineCap::Butt);

    let cap_outset = if line_cap == usvg::LineCap::Square {
        0.5
    } else {
        FLOAT_PI / 8.0
    };
    if prev_verb == Verb::Move {
        let first = points[0];
        let mut offset = 0;
        let mut controls = points.len() - 1;
        let mut tangent;
        loop {
            offset += 1;
            tangent = first - points[offset];

            if !tangent.is_zero() {
                break;
            }

            controls -= 1;
            if controls == 0 {
                break;
            }
        }

        if tangent.is_zero() {
            tangent = Pt::from_xy(1.0, 0.0);
            controls = points.len() - 1;
        } else {
            tangent.normalize();
        }

        offset = 0;
        loop {
            points[offset].x += tangent.x * cap_outset;
            points[offset].y += tangent.y * cap_outset;

            offset += 1;
            controls += 1;
            if controls >= points.len() {
                break;
            }
        }
    }

    if matches!(next_verb, Some(Verb::Move) | Some(Verb::Close) | None) {
        let last = *points.last().unwrap();
        let mut offset = points.len() - 1;
        let mut controls = points.len() - 1;
        let mut tangent;
        loop {
            offset -= 1;
            tangent = last - points[offset];

            if !tangent.is_zero() {
                break;
            }

            controls -= 1;
            if controls == 0 {
                break;
            }
        }

        if tangent.is_zero() {
            tangent = Pt::from_xy(-1.0, 0.0);
            controls = points.len() - 1;
        } else {
            tangent.normalize();
        }

        offset = points.len() - 1;
        loop {
            points[offset].x += tangent.x * cap_outset;
            points[offset].y += tangent.y * cap_outset;

            offset -= 1;
            controls += 1;
            if controls >= points.len() {
                break;
            }
        }
    }
}

fn hair_quad2(
    points: &[Pt; 3],
    clip: Option<usvg::IntRect>,
    level: u8,
    blitter: &mut dyn HairBlitter,
) {
    debug_assert!(level <= MAX_QUAD_SUBDIVIDE_LEVEL);

    let coeff = QuadCoeff::from_points(points);

    const MAX_POINTS: usize = (1 << MAX_QUAD_SUBDIVIDE_LEVEL) + 1;
    let lines = 1usize << level;
    debug_assert!(lines < MAX_POINTS);

    let mut tmp = [Pt::zero(); MAX_POINTS];
    tmp[0] = points[0];

    let mut t = 0.0f32;
    let dt = 1.0 / lines as f32;
    for i in 1..lines {
        t += dt;
        tmp[i] = coeff.eval(t);
    }

    tmp[lines] = points[2];
    anti_hair_line_rgn(&tmp[0..lines + 1], clip, blitter);
}

fn compute_quad_level(points: &[Pt; 3]) -> u8 {
    let d = compute_int_quad_dist(points);
    let mut level = (33 - d.leading_zeros()) >> 1;
    if level > MAX_QUAD_SUBDIVIDE_LEVEL as u32 {
        level = MAX_QUAD_SUBDIVIDE_LEVEL as u32;
    }
    level as u8
}

fn compute_int_quad_dist(points: &[Pt; 3]) -> u32 {
    let dx = ((points[0].x + points[2].x).half() - points[1].x).abs();
    let dy = ((points[0].y + points[2].y).half() - points[1].y).abs();

    let idx = saturate_from_f32(dx.ceil()) as u32;
    let idy = saturate_from_f32(dy.ceil()) as u32;

    if idx > idy {
        idx + (idy >> 1)
    } else {
        idy + (idx >> 1)
    }
}

fn hair_cubic(points: &[Pt; 4], clip: Option<usvg::IntRect>, blitter: &mut dyn HairBlitter) {
    if quick_cubic_niceness_check(points) {
        hair_cubic2(points, clip, blitter);
    } else {
        let mut tmp = [Pt::zero(); 13];
        let mut t_values = new_t_values();

        let count = chop_cubic_at_max_curvature(points, &mut t_values, &mut tmp);
        for i in 0..count {
            let offset = i * 3;
            let new_points: [Pt; 4] = tmp[offset..offset + 4].try_into().unwrap();
            hair_cubic2(&new_points, clip, blitter);
        }
    }
}

fn quick_cubic_niceness_check(points: &[Pt; 4]) -> bool {
    lt_90(points[1], points[0], points[3])
        && lt_90(points[2], points[0], points[3])
        && lt_90(points[1], points[3], points[0])
        && lt_90(points[2], points[3], points[0])
}

fn lt_90(p0: Pt, pivot: Pt, p2: Pt) -> bool {
    (p0 - pivot).dot(p2 - pivot) >= 0.0
}

fn hair_cubic2(points: &[Pt; 4], clip: Option<usvg::IntRect>, blitter: &mut dyn HairBlitter) {
    let lines = compute_cubic_segments(points);
    debug_assert!(lines > 0);
    if lines == 1 {
        anti_hair_line_rgn(&[points[0], points[3]], clip, blitter);
        return;
    }

    let coeff = CubicCoeff::from_points(points);

    const MAX_POINTS: usize = (1 << MAX_CUBIC_SUBDIVIDE_LEVEL) + 1;
    debug_assert!(lines < MAX_POINTS);
    let mut tmp = [Pt::zero(); MAX_POINTS];

    let dt = 1.0 / lines as f32;
    let mut t = 0.0f32;

    tmp[0] = points[0];
    for i in 1..lines {
        t += dt;
        tmp[i] = coeff.eval(t);
    }

    if tmp.iter().all(|p| p.is_finite()) {
        tmp[lines] = points[3];
        anti_hair_line_rgn(&tmp[0..lines + 1], clip, blitter);
    }
}

fn compute_cubic_segments(points: &[Pt; 4]) -> usize {
    let (p0, p1, p2, p3) = (points[0], points[1], points[2], points[3]);

    let p13 = Pt::from_xy(
        (1.0 / 3.0) * p3.x + (2.0 / 3.0) * p0.x,
        (1.0 / 3.0) * p3.y + (2.0 / 3.0) * p0.y,
    );
    let p23 = Pt::from_xy(
        (1.0 / 3.0) * p0.x + (2.0 / 3.0) * p3.x,
        (1.0 / 3.0) * p0.y + (2.0 / 3.0) * p3.y,
    );

    let diff = (p1.x - p13.x)
        .abs()
        .max((p1.y - p13.y).abs())
        .max((p2.x - p23.x).abs())
        .max((p2.y - p23.y).abs());
    let mut tol = 1.0 / 8.0;

    for i in 0..MAX_CUBIC_SUBDIVIDE_LEVEL {
        if diff < tol {
            return 1 << i;
        }
        tol *= 4.0;
    }

    1 << MAX_CUBIC_SUBDIVIDE_LEVEL
}

fn chop_cubic_at_max_curvature(src: &[Pt; 4], t_values: &mut [NFE; 3], dst: &mut [Pt]) -> usize {
    let mut roots = [NF::ZERO; 3];
    let roots = find_cubic_max_curvature(src, &mut roots).to_vec();

    let mut count = 0;
    for root in roots {
        if 0.0 < root.get() && root.get() < 1.0 {
            t_values[count] = NFE::new_bounded(root.get());
            count += 1;
        }
    }

    if count == 0 {
        dst[0..4].copy_from_slice(src);
    } else {
        chop_cubic_at(src, &t_values[0..count], dst);
    }

    count + 1
}

fn chop_cubic_at(src: &[Pt; 4], t_values: &[NFE], dst: &mut [Pt]) {
    if t_values.is_empty() {
        dst[0] = src[0];
        dst[1] = src[1];
        dst[2] = src[2];
        dst[3] = src[3];
    } else {
        let mut t = t_values[0];
        let mut cur: [Pt; 4] = *src;
        let mut dst_offset = 0usize;
        for i in 0..t_values.len() {
            chop_cubic_at2(&cur, t, &mut dst[dst_offset..]);
            if i == t_values.len() - 1 {
                break;
            }

            dst_offset += 3;
            cur = [
                dst[dst_offset],
                dst[dst_offset + 1],
                dst[dst_offset + 2],
                dst[dst_offset + 3],
            ];

            match valid_unit_divide(
                t_values[i + 1].get() - t_values[i].get(),
                1.0 - t_values[i].get(),
            ) {
                Some(n) => t = n,
                None => {
                    dst[dst_offset + 4] = cur[3];
                    dst[dst_offset + 5] = cur[3];
                    dst[dst_offset + 6] = cur[3];
                    break;
                }
            }
        }
    }
}

fn seg_verb(seg: &Seg) -> Verb {
    match seg {
        Seg::MoveTo(_) => Verb::Move,
        Seg::LineTo(_) => Verb::Line,
        Seg::QuadTo(_, _) => Verb::Quad,
        Seg::CubicTo(_, _, _) => Verb::Cubic,
        Seg::Close => Verb::Close,
    }
}

fn hairline_stroke_path_impl(
    segs: &[Seg],
    line_cap: usvg::LineCap,
    clip: usvg::IntRect,
    blitter: &mut dyn HairBlitter,
) {
    let cap_out = if line_cap == usvg::LineCap::Butt {
        1.0
    } else {
        2.0
    };
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    let mut any = false;
    for seg in segs {
        let pts: &[Pt] = match seg {
            Seg::MoveTo(p) | Seg::LineTo(p) => std::slice::from_ref(p),
            Seg::QuadTo(a, b) => &[*a, *b],
            Seg::CubicTo(a, b, c) => &[*a, *b, *c],
            Seg::Close => &[],
        };
        for p in pts {
            any = true;
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
    }
    if !any {
        return;
    }
    let Some(ibounds) = usvg::IntRect::from_ltrb(
        (min_x - cap_out).floor() as i32,
        (min_y - cap_out).floor() as i32,
        (max_x + cap_out).ceil() as i32,
        (max_y + cap_out).ceil() as i32,
    ) else {
        return;
    };
    if clip.intersect(&ibounds).is_none() {
        return;
    }

    let mut prev_verb = Verb::Move;
    let mut first_pt = Pt::zero();
    let mut last_pt = Pt::zero();

    for (index, segment) in segs.iter().enumerate() {
        let verb = seg_verb(segment);
        let next_verb = segs.get(index + 1).map(seg_verb);
        let last_pt2;
        match *segment {
            Seg::MoveTo(p) => {
                first_pt = p;
                last_pt = p;
                last_pt2 = p;
            }
            Seg::LineTo(p) => {
                let mut points = [last_pt, p];
                if line_cap != usvg::LineCap::Butt {
                    extend_pts(line_cap, prev_verb, next_verb, &mut points);
                }
                anti_hair_line_rgn(&points, Some(clip), blitter);
                last_pt = p;
                last_pt2 = points[0];
            }
            Seg::QuadTo(p0, p1) => {
                let mut points = [last_pt, p0, p1];
                if line_cap != usvg::LineCap::Butt {
                    extend_pts(line_cap, prev_verb, next_verb, &mut points);
                }
                let level = compute_quad_level(&points);
                hair_quad2(&points, Some(clip), level, blitter);
                last_pt = p1;
                last_pt2 = points[0];
            }
            Seg::CubicTo(p0, p1, p2) => {
                let mut points = [last_pt, p0, p1, p2];
                if line_cap != usvg::LineCap::Butt {
                    extend_pts(line_cap, prev_verb, next_verb, &mut points);
                }
                hair_cubic(&points, Some(clip), blitter);
                last_pt = p2;
                last_pt2 = points[0];
            }
            Seg::Close => {
                let mut points = [last_pt, first_pt];
                if line_cap != usvg::LineCap::Butt && prev_verb == Verb::Move {
                    extend_pts(line_cap, prev_verb, next_verb, &mut points);
                }
                anti_hair_line_rgn(&points, Some(clip), blitter);
                last_pt2 = points[0];
            }
        }

        if line_cap != usvg::LineCap::Butt {
            if prev_verb == Verb::Move && matches!(verb, Verb::Line | Verb::Quad | Verb::Cubic) {
                first_pt = last_pt2;
            }
            prev_verb = verb;
        }
    }
}

/// Convert a usvg path to walker segments in user space.
pub(crate) fn user_segments(path: &usvg::geom::path::Path) -> Vec<Seg> {
    path.segments()
        .map(|seg| match seg {
            usvg::geom::path::PathSegment::MoveTo(p) => Seg::MoveTo(Pt::from_xy(p.x, p.y)),
            usvg::geom::path::PathSegment::LineTo(p) => Seg::LineTo(Pt::from_xy(p.x, p.y)),
            usvg::geom::path::PathSegment::QuadTo(p1, p2) => {
                Seg::QuadTo(Pt::from_xy(p1.x, p1.y), Pt::from_xy(p2.x, p2.y))
            }
            usvg::geom::path::PathSegment::CubicTo(p1, p2, p3) => Seg::CubicTo(
                Pt::from_xy(p1.x, p1.y),
                Pt::from_xy(p2.x, p2.y),
                Pt::from_xy(p3.x, p3.y),
            ),
            usvg::geom::path::PathSegment::Close => Seg::Close,
        })
        .collect()
}

/// Dash user-space segments. An invalid dash specification
/// returns the segments unchanged. `None` is returned when
/// the dash count limit is exceeded.
pub(crate) fn dashed_user_segments(
    segs: &[Seg],
    dash: Option<(&[f32], f32)>,
    res_scale: f32,
) -> Option<Vec<Seg>> {
    match dash {
        Some((array, offset)) => match StrokeDash::new(array.to_vec(), offset) {
            Some(dash) => dash_impl(segs, &dash, res_scale),
            None => Some(segs.to_vec()),
        },
        None => Some(segs.to_vec()),
    }
}

/// Hairline coverage factor for a stroke of `width` under
/// `transform`, following the old backend treat-as-hairline
/// check. Returns `None` when the stroke is not a hairline.
pub fn hairline_coverage(transform: usvg::Transform, width: f32, aa: bool) -> Option<f32> {
    fn fast_len(p: Pt) -> f32 {
        let mut x = p.x.abs();
        let mut y = p.y.abs();
        if x < y {
            std::mem::swap(&mut x, &mut y);
        }
        x + y.half()
    }

    if width == 0.0 {
        return Some(1.0);
    }
    if !aa {
        return None;
    }

    let ts = usvg::Transform::from_row(
        transform.sx,
        transform.ky,
        transform.kx,
        transform.sy,
        0.0,
        0.0,
    );
    let mut points = [
        usvg::Point::from_xy(width, 0.0),
        usvg::Point::from_xy(0.0, width),
    ];
    ts.map_points(&mut points);
    let len0 = fast_len(Pt::from_xy(points[0].x, points[0].y));
    let len1 = fast_len(Pt::from_xy(points[1].x, points[1].y));

    if len0 <= 1.0 && len1 <= 1.0 {
        Some((len0 + len1) * 0.5)
    } else {
        None
    }
}

/// Walk user-space segments transformed to device space,
/// emitting antialiased hairline coverage to `blitter`.
pub fn stroke_hairline(
    segs: &[Seg],
    transform: usvg::Transform,
    cap: usvg::LineCap,
    clip: usvg::IntRect,
    blitter: &mut dyn HairBlitter,
) {
    let map_pt = |p: Pt| {
        let mut q = usvg::Point::from_xy(p.x, p.y);
        transform.map_point(&mut q);
        Pt::from_xy(q.x, q.y)
    };
    let device: Vec<Seg> = segs
        .iter()
        .map(|seg| match *seg {
            Seg::MoveTo(p) => Seg::MoveTo(map_pt(p)),
            Seg::LineTo(p) => Seg::LineTo(map_pt(p)),
            Seg::QuadTo(a, b) => Seg::QuadTo(map_pt(a), map_pt(b)),
            Seg::CubicTo(a, b, c) => Seg::CubicTo(map_pt(a), map_pt(b), map_pt(c)),
            Seg::Close => Seg::Close,
        })
        .collect();
    hairline_stroke_path_impl(&device, cap, clip, blitter);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline_of(_d: &str, width: f32) -> Option<Vec<Seg>> {
        let mut b = usvg::geom::path::PathBuilder::new();
        b.move_to(0.0, 0.0);
        b.cubic_to(10.0, 20.0, 30.0, 20.0, 40.0, 0.0);
        let path = b.finish().unwrap();
        let segs: Vec<Seg> = path
            .segments()
            .map(|seg| match seg {
                usvg::geom::path::PathSegment::MoveTo(p) => Seg::MoveTo(Pt::from_xy(p.x, p.y)),
                usvg::geom::path::PathSegment::LineTo(p) => Seg::LineTo(Pt::from_xy(p.x, p.y)),
                usvg::geom::path::PathSegment::QuadTo(p1, p2) => {
                    Seg::QuadTo(Pt::from_xy(p1.x, p1.y), Pt::from_xy(p2.x, p2.y))
                }
                usvg::geom::path::PathSegment::CubicTo(p1, p2, p3) => Seg::CubicTo(
                    Pt::from_xy(p1.x, p1.y),
                    Pt::from_xy(p2.x, p2.y),
                    Pt::from_xy(p3.x, p3.y),
                ),
                usvg::geom::path::PathSegment::Close => Seg::Close,
            })
            .collect();
        Stroker::new().stroke_inner(
            &segs,
            width,
            4.0,
            usvg::LineCap::Butt,
            usvg::LineJoin::Miter,
            1.0,
        )
    }

    #[test]
    fn cubic_stroke_produces_outline() {
        let out = outline_of("", 2.0).expect("outline");
        assert!(!out.is_empty());
        assert!(matches!(out[0], Seg::MoveTo(_)));
    }
}

// Dashing, following the Skia dash path effect and contour
// measure as implemented by the tiny-skia-path dash module.

struct StrokeDash {
    array: Vec<f32>,
    interval_len: f32,
    first_len: f32,
    first_index: usize,
}

impl StrokeDash {
    fn new(dash_array: Vec<f32>, dash_offset: f32) -> Option<Self> {
        if !dash_offset.is_finite() {
            return None;
        }
        if dash_array.len() < 2 || dash_array.len() % 2 != 0 {
            return None;
        }
        if dash_array.iter().any(|n| *n < 0.0) {
            return None;
        }
        let interval_len: f32 = dash_array.iter().sum();
        if !(interval_len > 0.0) || !interval_len.is_finite() {
            return None;
        }
        let dash_offset = adjust_dash_offset(dash_offset, interval_len);
        debug_assert!(dash_offset >= 0.0);
        debug_assert!(dash_offset < interval_len);

        let (first_len, first_index) = find_first_interval(&dash_array, dash_offset);
        debug_assert!(first_len >= 0.0);
        debug_assert!(first_index < dash_array.len());

        Some(StrokeDash {
            array: dash_array,
            interval_len,
            first_len,
            first_index,
        })
    }
}

fn adjust_dash_offset(mut offset: f32, len: f32) -> f32 {
    if offset < 0.0 {
        offset = -offset;
        if offset > len {
            offset %= len;
        }
        offset = len - offset;
        debug_assert!(offset <= len);
        if offset == len {
            offset = 0.0;
        }
        offset
    } else if offset >= len {
        offset % len
    } else {
        offset
    }
}

fn find_first_interval(dash_array: &[f32], mut dash_offset: f32) -> (f32, usize) {
    for (i, gap) in dash_array.iter().copied().enumerate() {
        if dash_offset > gap || (dash_offset == gap && gap != 0.0) {
            dash_offset -= gap;
        } else {
            return (gap - dash_offset, i);
        }
    }
    (dash_array[0], 0)
}

const MAX_T_VALUE: u32 = 0x3fff_ffff;

struct ContourMeasureIter<'a> {
    iter: SegIter<'a>,
    tolerance: f32,
}

impl<'a> ContourMeasureIter<'a> {
    fn new(segs: &'a [Seg], res_scale: f32) -> Self {
        const CHEAP_DIST_LIMIT: f32 = 0.5;
        ContourMeasureIter {
            iter: SegIter::new(segs),
            tolerance: CHEAP_DIST_LIMIT * res_scale.invert(),
        }
    }
}

impl Iterator for ContourMeasureIter<'_> {
    type Item = ContourMeasure;

    fn next(&mut self) -> Option<Self::Item> {
        let mut contour = ContourMeasure::default();

        let mut point_index = 0;
        let mut distance = 0.0f32;
        let mut have_seen_close = false;
        let mut prev_p = Pt::zero();
        while let Some(seg) = self.iter.next() {
            match seg {
                Seg::MoveTo(p0) => {
                    contour.points.push(p0);
                    prev_p = p0;
                }
                Seg::LineTo(p0) => {
                    let prev_d = distance;
                    distance = contour.compute_line_seg(prev_p, p0, distance, point_index);
                    if distance > prev_d {
                        contour.points.push(p0);
                        point_index += 1;
                    }
                    prev_p = p0;
                }
                Seg::QuadTo(p0, p1) => {
                    let prev_d = distance;
                    distance = contour.compute_quad_segs(
                        prev_p,
                        p0,
                        p1,
                        distance,
                        0,
                        MAX_T_VALUE,
                        point_index,
                        self.tolerance,
                    );
                    if distance > prev_d {
                        contour.points.push(p0);
                        contour.points.push(p1);
                        point_index += 2;
                    }
                    prev_p = p1;
                }
                Seg::CubicTo(p0, p1, p2) => {
                    let prev_d = distance;
                    distance = contour.compute_cubic_segs(
                        prev_p,
                        p0,
                        p1,
                        p2,
                        distance,
                        0,
                        MAX_T_VALUE,
                        point_index,
                        self.tolerance,
                    );
                    if distance > prev_d {
                        contour.points.push(p0);
                        contour.points.push(p1);
                        contour.points.push(p2);
                        point_index += 3;
                    }
                    prev_p = p2;
                }
                Seg::Close => {
                    have_seen_close = true;
                }
            }

            if self.iter.next_verb() == Some(Verb::Move) {
                break;
            }
        }

        if !distance.is_finite() {
            return None;
        }

        if have_seen_close {
            let prev_d = distance;
            let first_pt = contour.points[0];
            distance = contour.compute_line_seg(
                contour.points[point_index],
                first_pt,
                distance,
                point_index,
            );
            if distance > prev_d {
                contour.points.push(first_pt);
            }
        }

        contour.length = distance;
        contour.is_closed = have_seen_close;

        if contour.points.is_empty() {
            None
        } else {
            Some(contour)
        }
    }
}

#[derive(Copy, Clone, PartialEq, Debug)]
enum SegmentType {
    Line,
    Quad,
    Cubic,
}

#[derive(Copy, Clone, Debug)]
struct DashSegment {
    distance: f32,
    point_index: usize,
    t_value: u32,
    kind: SegmentType,
}

impl DashSegment {
    fn scalar_t(&self) -> f32 {
        debug_assert!(self.t_value <= MAX_T_VALUE);
        const MAX_T_RECIPROCAL: f32 = 1.0 / MAX_T_VALUE as f32;
        self.t_value as f32 * MAX_T_RECIPROCAL
    }
}

#[derive(Default, Debug)]
struct ContourMeasure {
    segments: Vec<DashSegment>,
    points: Vec<Pt>,
    length: f32,
    is_closed: bool,
}

impl ContourMeasure {
    fn push_segment(
        &self,
        mut start_d: f32,
        mut stop_d: f32,
        start_with_move_to: bool,
        pb: &mut Builder,
    ) {
        if start_d < 0.0 {
            start_d = 0.0;
        }
        if stop_d > self.length {
            stop_d = self.length;
        }
        if !(start_d <= stop_d) {
            return;
        }
        if self.segments.is_empty() {
            return;
        }

        let (seg_index, mut start_t) = match self.distance_to_segment(start_d) {
            Some(v) => v,
            None => return,
        };
        let mut seg = self.segments[seg_index];

        let (stop_seg_index, stop_t) = match self.distance_to_segment(stop_d) {
            Some(v) => v,
            None => return,
        };
        let stop_seg = self.segments[stop_seg_index];

        debug_assert!(stop_seg_index >= seg_index);
        let mut p = Pt::zero();
        if start_with_move_to {
            compute_pos_tan(
                &self.points[seg.point_index..],
                seg.kind,
                start_t,
                Some(&mut p),
                None,
            );
            pb.move_to(p.x, p.y);
        }

        if seg.point_index == stop_seg.point_index {
            segment_to(
                &self.points[seg.point_index..],
                seg.kind,
                start_t,
                stop_t,
                pb,
            );
        } else {
            let mut new_seg_index = seg_index;
            loop {
                segment_to(
                    &self.points[seg.point_index..],
                    seg.kind,
                    start_t,
                    NF::ONE,
                    pb,
                );

                let old_point_index = seg.point_index;
                loop {
                    new_seg_index += 1;
                    if self.segments[new_seg_index].point_index != old_point_index {
                        break;
                    }
                }
                seg = self.segments[new_seg_index];

                start_t = NF::ZERO;

                if seg.point_index >= stop_seg.point_index {
                    break;
                }
            }

            segment_to(
                &self.points[seg.point_index..],
                seg.kind,
                NF::ZERO,
                stop_t,
                pb,
            );
        }
    }

    fn distance_to_segment(&self, distance: f32) -> Option<(usize, NF)> {
        debug_assert!(distance >= 0.0 && distance <= self.length);

        let mut index = find_segment(&self.segments, distance);
        index ^= index >> 31;
        let index = index as usize;
        let seg = self.segments[index];

        let mut start_t = 0.0;
        let mut start_d = 0.0;
        if index > 0 {
            start_d = self.segments[index - 1].distance;
            if self.segments[index - 1].point_index == seg.point_index {
                debug_assert!(self.segments[index - 1].kind == seg.kind);
                start_t = self.segments[index - 1].scalar_t();
            }
        }

        debug_assert!(seg.scalar_t() > start_t);
        debug_assert!(distance >= start_d);
        debug_assert!(seg.distance > start_d);

        let t =
            start_t + (seg.scalar_t() - start_t) * (distance - start_d) / (seg.distance - start_d);
        let t = NF::new(t)?;
        Some((index, t))
    }

    fn compute_line_seg(&mut self, p0: Pt, p1: Pt, mut distance: f32, point_index: usize) -> f32 {
        let d = (p1 - p0).length();
        debug_assert!(d >= 0.0);
        let prev_d = distance;
        distance += d;
        if distance > prev_d {
            debug_assert!(point_index < self.points.len());
            self.segments.push(DashSegment {
                distance,
                point_index,
                t_value: MAX_T_VALUE,
                kind: SegmentType::Line,
            });
        }
        distance
    }

    fn compute_quad_segs(
        &mut self,
        p0: Pt,
        p1: Pt,
        p2: Pt,
        mut distance: f32,
        min_t: u32,
        max_t: u32,
        point_index: usize,
        tolerance: f32,
    ) -> f32 {
        if t_span_big_enough(max_t - min_t) != 0 && quad_too_curvy(p0, p1, p2, tolerance) {
            let mut tmp = [Pt::zero(); 5];
            let half_t = (min_t + max_t) >> 1;

            chop_quad_at(&[p0, p1, p2], NFE::HALF, &mut tmp);
            distance = self.compute_quad_segs(
                tmp[0],
                tmp[1],
                tmp[2],
                distance,
                min_t,
                half_t,
                point_index,
                tolerance,
            );
            distance = self.compute_quad_segs(
                tmp[2],
                tmp[3],
                tmp[4],
                distance,
                half_t,
                max_t,
                point_index,
                tolerance,
            );
        } else {
            let d = (p2 - p0).length();
            let prev_d = distance;
            distance += d;
            if distance > prev_d {
                debug_assert!(point_index < self.points.len());
                self.segments.push(DashSegment {
                    distance,
                    point_index,
                    t_value: max_t,
                    kind: SegmentType::Quad,
                });
            }
        }

        distance
    }

    fn compute_cubic_segs(
        &mut self,
        p0: Pt,
        p1: Pt,
        p2: Pt,
        p3: Pt,
        mut distance: f32,
        min_t: u32,
        max_t: u32,
        point_index: usize,
        tolerance: f32,
    ) -> f32 {
        if t_span_big_enough(max_t - min_t) != 0 && cubic_too_curvy(p0, p1, p2, p3, tolerance) {
            let mut tmp = [Pt::zero(); 7];
            let half_t = (min_t + max_t) >> 1;

            chop_cubic_at2(&[p0, p1, p2, p3], NFE::HALF, &mut tmp);
            distance = self.compute_cubic_segs(
                tmp[0],
                tmp[1],
                tmp[2],
                tmp[3],
                distance,
                min_t,
                half_t,
                point_index,
                tolerance,
            );
            distance = self.compute_cubic_segs(
                tmp[3],
                tmp[4],
                tmp[5],
                tmp[6],
                distance,
                half_t,
                max_t,
                point_index,
                tolerance,
            );
        } else {
            let d = (p3 - p0).length();
            let prev_d = distance;
            distance += d;
            if distance > prev_d {
                debug_assert!(point_index < self.points.len());
                self.segments.push(DashSegment {
                    distance,
                    point_index,
                    t_value: max_t,
                    kind: SegmentType::Cubic,
                });
            }
        }

        distance
    }
}

fn find_segment(base: &[DashSegment], key: f32) -> i32 {
    let mut lo = 0u32;
    let mut hi = (base.len() - 1) as u32;

    while lo < hi {
        let mid = (hi + lo) >> 1;
        if base[mid as usize].distance < key {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }

    if base[hi as usize].distance < key {
        hi += 1;
        hi = !hi;
    } else if key < base[hi as usize].distance {
        hi = !hi;
    }

    hi as i32
}

fn compute_pos_tan(
    points: &[Pt],
    seg_kind: SegmentType,
    t: NF,
    pos: Option<&mut Pt>,
    tangent: Option<&mut Pt>,
) {
    match seg_kind {
        SegmentType::Line => {
            if let Some(pos) = pos {
                *pos = Pt::from_xy(
                    interp1(points[0].x, points[1].x, t),
                    interp1(points[0].y, points[1].y, t),
                );
            }
            if let Some(tangent) = tangent {
                tangent.set_normalize(points[1].x - points[0].x, points[1].y - points[0].y);
            }
        }
        SegmentType::Quad => {
            let src: &[Pt; 3] = &[points[0], points[1], points[2]];
            if let Some(pos) = pos {
                *pos = eval_quad_at(src, t);
            }
            if let Some(tangent) = tangent {
                *tangent = eval_quad_tangent_at(src, t);
                tangent.normalize();
            }
        }
        SegmentType::Cubic => {
            let src: &[Pt; 4] = &[points[0], points[1], points[2], points[3]];
            if let Some(pos) = pos {
                *pos = eval_cubic_pos_at(src, t);
            }
            if let Some(tangent) = tangent {
                *tangent = eval_cubic_tangent_at(src, t);
                tangent.normalize();
            }
        }
    }
}

fn segment_to(points: &[Pt], seg_kind: SegmentType, start_t: NF, stop_t: NF, pb: &mut Builder) {
    debug_assert!(start_t <= stop_t);

    if start_t == stop_t {
        if let Some(pt) = pb.last_point() {
            pb.line_to(pt.x, pt.y);
        }
        return;
    }

    match seg_kind {
        SegmentType::Line => {
            if stop_t == NF::ONE {
                pb.line_to(points[1].x, points[1].y);
            } else {
                pb.line_to(
                    interp1(points[0].x, points[1].x, stop_t),
                    interp1(points[0].y, points[1].y, stop_t),
                );
            }
        }
        SegmentType::Quad => {
            let mut tmp0 = [Pt::zero(); 5];
            let mut tmp1 = [Pt::zero(); 5];
            if start_t == NF::ZERO {
                if stop_t == NF::ONE {
                    pb.quad_to_pt(points[1], points[2]);
                } else {
                    let stop_t = NFE::new_bounded(stop_t.get());
                    chop_quad_at(points, stop_t, &mut tmp0);
                    pb.quad_to_pt(tmp0[1], tmp0[2]);
                }
            } else {
                let start_tt = NFE::new_bounded(start_t.get());
                chop_quad_at(points, start_tt, &mut tmp0);
                if stop_t == NF::ONE {
                    pb.quad_to_pt(tmp0[3], tmp0[4]);
                } else {
                    let new_t = (stop_t.get() - start_t.get()) / (1.0 - start_t.get());
                    let new_t = NFE::new_bounded(new_t);
                    chop_quad_at(&tmp0[2..], new_t, &mut tmp1);
                    pb.quad_to_pt(tmp1[1], tmp1[2]);
                }
            }
        }
        SegmentType::Cubic => {
            let mut tmp0 = [Pt::zero(); 7];
            let mut tmp1 = [Pt::zero(); 7];
            let src4: &[Pt; 4] = &[points[0], points[1], points[2], points[3]];
            if start_t == NF::ZERO {
                if stop_t == NF::ONE {
                    pb.cubic_to_pt(points[1], points[2], points[3]);
                } else {
                    let stop_t = NFE::new_bounded(stop_t.get());
                    chop_cubic_at2(src4, stop_t, &mut tmp0);
                    pb.cubic_to_pt(tmp0[1], tmp0[2], tmp0[3]);
                }
            } else {
                let start_tt = NFE::new_bounded(start_t.get());
                chop_cubic_at2(src4, start_tt, &mut tmp0);
                if stop_t == NF::ONE {
                    pb.cubic_to_pt(tmp0[4], tmp0[5], tmp0[6]);
                } else {
                    let new_t = (stop_t.get() - start_t.get()) / (1.0 - start_t.get());
                    let new_t = NFE::new_bounded(new_t);
                    let rest4: &[Pt; 4] = &[tmp0[3], tmp0[4], tmp0[5], tmp0[6]];
                    chop_cubic_at2(rest4, new_t, &mut tmp1);
                    pb.cubic_to_pt(tmp1[1], tmp1[2], tmp1[3]);
                }
            }
        }
    }
}

fn t_span_big_enough(t_span: u32) -> u32 {
    debug_assert!(t_span <= MAX_T_VALUE);
    t_span >> 10
}

fn quad_too_curvy(p0: Pt, p1: Pt, p2: Pt, tolerance: f32) -> bool {
    let dx = (p1.x).half() - (p0.x + p2.x).half().half();
    let dy = (p1.y).half() - (p0.y + p2.y).half().half();
    let dist = dx.abs().max(dy.abs());
    dist > tolerance
}

fn cubic_too_curvy(p0: Pt, p1: Pt, p2: Pt, p3: Pt, tolerance: f32) -> bool {
    let n0 = cheap_dist_exceeds_limit(
        p1,
        interp_safe(p0.x, p3.x, 1.0 / 3.0),
        interp_safe(p0.y, p3.y, 1.0 / 3.0),
        tolerance,
    );
    let n1 = cheap_dist_exceeds_limit(
        p2,
        interp_safe(p0.x, p3.x, 2.0 / 3.0),
        interp_safe(p0.y, p3.y, 2.0 / 3.0),
        tolerance,
    );
    n0 || n1
}

fn cheap_dist_exceeds_limit(pt: Pt, x: f32, y: f32, tolerance: f32) -> bool {
    let dist = (x - pt.x).abs().max((y - pt.y).abs());
    dist > tolerance
}

fn interp1(a: f32, b: f32, t: NF) -> f32 {
    a + (b - a) * t.get()
}

fn interp_safe(a: f32, b: f32, t: f32) -> f32 {
    debug_assert!((0.0..=1.0).contains(&t));
    a + (b - a) * t
}

fn dash_impl(segs: &[Seg], dash: &StrokeDash, res_scale: f32) -> Option<Vec<Seg>> {
    fn is_even(x: usize) -> bool {
        x % 2 == 0
    }

    let mut pb = Builder::new();
    let mut dash_count = 0.0f32;
    for contour in ContourMeasureIter::new(segs, res_scale) {
        let mut skip_first_segment = contour.is_closed;
        let mut added_segment = false;
        let length = contour.length;
        let mut index = dash.first_index;

        const MAX_DASH_COUNT: usize = 1000000;
        dash_count += length * (dash.array.len() >> 1) as f32 / dash.interval_len;
        if dash_count > MAX_DASH_COUNT as f32 {
            return None;
        }

        let mut distance = 0.0f32;
        let mut d_len = dash.first_len;

        while distance < length {
            debug_assert!(d_len >= 0.0);
            added_segment = false;
            if is_even(index) && !skip_first_segment {
                added_segment = true;
                contour.push_segment(distance, distance + d_len, true, &mut pb);
            }

            distance += d_len;

            skip_first_segment = false;

            index += 1;
            debug_assert!(index <= dash.array.len());
            if index == dash.array.len() {
                index = 0;
            }

            d_len = dash.array[index];
        }

        if contour.is_closed && is_even(dash.first_index) && dash.first_len >= 0.0 {
            contour.push_segment(0.0, dash.first_len, !added_segment, &mut pb);
        }
    }

    if pb.is_empty() {
        None
    } else {
        Some(pb.finish_segments())
    }
}
