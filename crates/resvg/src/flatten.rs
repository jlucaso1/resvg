// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::affine::Affine;

/// One flattened contour or curve piece. Points are in the target
/// space chosen by the caller. The first point is the move-to point
/// for a contour. Pieces from flattening a path carry
/// `closed: false` and are not wrapped by the rasterizer, because
/// flattening already emits the closing line of every contour as
/// its own piece. Manually built closed outlines set `closed: true`
/// and rely on the wrap segment from the last point to the first.
#[derive(Clone, Debug, Default)]
pub struct Subpath {
    pub points: Vec<(f64, f64)>,
    pub closed: bool,
}

fn quantize(v: f64, scale: f64) -> i64 {
    // Truncate to fixed point, as tiny-skia does when it scales
    // device coordinates by 256 (antialiased) or 64 (crisp).
    (v * scale) as i64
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
/// differences, following tiny-skia QuadraticEdge. Appends scaled
/// points in the piece direction, starting with the first point.
fn quad_piece(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    scale: f64,
    shift_aa: i32,
    out: &mut Vec<(f64, f64)>,
) {
    let (mut x0, mut y0) = (quantize(p0.0, scale), quantize(p0.1, scale));
    let (x1, y1) = (quantize(p1.0, scale), quantize(p1.1, scale));
    let (mut x2, mut y2) = (quantize(p2.0, scale), quantize(p2.1, scale));
    let swapped = y0 > y2;
    if swapped {
        std::mem::swap(&mut x0, &mut x2);
        std::mem::swap(&mut y0, &mut y2);
    }
    let dx = ((x1 << 1) - x0 - x2) >> 2;
    let dy = ((y1 << 1) - y0 - y2) >> 2;
    let mut shift = diff_to_shift(dx, dy, shift_aa);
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

    let start = out.len();
    out.reserve((curve_count + 1) as usize);
    out.push((x0 as f64 / scale, y0 as f64 / scale));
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
        out.push(((qx >> 10) as f64 / scale, (qy >> 10) as f64 / scale));
        if count == 0 {
            break;
        }
    }
    if swapped {
        out[start..].reverse();
    }
}

/// Subdivide one y-monotonic cubic piece by forward differences,
/// following tiny-skia CubicEdge. Appends scaled points in the
/// piece direction, starting with the first point.
fn cubic_piece(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    scale: f64,
    out: &mut Vec<(f64, f64)>,
) {
    let (mut x0, mut y0) = (quantize(p0.0, scale), quantize(p0.1, scale));
    let (mut x1, mut y1) = (quantize(p1.0, scale), quantize(p1.1, scale));
    let (mut x2, mut y2) = (quantize(p2.0, scale), quantize(p2.1, scale));
    let (mut x3, mut y3) = (quantize(p3.0, scale), quantize(p3.1, scale));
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

    let start = out.len();
    out.reserve((total + 1) as usize);
    out.push((x0 as f64 / scale, y0 as f64 / scale));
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
        out.push(((cx >> 10) as f64 / scale, (cy >> 10) as f64 / scale));
        if count == 0 {
            break;
        }
    }
    if swapped {
        out[start..].reverse();
    }
}

// Curve chopping and clipping to the target bounds, following
// the tiny-skia edge builder. When the whole path fits inside
// the target, curves are chopped at y extrema only. When it does
// not fit, the old backend clipped each curve to the target rect
// first and subdivided the clipped pieces, so subdivision points
// on partly outside curves came from the clipped control points.
// The f32 and f64 arithmetic below follows that order of
// operations, because the chopped control points decide the
// quantized subdivision points.

type Fp = (f32, f32);

#[derive(Clone, Copy)]
struct ClipRect {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
}

#[derive(Clone, Copy)]
enum Piece {
    Line(Fp, Fp),
    Quad([Fp; 3]),
    Cubic([Fp; 4]),
}

fn nfe_new(n: f32) -> Option<f32> {
    if n > 0.0 && n < 1.0 { Some(n) } else { None }
}

fn valid_unit_divide(mut number: f32, mut denom: f32) -> Option<f32> {
    if number < 0.0 {
        number = -number;
        denom = -denom;
    }
    if denom == 0.0 || number == 0.0 || number >= denom {
        return None;
    }
    let r = number / denom;
    nfe_new(r)
}

fn find_unit_quad_roots(a: f32, b: f32, c: f32, roots: &mut [f32; 3]) -> usize {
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
        if roots[0] > roots[1] {
            roots.swap(0, 1);
        } else if roots[0] == roots[1] {
            roots_offset -= 1;
        }
    }
    roots_offset
}

fn interp_fp(v0: Fp, v1: Fp, t: f32) -> Fp {
    (v0.0 + (v1.0 - v0.0) * t, v0.1 + (v1.1 - v0.1) * t)
}

fn chop_quad_at(src: &[Fp; 3], t: f32, dst: &mut [Fp; 5]) {
    let p01 = interp_fp(src[0], src[1], t);
    let p12 = interp_fp(src[1], src[2], t);
    dst[0] = src[0];
    dst[1] = p01;
    dst[2] = interp_fp(p01, p12, t);
    dst[3] = p12;
    dst[4] = src[2];
}

fn chop_cubic_at2(src: &[Fp; 4], t: f32, dst: &mut [Fp]) {
    let ab = interp_fp(src[0], src[1], t);
    let bc = interp_fp(src[1], src[2], t);
    let cd = interp_fp(src[2], src[3], t);
    let abc = interp_fp(ab, bc, t);
    let bcd = interp_fp(bc, cd, t);
    let abcd = interp_fp(abc, bcd, t);
    dst[0] = src[0];
    dst[1] = ab;
    dst[2] = abc;
    dst[3] = abcd;
    dst[4] = bcd;
    dst[5] = cd;
    dst[6] = src[3];
}

fn is_not_monotonic(a: f32, b: f32, c: f32) -> bool {
    let ab = a - b;
    let mut bc = b - c;
    if ab < 0.0 {
        bc = -bc;
    }
    ab == 0.0 || bc < 0.0
}

fn chop_quad_at_y_extrema(src: &[Fp; 3], dst: &mut [Fp; 5]) -> usize {
    let a = src[0].1;
    let mut b = src[1].1;
    let c = src[2].1;
    if is_not_monotonic(a, b, c) {
        if let Some(t_value) = valid_unit_divide(a - b, a - b - b + c) {
            chop_quad_at(src, t_value, dst);
            dst[1].1 = dst[2].1;
            dst[3].1 = dst[2].1;
            return 1;
        }
        b = if (a - b).abs() < (b - c).abs() { a } else { c };
    }
    dst[0] = (src[0].0, a);
    dst[1] = (src[1].0, b);
    dst[2] = (src[2].0, c);
    0
}

fn chop_quad_at_x_extrema(src: &[Fp; 3], dst: &mut [Fp; 5]) -> usize {
    let a = src[0].0;
    let mut b = src[1].0;
    let c = src[2].0;
    if is_not_monotonic(a, b, c) {
        if let Some(t_value) = valid_unit_divide(a - b, a - b - b + c) {
            chop_quad_at(src, t_value, dst);
            dst[1].0 = dst[2].0;
            dst[3].0 = dst[2].0;
            return 1;
        }
        b = if (a - b).abs() < (b - c).abs() { a } else { c };
    }
    dst[0] = (a, src[0].1);
    dst[1] = (b, src[1].1);
    dst[2] = (c, src[2].1);
    0
}

fn find_cubic_extrema(a: f32, b: f32, c: f32, d: f32, t_values: &mut [f32; 3]) -> usize {
    let na = d - a + 3.0 * (b - c);
    let nb = 2.0 * (a - b - b + c);
    let nc = b - a;
    find_unit_quad_roots(na, nb, nc, t_values)
}

fn chop_cubic_at(src: &[Fp; 4], t_values: &[f32], dst: &mut [Fp]) {
    if t_values.is_empty() {
        dst[0..4].copy_from_slice(src);
        return;
    }
    let mut t = t_values[0];
    let mut src_owned = *src;
    let mut dst_offset = 0usize;
    for i in 0..t_values.len() {
        chop_cubic_at2(&src_owned, t, &mut dst[dst_offset..]);
        if i == t_values.len() - 1 {
            break;
        }
        dst_offset += 3;
        src_owned = [
            dst[dst_offset],
            dst[dst_offset + 1],
            dst[dst_offset + 2],
            dst[dst_offset + 3],
        ];
        match valid_unit_divide(t_values[i + 1] - t_values[i], 1.0 - t_values[i]) {
            Some(n) => t = n,
            None => {
                dst[dst_offset + 4] = src_owned[3];
                dst[dst_offset + 5] = src_owned[3];
                dst[dst_offset + 6] = src_owned[3];
                break;
            }
        }
    }
}

fn chop_cubic_at_y_extrema(src: &[Fp; 4], dst: &mut [Fp; 10]) -> usize {
    let mut t_values = [0.5f32; 3];
    let count = find_cubic_extrema(src[0].1, src[1].1, src[2].1, src[3].1, &mut t_values);
    chop_cubic_at(src, &t_values[..count], dst);
    if count > 0 {
        dst[2].1 = dst[3].1;
        dst[4].1 = dst[3].1;
        if count == 2 {
            dst[5].1 = dst[6].1;
            dst[7].1 = dst[6].1;
        }
    }
    count
}

fn chop_cubic_at_x_extrema(src: &[Fp; 4], dst: &mut [Fp; 10]) -> usize {
    let mut t_values = [0.5f32; 3];
    let count = find_cubic_extrema(src[0].0, src[1].0, src[2].0, src[3].0, &mut t_values);
    chop_cubic_at(src, &t_values[..count], dst);
    if count > 0 {
        dst[2].0 = dst[3].0;
        dst[4].0 = dst[3].0;
        if count == 2 {
            dst[5].0 = dst[6].0;
            dst[7].0 = dst[6].0;
        }
    }
    count
}

// f64 cubic root solving for chopping a monotonic cubic at a
// clip bound, following the old backend Cubic64 helpers.

type P64 = (f64, f64);

const SCALAR_MAX: f32 = 3.402823466e38;

fn approx_zero(v: f64) -> bool {
    v.abs() < f64::EPSILON
}

fn approx_zero_or_more(v: f64) -> bool {
    v > -f64::EPSILON
}

fn approx_one_or_less(v: f64) -> bool {
    v < 1.0 + f64::EPSILON
}

fn approx_zero_when_compared_to(v: f64, other: f64) -> bool {
    v == 0.0 || v.abs() < (other * (f32::EPSILON as f64)).abs()
}

fn approx_equal(a: f64, b: f64) -> bool {
    (a - b).abs() < f64::EPSILON
}

fn approx_equal_half(a: f64, b: f64) -> bool {
    (a - b).abs() < (f32::EPSILON / 2.0) as f64
}

fn approx_zero_cubed(v: f64) -> bool {
    v.abs() < (f32::EPSILON * f32::EPSILON * f32::EPSILON) as f64
}

fn approx_zero_inverse(v: f64) -> bool {
    v.abs() > 1.0 / (f32::EPSILON as f64)
}

fn bound_f64(v: f64, min: f64, max: f64) -> f64 {
    max.min(v).max(min)
}

fn f32_as_2s_compliment(x: f32) -> i32 {
    let mut bits = x.to_bits() as i32;
    if bits < 0 {
        bits &= 0x7fff_ffff;
        bits = -bits;
    }
    bits
}

fn almost_dequal_ulps_f32(a: f32, b: f32) -> bool {
    const ULPS_EPSILON: i32 = 16;
    let a_bits = f32_as_2s_compliment(a);
    let b_bits = f32_as_2s_compliment(b);
    a_bits < b_bits + ULPS_EPSILON && b_bits < a_bits + ULPS_EPSILON
}

fn almost_dequal_ulps_f64(a: f64, b: f64) -> bool {
    if a.abs() < SCALAR_MAX as f64 && b.abs() < SCALAR_MAX as f64 {
        almost_dequal_ulps_f32(a as f32, b as f32)
    } else {
        (a - b).abs() / a.abs().max(b.abs()) < (f32::EPSILON * 16.0) as f64
    }
}

fn quad64_handle_zero(b: f64, c: f64, s: &mut [f64; 3]) -> usize {
    if approx_zero(b) {
        s[0] = 0.0;
        usize::from(c == 0.0)
    } else {
        s[0] = -c / b;
        1
    }
}

fn quad64_roots_real(a: f64, b: f64, c: f64, s: &mut [f64; 3]) -> usize {
    if a == 0.0 {
        return quad64_handle_zero(b, c, s);
    }
    let p = b / (2.0 * a);
    let q = c / a;
    if approx_zero(a) && (approx_zero_inverse(p) || approx_zero_inverse(q)) {
        return quad64_handle_zero(b, c, s);
    }
    let p2 = p * p;
    if !almost_dequal_ulps_f64(p2, q) && p2 < q {
        return 0;
    }
    let mut sqrt_d = 0.0;
    if p2 > q {
        sqrt_d = (p2 - q).sqrt();
    }
    s[0] = sqrt_d - p;
    s[1] = -sqrt_d - p;
    1 + usize::from(!almost_dequal_ulps_f64(s[0], s[1]))
}

fn quad64_push_valid_ts(s: &[f64], real_roots: usize, t: &mut [f64]) -> usize {
    let mut found_roots = 0;
    'outer: for index in 0..real_roots {
        let mut t_value = s[index];
        if approx_zero_or_more(t_value) && approx_one_or_less(t_value) {
            t_value = bound_f64(t_value, 0.0, 1.0);
            for idx2 in 0..found_roots {
                if approx_equal(t[idx2], t_value) {
                    continue 'outer;
                }
            }
            t[found_roots] = t_value;
            found_roots += 1;
        }
    }
    found_roots
}

fn quad64_roots_valid_t(a: f64, b: f64, c: f64, t: &mut [f64]) -> usize {
    let mut s = [0.0; 3];
    let real_roots = quad64_roots_real(a, b, c, &mut s);
    quad64_push_valid_ts(&s, real_roots, t)
}

fn cube_root64(x: f64) -> f64 {
    if approx_zero_cubed(x) {
        return 0.0;
    }
    let result = halley_cbrt3d(x.abs());
    if x < 0.0 { -result } else { result }
}

fn halley_cbrt3d(d: f64) -> f64 {
    let mut a = cbrt_5d(d);
    a = cbrta_halleyd(a, d);
    a = cbrta_halleyd(a, d);
    cbrta_halleyd(a, d)
}

fn cbrt_5d(d: f64) -> f64 {
    let b1 = 715094163u32;
    let hi = ((d.to_bits() >> 32) as u32) / 3 + b1;
    f64::from_bits((u64::from(hi)) << 32)
}

fn cbrta_halleyd(a: f64, r: f64) -> f64 {
    let a3 = a * a * a;
    a * (a3 + r + r) / (a3 + a3 + r)
}

fn cubic64_coefficients(src: &[f64]) -> (f64, f64, f64, f64) {
    let mut a = src[6];
    let mut b = src[4] * 3.0;
    let mut c = src[2] * 3.0;
    let d = src[0];
    a -= d - c + b;
    b += 3.0 * d - 2.0 * c;
    c -= 3.0 * d;
    (a, b, c, d)
}

fn cubic64_roots_valid_t(a: f64, b: f64, c: f64, d: f64, t: &mut [f64; 3]) -> usize {
    let mut s = [0.0; 3];
    let real_roots = cubic64_roots_real(a, b, c, d, &mut s);
    let mut found_roots = quad64_push_valid_ts(&s, real_roots, t.as_mut_slice());
    'outer: for index in 0..real_roots {
        let t_value = s[index];
        if !approx_one_or_less(t_value) && t_value.between(1.0, 1.00005) {
            for idx2 in 0..found_roots {
                if approx_equal(t[idx2], 1.0) {
                    continue 'outer;
                }
            }
            t[found_roots] = 1.0;
            found_roots += 1;
        } else if !approx_zero_or_more(t_value) && t_value.between(-0.00005, 0.0) {
            for idx2 in 0..found_roots {
                if approx_equal(t[idx2], 0.0) {
                    continue 'outer;
                }
            }
            t[found_roots] = 0.0;
            found_roots += 1;
        }
    }
    found_roots
}

trait Between {
    fn between(self, a: f64, b: f64) -> bool;
}

impl Between for f64 {
    fn between(self, a: f64, b: f64) -> bool {
        (a - self) * (b - self) <= 0.0
    }
}

fn cubic64_roots_real(a: f64, b: f64, c: f64, d: f64, s: &mut [f64; 3]) -> usize {
    const PI: f64 = 3.141592653589793;
    if approx_zero(a)
        && approx_zero_when_compared_to(a, b)
        && approx_zero_when_compared_to(a, c)
        && approx_zero_when_compared_to(a, d)
    {
        return quad64_roots_real(b, c, d, s);
    }
    if approx_zero_when_compared_to(d, a)
        && approx_zero_when_compared_to(d, b)
        && approx_zero_when_compared_to(d, c)
    {
        let mut num = quad64_roots_real(a, b, c, s);
        for i in 0..num {
            if approx_zero(s[i]) {
                return num;
            }
        }
        s[num] = 0.0;
        num += 1;
        return num;
    }
    if approx_zero(a + b + c + d) {
        let mut num = quad64_roots_real(a, a + b, -d, s);
        for i in 0..num {
            if almost_dequal_ulps_f64(s[i], 1.0) {
                return num;
            }
        }
        s[num] = 1.0;
        num += 1;
        return num;
    }
    let (a, b, c) = {
        let inv_a = 1.0 / a;
        let a = b * inv_a;
        let b = c * inv_a;
        let c = d * inv_a;
        (a, b, c)
    };
    let a2 = a * a;
    let q = (a2 - b * 3.0) / 9.0;
    let r = (2.0 * a2 * a - 9.0 * a * b + 27.0 * c) / 54.0;
    let r2 = r * r;
    let q3 = q * q * q;
    let r2_minus_q3 = r2 - q3;
    let adiv3 = a / 3.0;
    let mut offset = 0;
    if r2_minus_q3 < 0.0 {
        let theta = bound_f64(r / q3.sqrt(), -1.0, 1.0).acos();
        let neg2_root_q = -2.0 * q.sqrt();
        let mut rr = neg2_root_q * (theta / 3.0).cos() - adiv3;
        s[offset] = rr;
        offset += 1;
        rr = neg2_root_q * ((theta + 2.0 * PI) / 3.0).cos() - adiv3;
        if !almost_dequal_ulps_f64(s[0], rr) {
            s[offset] = rr;
            offset += 1;
        }
        rr = neg2_root_q * ((theta - 2.0 * PI) / 3.0).cos() - adiv3;
        if !almost_dequal_ulps_f64(s[0], rr) && (offset == 1 || !almost_dequal_ulps_f64(s[1], rr)) {
            s[offset] = rr;
            offset += 1;
        }
    } else {
        let sqrt_r2_minus_q3 = r2_minus_q3.sqrt();
        let mut a = r.abs() + sqrt_r2_minus_q3;
        a = cube_root64(a);
        if r > 0.0 {
            a = -a;
        }
        if a != 0.0 {
            a += q / a;
        }
        let mut r2 = a - adiv3;
        s[offset] = r2;
        offset += 1;
        if almost_dequal_ulps_f64(r2, q3) {
            r2 = -a / 2.0 - adiv3;
            if !almost_dequal_ulps_f64(s[0], r2) {
                s[offset] = r2;
                offset += 1;
            }
        }
    }
    offset
}

fn cubic64_find_extrema(src: &[f64], t_values: &mut [f64]) -> usize {
    let a = src[0];
    let b = src[2];
    let c = src[4];
    let d = src[6];
    let a2 = d - a + 3.0 * (b - c);
    let b2 = 2.0 * (a - b - b + c);
    let c2 = b - a;
    quad64_roots_valid_t(a2, b2, c2, t_values)
}

fn cubic64_point_at_t(pts: &[P64; 4], t: f64) -> P64 {
    if t == 0.0 {
        return pts[0];
    }
    if t == 1.0 {
        return pts[3];
    }
    let one_t = 1.0 - t;
    let one_t2 = one_t * one_t;
    let a = one_t2 * one_t;
    let b = 3.0 * one_t2 * t;
    let t2 = t * t;
    let c = 3.0 * one_t * t2;
    let d = t2 * t;
    (
        a * pts[0].0 + b * pts[1].0 + c * pts[2].0 + d * pts[3].0,
        a * pts[0].1 + b * pts[1].1 + c * pts[2].1 + d * pts[3].1,
    )
}

fn cubic64_find_inflections(pts: &[P64; 4], t_values: &mut [f64]) -> usize {
    let ax = pts[1].0 - pts[0].0;
    let ay = pts[1].1 - pts[0].1;
    let bx = pts[2].0 - 2.0 * pts[1].0 + pts[0].0;
    let by = pts[2].1 - 2.0 * pts[1].1 + pts[0].1;
    let cx = pts[3].0 + 3.0 * (pts[1].0 - pts[2].0) - pts[0].0;
    let cy = pts[3].1 + 3.0 * (pts[1].1 - pts[2].1) - pts[0].1;
    quad64_roots_valid_t(
        bx * cy - by * cx,
        ax * cy - ay * cx,
        ax * by - ay * bx,
        t_values,
    )
}

fn cmp_f64(a: &f64, b: &f64) -> std::cmp::Ordering {
    if a < b {
        std::cmp::Ordering::Less
    } else if a > b {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

fn cubic64_binary_search(
    pts: &[P64; 4],
    min: f64,
    max: f64,
    axis_intercept: f64,
    x_axis: bool,
) -> f64 {
    let axis = |p: P64| if x_axis { p.0 } else { p.1 };
    let mut t = (min + max) / 2.0;
    let mut step = (t - min) / 2.0;
    let mut cubic_at_t = cubic64_point_at_t(pts, t);
    let mut calc_pos = axis(cubic_at_t);
    let mut calc_dist = calc_pos - axis_intercept;
    loop {
        let prior_t = min.max(t - step);
        let less_pt = cubic64_point_at_t(pts, prior_t);
        if approx_equal_half(less_pt.0, cubic_at_t.0) && approx_equal_half(less_pt.1, cubic_at_t.1)
        {
            return -1.0;
        }
        let less_dist = axis(less_pt) - axis_intercept;
        let last_step = step;
        step /= 2.0;
        let ok = if calc_dist > 0.0 {
            calc_dist > less_dist
        } else {
            calc_dist < less_dist
        };
        if ok {
            t = prior_t;
        } else {
            let next_t = t + last_step;
            if next_t > max {
                return -1.0;
            }
            let more_pt = cubic64_point_at_t(pts, next_t);
            if approx_equal_half(more_pt.0, cubic_at_t.0)
                && approx_equal_half(more_pt.1, cubic_at_t.1)
            {
                return -1.0;
            }
            let more_dist = axis(more_pt) - axis_intercept;
            let ok = if calc_dist > 0.0 {
                calc_dist <= more_dist
            } else {
                calc_dist >= more_dist
            };
            if ok {
                continue;
            }
            t = next_t;
        }
        let test_at_t = cubic64_point_at_t(pts, t);
        cubic_at_t = test_at_t;
        calc_pos = axis(cubic_at_t);
        calc_dist = calc_pos - axis_intercept;
        if approx_equal(calc_pos, axis_intercept) {
            break;
        }
    }
    t
}

fn cubic64_search_roots(
    pts: &[P64; 4],
    extrema: usize,
    axis_intercept: f64,
    x_axis: bool,
    extreme_ts: &mut [f64; 6],
    valid_roots: &mut [f64; 3],
) -> usize {
    let mut extrema = extrema + cubic64_find_inflections(pts, &mut extreme_ts[extrema..]);
    extreme_ts[extrema] = 0.0;
    extrema += 1;
    extreme_ts[extrema] = 1.0;
    extreme_ts[0..extrema].sort_by(cmp_f64);
    let mut valid_count = 0;
    let mut index = 0;
    while index < extrema {
        let min = extreme_ts[index];
        index += 1;
        let max = extreme_ts[index];
        if min == max {
            continue;
        }
        let new_t = cubic64_binary_search(pts, min, max, axis_intercept, x_axis);
        if new_t >= 0.0 {
            if valid_count >= 3 {
                return 0;
            }
            valid_roots[valid_count] = new_t;
            valid_count += 1;
        }
    }
    valid_count
}

fn cubic64_as_slice(pts: &[P64; 4]) -> [f64; 8] {
    [
        pts[0].0, pts[0].1, pts[1].0, pts[1].1, pts[2].0, pts[2].1, pts[3].0, pts[3].1,
    ]
}

fn cubic_intersect_horizontal(pts: &[P64; 4], axis_intercept: f64, roots: &mut [f64; 3]) -> usize {
    let slice = cubic64_as_slice(pts);
    let y_slice = &slice[1..];
    let (a, b, c, mut d) = cubic64_coefficients(y_slice);
    d -= axis_intercept;
    let mut count = cubic64_roots_valid_t(a, b, c, d, roots);
    let mut index = 0;
    while index < count {
        let calc_pt = cubic64_point_at_t(pts, roots[index]);
        if !approx_equal(calc_pt.1, axis_intercept) {
            let mut extreme_ts = [0.0; 6];
            let extrema = cubic64_find_extrema(y_slice, &mut extreme_ts);
            count =
                cubic64_search_roots(pts, extrema, axis_intercept, false, &mut extreme_ts, roots);
            break;
        }
        index += 1;
    }
    count
}

fn cubic_intersect_vertical(pts: &[P64; 4], axis_intercept: f64, roots: &mut [f64; 3]) -> usize {
    let slice = cubic64_as_slice(pts);
    let (a, b, c, mut d) = cubic64_coefficients(&slice);
    d -= axis_intercept;
    let mut count = cubic64_roots_valid_t(a, b, c, d, roots);
    let mut index = 0;
    while index < count {
        let calc_pt = cubic64_point_at_t(pts, roots[index]);
        if !approx_equal(calc_pt.0, axis_intercept) {
            let mut extreme_ts = [0.0; 6];
            let extrema = cubic64_find_extrema(&slice, &mut extreme_ts);
            count =
                cubic64_search_roots(pts, extrema, axis_intercept, true, &mut extreme_ts, roots);
            break;
        }
        index += 1;
    }
    count
}

fn cubic64_interp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn cubic64_chop_at(pts: &[P64; 4], t: f64) -> [P64; 7] {
    let mut dst = [(0.0, 0.0); 7];
    if t == 0.5 {
        dst[0] = pts[0];
        dst[1].0 = (pts[0].0 + pts[1].0) / 2.0;
        dst[1].1 = (pts[0].1 + pts[1].1) / 2.0;
        dst[2].0 = (pts[0].0 + 2.0 * pts[1].0 + pts[2].0) / 4.0;
        dst[2].1 = (pts[0].1 + 2.0 * pts[1].1 + pts[2].1) / 4.0;
        dst[3].0 = (pts[0].0 + 3.0 * (pts[1].0 + pts[2].0) + pts[3].0) / 8.0;
        dst[3].1 = (pts[0].1 + 3.0 * (pts[1].1 + pts[2].1) + pts[3].1) / 8.0;
        dst[4].0 = (pts[1].0 + 2.0 * pts[2].0 + pts[3].0) / 4.0;
        dst[4].1 = (pts[1].1 + 2.0 * pts[2].1 + pts[3].1) / 4.0;
        dst[5].0 = (pts[2].0 + pts[3].0) / 2.0;
        dst[5].1 = (pts[2].1 + pts[3].1) / 2.0;
        dst[6] = pts[3];
        return dst;
    }
    for axis in 0..2 {
        let get = |p: P64| if axis == 0 { p.0 } else { p.1 };
        let ab = cubic64_interp(get(pts[0]), get(pts[1]), t);
        let bc = cubic64_interp(get(pts[1]), get(pts[2]), t);
        let cd = cubic64_interp(get(pts[2]), get(pts[3]), t);
        let abc = cubic64_interp(ab, bc, t);
        let bcd = cubic64_interp(bc, cd, t);
        let abcd = cubic64_interp(abc, bcd, t);
        let vals = [get(pts[0]), ab, abc, abcd, bcd, cd, get(pts[3])];
        for (i, v) in vals.into_iter().enumerate() {
            if axis == 0 {
                dst[i].0 = v;
            } else {
                dst[i].1 = v;
            }
        }
    }
    dst
}

fn chop_mono_cubic_at_coord(
    src: &[Fp; 4],
    intercept: f32,
    vertical: bool,
    dst: &mut [Fp; 7],
) -> bool {
    let pts64: [P64; 4] = [
        (f64::from(src[0].0), f64::from(src[0].1)),
        (f64::from(src[1].0), f64::from(src[1].1)),
        (f64::from(src[2].0), f64::from(src[2].1)),
        (f64::from(src[3].0), f64::from(src[3].1)),
    ];
    let mut roots = [0.0; 3];
    let count = if vertical {
        cubic_intersect_vertical(&pts64, f64::from(intercept), &mut roots)
    } else {
        cubic_intersect_horizontal(&pts64, f64::from(intercept), &mut roots)
    };
    if count > 0 {
        let pair = cubic64_chop_at(&pts64, roots[0]);
        for i in 0..7 {
            dst[i] = (pair[i].0 as f32, pair[i].1 as f32);
        }
        true
    } else {
        false
    }
}

fn mono_cubic_closest_t(src: &[f32; 4], mut x: f32) -> f32 {
    let mut t = 0.5;
    let mut last_t;
    let mut best_t = t;
    let mut step = 0.25;
    let d = src[0];
    let a = src[3] + 3.0 * (src[1] - src[2]) - d;
    let b = 3.0 * (src[2] - src[1] - src[1] + d);
    let c = 3.0 * (src[1] - d);
    x -= d;
    let mut closest = SCALAR_MAX;
    loop {
        let loc = ((a * t + b) * t + c) * t;
        let dist = (loc - x).abs();
        if closest > dist {
            closest = dist;
            best_t = t;
        }
        last_t = t;
        t += if loc < x { step } else { -step };
        step *= 0.5;
        if !(closest > 0.25 && last_t != t) {
            break;
        }
    }
    nfe_new(best_t).unwrap()
}

fn chop_mono_cubic_at_x_edge(src: &[Fp; 4], x: f32, dst: &mut [Fp; 7]) {
    if chop_mono_cubic_at_coord(src, x, true, dst) {
        return;
    }
    let src_values = [src[0].0, src[1].0, src[2].0, src[3].0];
    chop_cubic_at2(src, mono_cubic_closest_t(&src_values, x), dst);
}

fn chop_mono_cubic_at_y_edge(src: &[Fp; 4], y: f32, dst: &mut [Fp; 7]) {
    if chop_mono_cubic_at_coord(src, y, false, dst) {
        return;
    }
    let src_values = [src[0].1, src[1].1, src[2].1, src[3].1];
    chop_cubic_at2(src, mono_cubic_closest_t(&src_values, y), dst);
}

fn chop_cubic_in_y(clip: &ClipRect, pts: &mut [Fp; 4]) {
    if pts[0].1 < clip.t {
        let mut tmp = [(0.0, 0.0); 7];
        chop_mono_cubic_at_y_edge(pts, clip.t, &mut tmp);
        if tmp[3].1 < clip.t && tmp[4].1 < clip.t && tmp[5].1 < clip.t {
            let tmp2: [Fp; 4] = [tmp[3], tmp[4], tmp[5], tmp[6]];
            chop_mono_cubic_at_y_edge(&tmp2, clip.t, &mut tmp);
        }
        tmp[3].1 = clip.t;
        tmp[4].1 = tmp[4].1.max(clip.t);
        pts[0] = tmp[3];
        pts[1] = tmp[4];
        pts[2] = tmp[5];
    }
    if pts[3].1 > clip.b {
        let mut tmp = [(0.0, 0.0); 7];
        chop_mono_cubic_at_y_edge(pts, clip.b, &mut tmp);
        tmp[3].1 = clip.b;
        tmp[2].1 = tmp[2].1.min(clip.b);
        pts[1] = tmp[1];
        pts[2] = tmp[2];
        pts[3] = tmp[3];
    }
}

// Line clipping, following the old backend line clipper.

fn is_nearly_zero_f32(v: f32) -> bool {
    v.abs() <= 1.0 / (1 << 12) as f32
}

fn ave_f32(a: f32, b: f32) -> f32 {
    (a + b) * 0.5
}

fn pin_unsorted_f32(value: f32, limit0: f32, limit1: f32) -> f32 {
    let (mut limit0, mut limit1) = (limit0, limit1);
    if limit1 < limit0 {
        std::mem::swap(&mut limit0, &mut limit1);
    }
    if value < limit0 {
        limit0
    } else if value > limit1 {
        limit1
    } else {
        value
    }
}

fn pin_unsorted_f64(value: f64, limit0: f64, limit1: f64) -> f64 {
    let (mut limit0, mut limit1) = (limit0, limit1);
    if limit1 < limit0 {
        std::mem::swap(&mut limit0, &mut limit1);
    }
    if value < limit0 {
        limit0
    } else if value > limit1 {
        limit1
    } else {
        value
    }
}

fn sect_with_horizontal(src: &[Fp; 2], y: f32) -> f32 {
    let dy = src[1].1 - src[0].1;
    if is_nearly_zero_f32(dy) {
        ave_f32(src[0].0, src[1].0)
    } else {
        let x0 = f64::from(src[0].0);
        let y0 = f64::from(src[0].1);
        let x1 = f64::from(src[1].0);
        let y1 = f64::from(src[1].1);
        let result = x0 + (f64::from(y) - y0) * (x1 - x0) / (y1 - y0);
        pin_unsorted_f64(result, x0, x1) as f32
    }
}

fn sect_with_vertical(src: &[Fp; 2], x: f32) -> f32 {
    let dx = src[1].0 - src[0].0;
    if is_nearly_zero_f32(dx) {
        ave_f32(src[0].1, src[1].1)
    } else {
        let x0 = f64::from(src[0].0);
        let y0 = f64::from(src[0].1);
        let x1 = f64::from(src[1].0);
        let y1 = f64::from(src[1].1);
        let result = y0 + (f64::from(x) - x0) * (y1 - y0) / (x1 - x0);
        result as f32
    }
}

fn sect_clamp_with_vertical(src: &[Fp; 2], x: f32) -> f32 {
    let y = sect_with_vertical(src, x);
    pin_unsorted_f32(y, src[0].1, src[1].1)
}

fn line_clip(src: &[Fp; 2], clip: &ClipRect) -> Vec<Fp> {
    let (mut index0, mut index1) = if src[0].1 < src[1].1 { (0, 1) } else { (1, 0) };
    if src[index1].1 <= clip.t {
        return Vec::new();
    }
    if src[index0].1 >= clip.b {
        return Vec::new();
    }
    let mut tmp = *src;
    if src[index0].1 < clip.t {
        tmp[index0] = (sect_with_horizontal(src, clip.t), clip.t);
    }
    if tmp[index1].1 > clip.b {
        tmp[index1] = (sect_with_horizontal(src, clip.b), clip.b);
    }
    let mut result_storage = [(0.0, 0.0); 4];
    let mut line_count = 1usize;
    let mut reverse;
    if src[0].0 < src[1].0 {
        index0 = 0;
        index1 = 1;
        reverse = false;
    } else {
        index0 = 1;
        index1 = 0;
        reverse = true;
    }
    let result: Vec<Fp> = if tmp[index1].0 <= clip.l {
        tmp[0].0 = clip.l;
        tmp[1].0 = clip.l;
        reverse = false;
        tmp.to_vec()
    } else if tmp[index0].0 >= clip.r {
        tmp[0].0 = clip.r;
        tmp[1].0 = clip.r;
        reverse = false;
        tmp.to_vec()
    } else {
        let mut offset = 0;
        if tmp[index0].0 < clip.l {
            result_storage[offset] = (clip.l, tmp[index0].1);
            offset += 1;
            result_storage[offset] = (clip.l, sect_clamp_with_vertical(&tmp, clip.l));
        } else {
            result_storage[offset] = tmp[index0];
        }
        offset += 1;
        if tmp[index1].0 > clip.r {
            result_storage[offset] = (clip.r, sect_clamp_with_vertical(&tmp, clip.r));
            offset += 1;
            result_storage[offset] = (clip.r, tmp[index1].1);
        } else {
            result_storage[offset] = tmp[index1];
        }
        line_count = offset;
        result_storage.to_vec()
    };
    let mut points = [(0.0, 0.0); 4];
    if reverse {
        for i in 0..=line_count {
            points[line_count - i] = result[i];
        }
    } else {
        let len = line_count + 1;
        points[0..len].copy_from_slice(&result[0..len]);
    }
    points[0..line_count + 1].to_vec()
}

// Edge clipping of one contour segment to the target rect.

fn bounds_from_points(points: &[Fp]) -> Option<ClipRect> {
    let mut l = f32::INFINITY;
    let mut t = f32::INFINITY;
    let mut r = f32::NEG_INFINITY;
    let mut b = f32::NEG_INFINITY;
    for p in points {
        if !p.0.is_finite() || !p.1.is_finite() {
            return None;
        }
        l = l.min(p.0);
        t = t.min(p.1);
        r = r.max(p.0);
        b = b.max(p.1);
    }
    Some(ClipRect { l, t, r, b })
}

fn quick_reject(bounds: &ClipRect, clip: &ClipRect) -> bool {
    bounds.t >= clip.b || bounds.b <= clip.t
}

fn sort_increasing_y(src: &[Fp], dst: &mut [Fp]) -> bool {
    if src[0].1 > src[src.len() - 1].1 {
        for (i, p) in src.iter().rev().enumerate() {
            dst[i] = *p;
        }
        true
    } else {
        dst[..src.len()].copy_from_slice(src);
        false
    }
}

fn push_vline(edges: &mut Vec<Piece>, x: f32, mut y0: f32, mut y1: f32, reverse: bool) {
    if reverse {
        std::mem::swap(&mut y0, &mut y1);
    }
    edges.push(Piece::Line((x, y0), (x, y1)));
}

fn chop_mono_quad_at(c0: f32, c1: f32, c2: f32, target: f32) -> Option<f32> {
    let a = c0 - c1 - c1 + c2;
    let b = 2.0 * (c1 - c0);
    let c = c0 - target;
    let mut roots = [0.0f32; 3];
    let count = find_unit_quad_roots(a, b, c, &mut roots);
    if count != 0 { Some(roots[0]) } else { None }
}

fn chop_quad_in_y(clip: &ClipRect, pts: &mut [Fp; 3]) {
    if pts[0].1 < clip.t {
        if let Some(t) = chop_mono_quad_at(pts[0].1, pts[1].1, pts[2].1, clip.t) {
            let mut tmp = [(0.0, 0.0); 5];
            chop_quad_at(pts, t, &mut tmp);
            tmp[2].1 = clip.t;
            tmp[3].1 = tmp[3].1.max(clip.t);
            pts[0] = tmp[2];
            pts[1] = tmp[3];
        } else {
            for p in pts.iter_mut() {
                if p.1 < clip.t {
                    p.1 = clip.t;
                }
            }
        }
    }
    if pts[2].1 > clip.b {
        if let Some(t) = chop_mono_quad_at(pts[0].1, pts[1].1, pts[2].1, clip.b) {
            let mut tmp = [(0.0, 0.0); 5];
            chop_quad_at(pts, t, &mut tmp);
            tmp[1].1 = tmp[1].1.min(clip.b);
            tmp[2].1 = clip.b;
            pts[1] = tmp[1];
            pts[2] = tmp[2];
        } else {
            for p in pts.iter_mut() {
                if p.1 > clip.b {
                    p.1 = clip.b;
                }
            }
        }
    }
}

fn push_quad_piece(edges: &mut Vec<Piece>, pts: &[Fp; 3], reverse: bool) {
    if reverse {
        edges.push(Piece::Quad([pts[2], pts[1], pts[0]]));
    } else {
        edges.push(Piece::Quad(*pts));
    }
}

fn clip_mono_quad(src: &[Fp; 3], clip: &ClipRect, edges: &mut Vec<Piece>) {
    let mut pts = [(0.0, 0.0); 3];
    let mut reverse = sort_increasing_y(src, &mut pts);
    if pts[2].1 <= clip.t || pts[0].1 >= clip.b {
        return;
    }
    chop_quad_in_y(clip, &mut pts);
    if pts[0].0 > pts[2].0 {
        pts.swap(0, 2);
        reverse = !reverse;
    }
    if pts[2].0 <= clip.l {
        push_vline(edges, clip.l, pts[0].1, pts[2].1, reverse);
        return;
    }
    if pts[0].0 >= clip.r {
        push_vline(edges, clip.r, pts[0].1, pts[2].1, reverse);
        return;
    }
    if pts[0].0 < clip.l {
        if let Some(t) = chop_mono_quad_at(pts[0].0, pts[1].0, pts[2].0, clip.l) {
            let mut tmp = [(0.0, 0.0); 5];
            chop_quad_at(&pts, t, &mut tmp);
            push_vline(edges, clip.l, tmp[0].1, tmp[2].1, reverse);
            tmp[2].0 = clip.l;
            tmp[3].0 = tmp[3].0.max(clip.l);
            pts[0] = tmp[2];
            pts[1] = tmp[3];
        } else {
            push_vline(edges, clip.l, pts[0].1, pts[2].1, reverse);
            return;
        }
    }
    if pts[2].0 > clip.r {
        if let Some(t) = chop_mono_quad_at(pts[0].0, pts[1].0, pts[2].0, clip.r) {
            let mut tmp = [(0.0, 0.0); 5];
            chop_quad_at(&pts, t, &mut tmp);
            tmp[1].0 = tmp[1].0.min(clip.r);
            tmp[2].0 = clip.r;
            push_quad_piece(edges, &[tmp[0], tmp[1], tmp[2]], reverse);
            push_vline(edges, clip.r, tmp[2].1, tmp[4].1, reverse);
        } else {
            pts[1].0 = pts[1].0.min(clip.r);
            pts[2].0 = pts[2].0.min(clip.r);
            push_quad_piece(edges, &pts, reverse);
        }
    } else {
        push_quad_piece(edges, &pts, reverse);
    }
}

fn push_cubic_piece(edges: &mut Vec<Piece>, pts: &[Fp; 4], reverse: bool) {
    if reverse {
        edges.push(Piece::Cubic([pts[3], pts[2], pts[1], pts[0]]));
    } else {
        edges.push(Piece::Cubic(*pts));
    }
}

fn clip_mono_cubic(src: &[Fp; 4], clip: &ClipRect, edges: &mut Vec<Piece>) {
    let mut pts = [(0.0, 0.0); 4];
    let mut reverse = sort_increasing_y(src, &mut pts);
    if pts[3].1 <= clip.t || pts[0].1 >= clip.b {
        return;
    }
    chop_cubic_in_y(clip, &mut pts);
    if pts[0].0 > pts[3].0 {
        pts.swap(0, 3);
        pts.swap(1, 2);
        reverse = !reverse;
    }
    if pts[3].0 <= clip.l {
        push_vline(edges, clip.l, pts[0].1, pts[3].1, reverse);
        return;
    }
    if pts[0].0 >= clip.r {
        push_vline(edges, clip.r, pts[0].1, pts[3].1, reverse);
        return;
    }
    if pts[0].0 < clip.l {
        let mut tmp = [(0.0, 0.0); 7];
        chop_mono_cubic_at_x_edge(&pts, clip.l, &mut tmp);
        push_vline(edges, clip.l, tmp[0].1, tmp[3].1, reverse);
        tmp[3].0 = clip.l;
        tmp[4].0 = tmp[4].0.max(clip.l);
        pts[0] = tmp[3];
        pts[1] = tmp[4];
        pts[2] = tmp[5];
    }
    if pts[3].0 > clip.r {
        let mut tmp = [(0.0, 0.0); 7];
        chop_mono_cubic_at_x_edge(&pts, clip.r, &mut tmp);
        tmp[3].0 = clip.r;
        tmp[2].0 = tmp[2].0.min(clip.r);
        push_cubic_piece(edges, &[tmp[0], tmp[1], tmp[2], tmp[3]], reverse);
        push_vline(edges, clip.r, tmp[3].1, tmp[6].1, reverse);
    } else {
        push_cubic_piece(edges, &pts, reverse);
    }
}

fn clip_line_piece(p0: Fp, p1: Fp, clip: &ClipRect, edges: &mut Vec<Piece>) {
    let points = line_clip(&[p0, p1], clip);
    for pair in points.windows(2) {
        edges.push(Piece::Line(pair[0], pair[1]));
    }
}

fn clip_quad_piece(p0: Fp, p1: Fp, p2: Fp, clip: &ClipRect, edges: &mut Vec<Piece>) {
    let pts = [p0, p1, p2];
    let Some(bounds) = bounds_from_points(&pts) else {
        return;
    };
    if !quick_reject(&bounds, clip) {
        let mut mono_y = [(0.0, 0.0); 5];
        let count_y = chop_quad_at_y_extrema(&pts, &mut mono_y);
        for y in 0..=count_y {
            let y_points = [mono_y[y * 2], mono_y[y * 2 + 1], mono_y[y * 2 + 2]];
            let mut mono_x = [(0.0, 0.0); 5];
            let count_x = chop_quad_at_x_extrema(&y_points, &mut mono_x);
            for x in 0..=count_x {
                let x_points = [mono_x[x * 2], mono_x[x * 2 + 1], mono_x[x * 2 + 2]];
                clip_mono_quad(&x_points, clip, edges);
            }
        }
    }
}

fn too_big_for_reliable_float_math(bounds: &ClipRect) -> bool {
    let limit = (1 << 22) as f32;
    bounds.l < -limit || bounds.t < -limit || bounds.r > limit || bounds.b > limit
}

fn clip_cubic_piece(p0: Fp, p1: Fp, p2: Fp, p3: Fp, clip: &ClipRect, edges: &mut Vec<Piece>) {
    let pts = [p0, p1, p2, p3];
    let Some(bounds) = bounds_from_points(&pts) else {
        return;
    };
    if bounds.b > clip.t && bounds.t < clip.b {
        if too_big_for_reliable_float_math(&bounds) {
            clip_line_piece(p0, p3, clip, edges);
        } else {
            let mut mono_y = [(0.0, 0.0); 10];
            let count_y = chop_cubic_at_y_extrema(&pts, &mut mono_y);
            for y in 0..=count_y {
                let y_points = [
                    mono_y[y * 3],
                    mono_y[y * 3 + 1],
                    mono_y[y * 3 + 2],
                    mono_y[y * 3 + 3],
                ];
                let mut mono_x = [(0.0, 0.0); 10];
                let count_x = chop_cubic_at_x_extrema(&y_points, &mut mono_x);
                for x in 0..=count_x {
                    let x_points = [
                        mono_x[x * 3],
                        mono_x[x * 3 + 1],
                        mono_x[x * 3 + 2],
                        mono_x[x * 3 + 3],
                    ];
                    clip_mono_cubic(&x_points, clip, edges);
                }
            }
        }
    }
}

/// Flatten a path for filling, subdividing curves the way the
/// tiny-skia scan converter does. Points are scaled integers
/// divided by 256 (antialiased) or 64 (crisp), returned as f64
/// device coordinates. Curves are chopped at y extrema, and
/// when the path extends past the target rect of
/// `clip_w` by `clip_h`, curves are clipped to that rect before
/// subdivision, as the old backend edge builder did.
pub fn flatten_path_tiny(
    path: &usvg::geom::path::Path,
    ts: Affine,
    aa: bool,
    clip_w: u32,
    clip_h: u32,
) -> Vec<Subpath> {
    let scale: f64 = if aa { 256.0 } else { 64.0 };
    let shift_aa: i32 = if aa { 2 } else { 0 };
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
    let map = |p: usvg::Point| -> Fp { (p.x * sx + p.y * kx + tx, p.x * ky + p.y * sy + ty) };
    let fp64 = |p: Fp| (f64::from(p.0), f64::from(p.1));

    // Collect contour segments with the closing line of each
    // contour, as the old backend edge iterator did.
    let mut pieces: Vec<Piece> = Vec::with_capacity(path.len() + 1);
    let mut start = (0.0, 0.0);
    let mut pos = (0.0, 0.0);
    let mut has = false;
    let mut needs_close = false;
    for seg in path.segments() {
        match seg {
            usvg::geom::path::PathSegment::MoveTo(p) => {
                let q = map(p);
                if needs_close {
                    pieces.push(Piece::Line(pos, start));
                }
                start = q;
                pos = q;
                needs_close = false;
                has = true;
            }
            usvg::geom::path::PathSegment::LineTo(p) => {
                if !has {
                    continue;
                }
                let q = map(p);
                pieces.push(Piece::Line(pos, q));
                pos = q;
                needs_close = true;
            }
            usvg::geom::path::PathSegment::QuadTo(c, p) => {
                if !has {
                    continue;
                }
                let q = map(p);
                pieces.push(Piece::Quad([pos, map(c), q]));
                pos = q;
                needs_close = true;
            }
            usvg::geom::path::PathSegment::CubicTo(c1, c2, p) => {
                if !has {
                    continue;
                }
                let q = map(p);
                pieces.push(Piece::Cubic([pos, map(c1), map(c2), q]));
                pos = q;
                needs_close = true;
            }
            usvg::geom::path::PathSegment::Close => {
                if has && needs_close {
                    pieces.push(Piece::Line(pos, start));
                    pos = start;
                    needs_close = false;
                }
            }
        }
    }
    if has && needs_close {
        pieces.push(Piece::Line(pos, start));
    }
    if pieces.is_empty() {
        return Vec::new();
    }

    let clip = ClipRect {
        l: 0.0,
        t: 0.0,
        r: clip_w as f32,
        b: clip_h as f32,
    };
    let contained = {
        let (mut minx, mut miny) = (f32::INFINITY, f32::INFINITY);
        let (mut maxx, mut maxy) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for piece in &pieces {
            let pts: &[Fp] = match piece {
                Piece::Line(a, b) => &[*a, *b],
                Piece::Quad(q) => q,
                Piece::Cubic(c) => c,
            };
            for p in pts {
                minx = minx.min(p.0);
                miny = miny.min(p.1);
                maxx = maxx.max(p.0);
                maxy = maxy.max(p.1);
            }
        }
        minx.floor() >= 0.0 && miny.floor() >= 0.0 && maxx.ceil() <= clip.r && maxy.ceil() <= clip.b
    };

    let mut out: Vec<Subpath> = Vec::with_capacity(pieces.len());
    let emit_line = |out: &mut Vec<Subpath>, a: Fp, b: Fp| {
        out.push(Subpath {
            points: vec![fp64(a), fp64(b)],
            closed: false,
        });
    };
    let emit_quad = |out: &mut Vec<Subpath>, q: [Fp; 3]| {
        let mut points = Vec::new();
        quad_piece(
            fp64(q[0]),
            fp64(q[1]),
            fp64(q[2]),
            scale,
            shift_aa,
            &mut points,
        );
        out.push(Subpath {
            points,
            closed: false,
        });
    };
    let emit_cubic = |out: &mut Vec<Subpath>, c: [Fp; 4]| {
        let mut points = Vec::new();
        cubic_piece(
            fp64(c[0]),
            fp64(c[1]),
            fp64(c[2]),
            fp64(c[3]),
            scale,
            &mut points,
        );
        out.push(Subpath {
            points,
            closed: false,
        });
    };
    let emit_direct = |out: &mut Vec<Subpath>, piece: &Piece| match piece {
        Piece::Line(a, b) => emit_line(out, *a, *b),
        Piece::Quad(q) => emit_quad(out, *q),
        Piece::Cubic(c) => emit_cubic(out, *c),
    };

    for piece in &pieces {
        if contained {
            match piece {
                Piece::Line(a, b) => emit_line(&mut out, *a, *b),
                Piece::Quad(q) => {
                    let mut dst = [(0.0, 0.0); 5];
                    let n = chop_quad_at_y_extrema(q, &mut dst);
                    for i in 0..=n {
                        emit_quad(&mut out, [dst[i * 2], dst[i * 2 + 1], dst[i * 2 + 2]]);
                    }
                }
                Piece::Cubic(c) => {
                    let mut dst = [(0.0, 0.0); 10];
                    let n = chop_cubic_at_y_extrema(c, &mut dst);
                    for i in 0..=n {
                        emit_cubic(
                            &mut out,
                            [dst[i * 3], dst[i * 3 + 1], dst[i * 3 + 2], dst[i * 3 + 3]],
                        );
                    }
                }
            }
        } else {
            let mut edges: Vec<Piece> = Vec::new();
            match piece {
                Piece::Line(a, b) => clip_line_piece(*a, *b, &clip, &mut edges),
                Piece::Quad(q) => clip_quad_piece(q[0], q[1], q[2], &clip, &mut edges),
                Piece::Cubic(c) => clip_cubic_piece(c[0], c[1], c[2], c[3], &clip, &mut edges),
            }
            for edge in &edges {
                emit_direct(&mut out, edge);
            }
        }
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
    fn tiny_quad_subdivides_on_grid() {
        let subs = flatten_path_tiny(&path(), Affine::IDENTITY, true, 1000, 1000);
        assert!(subs.len() >= 2);
        let ymax = subs
            .iter()
            .flat_map(|s| s.points.iter().map(|p| p.1))
            .fold(f64::MIN, f64::max);
        assert!((ymax - 50.0).abs() < 0.5, "ymax {ymax}");
        for s in &subs {
            for p in &s.points {
                assert_eq!(p.0 * 256.0, (p.0 * 256.0).round());
                assert_eq!(p.1 * 256.0, (p.1 * 256.0).round());
            }
        }
    }
}
