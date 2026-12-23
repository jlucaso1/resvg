// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::affine::Affine;

/// Premultiplied RGBA bytes for one tile: a pattern tile or a
/// decoded image. Texels stay premultiplied, as in the old
/// backend's pixmaps, so sampling never rounds through a
/// straight representation.
pub struct Tile {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub(crate) fn mad32(f: f32, m: f32, a: f32) -> f32 {
    f * m + a
}

pub(crate) fn fract32(v: f32) -> f32 {
    v - v.floor()
}

fn ulp_sub(v: f32) -> f32 {
    f32::from_bits(v.to_bits() - 1)
}

/// Exclusive repeat of a coordinate into [0, limit), in f32
/// arithmetic as in the old backend sampler. The f32 rounding
/// of `v * inv_limit` near multiples of the limit decides which
/// texel a sample point just below a tile boundary lands on,
/// so this must not be replaced by integer wrapping.
fn tile_coord(v: f32, limit: f32, inv_limit: f32, wrap: bool) -> f32 {
    if wrap {
        v - (v * inv_limit).floor() * limit
    } else {
        v
    }
}

impl Tile {
    pub fn from_premultiplied(data: &[u8], width: u32, height: u32) -> Self {
        Self {
            data: data.to_vec(),
            width,
            height,
        }
    }

    /// Texel at already tiled coordinates: clamp to
    /// [0, limit - 1ulp], truncate, load scaled by 1/255.
    fn texel_at(&self, x: f32, y: f32) -> [f32; 4] {
        const FACTOR: f32 = 1.0 / 255.0;
        let cx = x.max(0.0).min(ulp_sub(self.width as f32));
        let cy = y.max(0.0).min(ulp_sub(self.height as f32));
        let ix = (cx as i32).clamp(0, self.width as i32 - 1) as usize;
        let row = (cy as i32).clamp(0, self.height as i32 - 1) as usize;
        let i = (row * self.width as usize + ix) * 4;
        [
            f32::from(self.data[i]) * FACTOR,
            f32::from(self.data[i + 1]) * FACTOR,
            f32::from(self.data[i + 2]) * FACTOR,
            f32::from(self.data[i + 3]) * FACTOR,
        ]
    }

    fn gather_texel(&self, x: f32, y: f32, wrap: bool) -> [f32; 4] {
        let tx = tile_coord(x, self.width as f32, 1.0 / self.width as f32, wrap);
        let ty = tile_coord(y, self.height as f32, 1.0 / self.height as f32, wrap);
        self.texel_at(tx, ty)
    }

    fn sample_nearest(&self, x: f32, y: f32, wrap: bool) -> [f32; 4] {
        let tx = tile_coord(x, self.width as f32, 1.0 / self.width as f32, wrap);
        let ty = tile_coord(y, self.height as f32, 1.0 / self.height as f32, wrap);
        self.texel_at(tx, ty)
    }

    fn sample_bilinear(&self, x: f32, y: f32, wrap: bool) -> [f32; 4] {
        // Texel centres sit at i + 0.5. The four sample points
        // are at (x +- 0.5, y +- 0.5), each tiled and gathered
        // separately, with weights from the fraction across
        // the centre texel pair, in premultiplied f32.
        let fx = fract32(x + 0.5);
        let fy = fract32(y + 0.5);
        let wx = [1.0 - fx, fx];
        let wy = [1.0 - fy, fy];
        let mut acc = [0.0f32; 4];
        let mut sy = y + -0.5;
        for j in 0..2 {
            let mut sx = x + -0.5;
            for i in 0..2 {
                let t = self.gather_texel(sx, sy, wrap);
                let w = wx[i] * wy[j];
                for c in 0..4 {
                    acc[c] = mad32(w, t[c], acc[c]);
                }
                sx += 1.0;
            }
            sy += 1.0;
        }
        acc
    }

    fn sample_bicubic(&self, x: f32, y: f32, wrap: bool) -> [f32; 4] {
        // The cubic filter the old backend used for its bicubic
        // quality: sample points at offsets -1.5, -0.5, +0.5,
        // +1.5 from the sample centre, each tiled and gathered
        // separately. The near weights are
        // (1 + 9t + 27t^2 - 21t^3) / 18 and the far weights are
        // (7t^3 - 6t^2) / 18, with t the fraction across the
        // centre texel pair, evaluated in premultiplied f32.
        fn near(t: f32) -> f32 {
            mad32(
                t,
                mad32(t, mad32(-21.0 / 18.0, t, 27.0 / 18.0), 9.0 / 18.0),
                1.0 / 18.0,
            )
        }
        fn far(t: f32) -> f32 {
            (t * t) * mad32(7.0 / 18.0, t, -6.0 / 18.0)
        }
        let one = 1.0f32;
        let fx = fract32(x + 0.5);
        let fy = fract32(y + 0.5);
        let wx = [far(one - fx), near(one - fx), near(fx), far(fx)];
        let wy = [far(one - fy), near(one - fy), near(fy), far(fy)];
        let mut acc = [0.0f32; 4];
        let mut sy = y + -1.5;
        for j in 0..4 {
            let mut sx = x + -1.5;
            for i in 0..4 {
                let t = self.gather_texel(sx, sy, wrap);
                let w = wx[i] * wy[j];
                for c in 0..4 {
                    acc[c] = mad32(w, t[c], acc[c]);
                }
                sx += 1.0;
            }
            sy += 1.0;
        }
        // Clamp0 then ClampA, as the old backend pipeline applies
        // after bicubic sampling.
        for c in 0..4 {
            acc[c] = acc[c].max(0.0);
        }
        for c in 0..4 {
            acc[c] = acc[c].min(1.0);
        }
        acc
    }
}

/// Apply a stored inverse shader transform to a device point
/// the way the old backend pipeline transform stage did, in
/// f32 with multiply-add order x*sx + (y*kx + tx).
fn apply_shader_inv(inv: &Affine, x: f64, y: f64) -> (f32, f32) {
    let (xf, yf) = (x as f32, y as f32);
    (
        mad32(xf, inv.a as f32, mad32(yf, inv.c as f32, inv.e as f32)),
        mad32(xf, inv.b as f32, mad32(yf, inv.d as f32, inv.f as f32)),
    )
}

fn unpremultiply(p: [f64; 4]) -> [u8; 4] {
    let a = p[3].clamp(0.0, 255.0);
    if a <= 0.0 {
        return [0, 0, 0, 0];
    }
    let conv = |c: f64| ((c * 255.0 / a).round().clamp(0.0, 255.0)) as u8;
    [conv(p[0]), conv(p[1]), conv(p[2]), a.round() as u8]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sampling {
    Nearest,
    Bilinear,
    Bicubic,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spread {
    Pad,
    Reflect,
    Repeat,
}

impl Spread {
    pub fn apply(self, t: f64) -> f64 {
        match self {
            Spread::Pad => t.clamp(0.0, 1.0),
            Spread::Repeat => t.rem_euclid(1.0),
            Spread::Reflect => {
                let m = t.rem_euclid(2.0);
                if m > 1.0 { 2.0 - m } else { m }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Stop {
    pub offset: f64,
    pub color: [f64; 4],
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn mix_stops_float(a: [f64; 4], b: [f64; 4], t: f64, linear_rgb: bool) -> [f64; 4] {
    let t = t.clamp(0.0, 1.0);
    if linear_rgb {
        std::array::from_fn(|i| {
            if i == 3 {
                a[3] + (b[3] - a[3]) * t
            } else {
                let ca = srgb_to_linear(a[i] / 255.0);
                let cb = srgb_to_linear(b[i] / 255.0);
                linear_to_srgb(ca + (cb - ca) * t) * 255.0
            }
        })
    } else {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    }
}

fn ramp_float(stops: &[Stop], t: f64, spread: Spread, linear_rgb: bool) -> [f64; 4] {
    let to_f = |c: [f64; 4]| c;
    if stops.is_empty() {
        return [0.0; 4];
    }
    let t = spread.apply(t);
    if t <= stops[0].offset {
        return to_f(stops[0].color);
    }
    if t >= stops[stops.len() - 1].offset {
        return to_f(stops[stops.len() - 1].color);
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t < b.offset {
            let span = b.offset - a.offset;
            if span <= 0.0 {
                return to_f(b.color);
            }
            return mix_stops_float(a.color, b.color, (t - a.offset) / span, linear_rgb);
        }
        if t == b.offset {
            // Continue so a later stop at the same offset wins for
            // t past it, and this stop wins exactly here if it is
            // the last one at this offset. The windows loop below
            // handles the rest; fall through by returning on the
            // segment that ends here when no duplicate follows.
            let has_dup = stops.iter().filter(|s| s.offset == t).count() > 1;
            if !has_dup {
                return to_f(b.color);
            }
        }
    }
    to_f(stops[stops.len() - 1].color)
}

/// `ramp_float` specialised for pad spread without linearRGB
/// interpolation. Every arithmetic step matches the general
/// path, so the returned colours are identical.
#[inline]
pub(crate) fn ramp_float_pad(stops: &[Stop], t: f64) -> [f64; 4] {
    if stops.is_empty() {
        return [0.0; 4];
    }
    let t = t.clamp(0.0, 1.0);
    if t <= stops[0].offset {
        return stops[0].color;
    }
    if t >= stops[stops.len() - 1].offset {
        return stops[stops.len() - 1].color;
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t < b.offset {
            let span = b.offset - a.offset;
            if span <= 0.0 {
                return b.color;
            }
            let lt = ((t - a.offset) / span).clamp(0.0, 1.0);
            return [
                a.color[0] + (b.color[0] - a.color[0]) * lt,
                a.color[1] + (b.color[1] - a.color[1]) * lt,
                a.color[2] + (b.color[2] - a.color[2]) * lt,
                a.color[3] + (b.color[3] - a.color[3]) * lt,
            ];
        }
        if t == b.offset {
            let has_dup = stops.iter().filter(|s| s.offset == t).count() > 1;
            if !has_dup {
                return b.color;
            }
        }
    }
    stops[stops.len() - 1].color
}

fn ramp(stops: &[Stop], t: f64, spread: Spread, linear_rgb: bool) -> [u8; 4] {
    let c = ramp_float(stops, t, spread, linear_rgb);
    std::array::from_fn(|i| c[i].round().clamp(0.0, 255.0) as u8)
}

/// Gradient parameter of point `(px, py)` for a two-point radial
/// gradient with focal circle `(fx, fy, fr)` and outer circle
/// `(cx, cy, r)`, all in gradient space.
fn radial_t_value(cx: f64, cy: f64, r: f64, fx: f64, fy: f64, fr: f64, px: f64, py: f64) -> f64 {
    let (dx, dy) = (cx - fx, cy - fy);
    let (ex, ey) = (px - fx, py - fy);
    let dr = r - fr;
    let a = dx * dx + dy * dy - dr * dr;
    let b = -2.0 * (ex * dx + ey * dy + fr * dr);
    let c = ex * ex + ey * ey - fr * fr;
    if dx * dx + dy * dy < 1e-12 {
        // Concentric: t follows from the distance alone.
        if dr.abs() < 1e-12 {
            if c > 0.0 { 1.0 } else { 0.0 }
        } else {
            ((ex * ex + ey * ey).sqrt() - fr) / dr
        }
    } else if a.abs() < 1e-12 {
        if b.abs() < 1e-12 {
            if c > 0.0 { 1.0 } else { 0.0 }
        } else {
            -c / b
        }
    } else {
        let disc = b * b - 4.0 * a * c;
        if disc < 0.0 {
            (ex * ex + ey * ey).sqrt() / r.max(1e-12)
        } else {
            let sq = disc.sqrt();
            let t1 = (-b + sq) / (2.0 * a);
            let t2 = (-b - sq) / (2.0 * a);
            // Squaring |P - C(t)| = R(t) adds a root with a
            // negative radius. Keep roots with R(t) >= 0. If both
            // survive, take the smaller t, the first circle that
            // reaches the point as the cone grows from the focal
            // circle.
            let valid = |t: f64| fr + t * dr >= -1e-9;
            match (valid(t1), valid(t2)) {
                (true, true) => t1.min(t2),
                (true, false) => t1,
                (false, true) => t2,
                (false, false) => t1.max(t2),
            }
        }
    }
}

/// Candidate t values where the ramp changes segment or jumps:
/// stop offsets, plus spread cycle boundaries.
fn ramp_candidates(stops: &[Stop], spread: Spread, tmin: f64, tmax: f64) -> Vec<f64> {
    let mut cand: Vec<f64> = Vec::new();
    for s in stops {
        let o = s.offset;
        match spread {
            Spread::Pad => cand.push(o),
            Spread::Repeat => {
                let n0 = (tmin - o).floor() as i64 - 1;
                let n1 = (tmax - o).ceil() as i64 + 1;
                for n in n0..=n1 {
                    cand.push(o + n as f64);
                }
            }
            Spread::Reflect => {
                let n0 = ((tmin - o) / 2.0).floor() as i64 - 1;
                let n1 = ((tmax - o) / 2.0).ceil() as i64 + 1;
                for n in n0..=n1 {
                    cand.push(o + 2.0 * n as f64);
                    cand.push(-o + 2.0 * n as f64);
                }
            }
        }
    }
    cand
}

/// Low-precision linear gradient data following the old
/// backend gradient stage: a single f32 matrix mapping device
/// points to the gradient parameter, plus per-segment
/// factor and bias colours in normalized f32.
pub struct LowpLinear {
    m: [f32; 6],
    factors: Vec<[f32; 4]>,
    biases: Vec<[f32; 4]>,
    t_values: Vec<f32>,
    monotonic_t: bool,
}

impl LowpLinear {
    pub fn new(
        grad_ts: usvg::Transform,
        node_ts: usvg::Transform,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stops: &[Stop],
    ) -> Option<Self> {
        if stops.len() < 2 {
            return None;
        }
        let combined = grad_ts.post_concat(node_ts);
        let inv = combined.invert()?;
        let (mut vx, mut vy) = (x2 - x1, y2 - y1);
        let mag = (vx * vx + vy * vy).sqrt();
        if mag == 0.0 || !mag.is_finite() {
            return None;
        }
        let inv_mag = 1.0 / mag;
        vx *= inv_mag;
        vy *= inv_mag;
        let sdot = |a: f32, b: f32, c: f32, d: f32| a * b + c * d;
        let (sin, cos) = (-vy, vx);
        let cos_inv = 1.0 - cos;
        let mut unit = usvg::Transform::from_row(
            cos,
            sin,
            -sin,
            cos,
            sdot(sin, y1, cos_inv, x1),
            sdot(-sin, x1, cos_inv, y1),
        );
        unit = unit.post_translate(-x1, -y1);
        unit = unit.post_scale(inv_mag, inv_mag);
        let m_ts = inv.post_concat(unit);

        let col32 = |s: &Stop| -> [f32; 4] { std::array::from_fn(|i| s.color[i] as f32 / 255.0) };
        let mut pos: Vec<f32> = stops
            .iter()
            .map(|s| (s.offset as f32).clamp(0.0, 1.0))
            .collect();
        let mut cols: Vec<[f32; 4]> = stops.iter().map(col32).collect();
        let dummy_first = pos[0] != 0.0;
        if dummy_first {
            pos.insert(0, 0.0);
            let c = cols[0];
            cols.insert(0, c);
        }
        if *pos.last().unwrap() != 1.0 {
            pos.push(1.0);
            let c = *cols.last().unwrap();
            cols.push(c);
        }
        let start_index = if dummy_first { 0 } else { 1 };
        let mut prev = 0.0f32;
        for i in start_index..pos.len() {
            let curr = if i + 1 == pos.len() {
                1.0
            } else {
                pos[i].clamp(prev, 1.0)
            };
            pos[i] = curr.clamp(0.0, 1.0);
            prev = curr;
        }

        let (first_stop, last_stop) = if cols.len() > 2 {
            let first = if cols[0] != cols[1] { 0 } else { 1 };
            let len = cols.len();
            let last = if cols[len - 2] != cols[len - 1] {
                len - 1
            } else {
                len - 2
            };
            (first, last)
        } else {
            (0, 1)
        };

        let mut factors: Vec<[f32; 4]> = Vec::new();
        let mut biases: Vec<[f32; 4]> = Vec::new();
        let mut t_values: Vec<f32> = Vec::new();
        let mut t_l = pos[first_stop];
        let mut c_l = cols[first_stop];
        factors.push([0.0; 4]);
        biases.push(c_l);
        t_values.push(0.0);
        for i in first_stop..last_stop {
            let t_r = pos[i + 1];
            let c_r = cols[i + 1];
            if t_l < t_r {
                let f = std::array::from_fn(|c| (c_r[c] - c_l[c]) / (t_r - t_l));
                factors.push(f);
                biases.push(std::array::from_fn(|c| c_l[c] - f[c] * t_l));
                t_values.push(t_l.clamp(0.0, 1.0));
            }
            t_l = t_r;
            c_l = c_r;
        }
        factors.push([0.0; 4]);
        biases.push(c_l);
        t_values.push(t_l.clamp(0.0, 1.0));

        let monotonic_t = t_values.windows(2).all(|w| w[0] <= w[1]);
        Some(Self {
            m: [m_ts.sx, m_ts.ky, m_ts.kx, m_ts.sy, m_ts.tx, m_ts.ty],
            factors,
            biases,
            t_values,
            monotonic_t,
        })
    }

    fn sample_bytes(&self, x: f64, y: f64) -> [u8; 4] {
        let (xf, yf) = (x as f32, y as f32);
        let t = mad32(xf, self.m[0], mad32(yf, self.m[2], self.m[4]));
        let mut idx = 0usize;
        for i in 1..self.t_values.len() {
            if t >= self.t_values[i] {
                idx += 1;
            }
        }
        self.color_at(t, idx)
    }

    #[inline]
    fn color_at(&self, t: f32, idx: usize) -> [u8; 4] {
        let f = self.factors[idx];
        let b = self.biases[idx];
        let mut out = [0u8; 4];
        for c in 0..3 {
            let v = mad32(t, f[c], b[c]).max(0.0).min(1.0) * 255.0 + 0.5;
            out[c] = (v as u32).min(255) as u8;
        }
        let va = mad32(t, f[3], b[3]) * 255.0 + 0.5;
        out[3] = (va as u32).min(255) as u8;
        out
    }

    /// True when successive `t_values` never decrease, so a
    /// segment cursor moved up or down along a row lands on the
    /// same segment as a full scan.
    pub fn t_values_monotonic(&self) -> bool {
        self.monotonic_t
    }

    /// Row term of the sample matrix at row coordinate `yf`,
    /// computed once per row. `sample_bytes_row` feeds it to
    /// the same outer multiply-add `sample_bytes` computes per
    /// pixel, so the parameter values are identical.
    pub fn row_term(&self, yf: f32) -> f32 {
        mad32(yf, self.m[2], self.m[4])
    }

    /// Sample at device x coordinate `xf` with the row term
    /// from `row_term`. The caller keeps `idx` across the row
    /// and passes 0 for the first pixel. Only valid when
    /// `t_values_monotonic` holds.
    #[inline]
    pub fn sample_bytes_row(&self, xf: f32, yterm: f32, idx: &mut usize) -> [u8; 4] {
        let t = mad32(xf, self.m[0], yterm);
        while *idx + 1 < self.t_values.len() && t >= self.t_values[*idx + 1] {
            *idx += 1;
        }
        while *idx > 0 && t < self.t_values[*idx] {
            *idx -= 1;
        }
        self.color_at(t, *idx)
    }
}

/// A fill or stroke paint, sampled in device space.
pub enum Paint {
    Solid([u8; 4]),
    Linear {
        stops: Vec<Stop>,
        spread: Spread,
        linear_rgb: bool,
        /// Maps device points into gradient space.
        inv: Affine,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        /// Low-precision gradient data for pad spreads.
        lowp: Option<LowpLinear>,
    },
    Radial {
        stops: Vec<Stop>,
        spread: Spread,
        linear_rgb: bool,
        inv: Affine,
        cx: f64,
        cy: f64,
        r: f64,
        fx: f64,
        fy: f64,
        fr: f64,
    },
    Pattern {
        tile: Tile,
        inv: Affine,
        opacity: f64,
        sampling: Sampling,
    },
    Image {
        tile: Tile,
        inv: Affine,
        sampling: Sampling,
    },
}

/// Span sampling data for a pad concentric radial gradient.
/// See `Paint::concentric_radial`.
pub struct ConcentricRadial<'a> {
    pub stops: &'a [Stop],
    pub inv: Affine,
    pub fx: f64,
    pub fy: f64,
    pub fr: f64,
    pub dr: f64,
}

impl Paint {
    /// Longest interior span emitted for one quad on the batch
    /// path. Solid paint spans whole runs. Pattern and image
    /// paint take the sampled fill path instead (see
    /// `is_sampled`); the batch fallback keeps one pixel per
    /// quad with a flat colour.
    pub fn chunk(&self) -> usize {
        match self {
            Paint::Solid(_) => usize::MAX,
            Paint::Linear { .. } => 1,
            Paint::Radial { .. } => 1,
            Paint::Pattern { .. } | Paint::Image { .. } => 1,
        }
    }

    pub fn center_flat(&self) -> bool {
        // Gradient and sampled paints are sampled at the pixel
        // centre for one-pixel quads, matching per-pixel shader
        // evaluation.
        matches!(
            self,
            Paint::Pattern { .. }
                | Paint::Image { .. }
                | Paint::Radial { .. }
                | Paint::Linear { .. }
        )
    }

    /// True for paints whose colour is a sampled texel. These fills
    /// are drawn by sampling the paint at each covered pixel centre
    /// and blending into the target (see `raster::fill_polygons_sampled`),
    /// so their cost and memory stay independent of the filled area.
    pub fn is_sampled(&self) -> bool {
        matches!(self, Paint::Pattern { .. } | Paint::Image { .. })
    }

    /// Float x positions inside `[x0, x1)` at row `y` where a
    /// gradient changes segment (a stop position or a spread
    /// cycle boundary), for linear and radial gradients. Empty
    /// for other paints. Splitting spans there keeps hard stops
    /// and repeat discontinuities sharp.
    pub fn split_xs(&self, y: i32, x0: i32, x1: i32) -> Vec<f64> {
        if x1 <= x0 {
            return Vec::new();
        }
        let yc = f64::from(y) + 0.5;
        let mut out: Vec<f64> = Vec::new();
        match self {
            Paint::Linear {
                stops,
                spread,
                inv,
                x1: gx1,
                y1: gy1,
                x2: gx2,
                y2: gy2,
                ..
            } => {
                let (ax, ay) = (gx2 - gx1, gy2 - gy1);
                let denom = ax * ax + ay * ay;
                if denom == 0.0 {
                    return Vec::new();
                }
                let t_at = |x: f64| {
                    let (gx, gy) = inv.apply(x, yc);
                    ((gx - gx1) * ax + (gy - gy1) * ay) / denom
                };
                let (t0, t1) = (t_at(f64::from(x0)), t_at(f64::from(x1)));
                if t0 == t1 || !t0.is_finite() || !t1.is_finite() {
                    return Vec::new();
                }
                let (tmin, tmax) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
                for tc in ramp_candidates(stops, *spread, tmin, tmax) {
                    if tc <= tmin + 1e-9 || tc >= tmax - 1e-9 {
                        continue;
                    }
                    let x = f64::from(x0) + (tc - t0) * f64::from(x1 - x0) / (t1 - t0);
                    if x > f64::from(x0) && x < f64::from(x1) {
                        out.push(x);
                    }
                }
            }
            Paint::Radial {
                stops,
                spread,
                inv,
                cx,
                cy,
                r,
                fx,
                fy,
                fr,
                ..
            } => {
                // Gradient-space point as a linear function of
                // device x at this row: G(x) = (a*x + p, b*x + q).
                let (a, b) = (inv.a, inv.b);
                let (p, q) = (inv.c * yc + inv.e, inv.d * yc + inv.f);
                let qa = a * a + b * b;
                if qa == 0.0 {
                    return Vec::new();
                }
                let t_at =
                    |x: f64| radial_t_value(*cx, *cy, *r, *fx, *fy, *fr, a * x + p, b * x + q);
                let mut tmin = f64::INFINITY;
                let mut tmax = f64::NEG_INFINITY;
                for i in 0..=16 {
                    let x = f64::from(x0) + f64::from(x1 - x0) * f64::from(i) / 16.0;
                    let t = t_at(x);
                    if t.is_finite() {
                        tmin = tmin.min(t);
                        tmax = tmax.max(t);
                    }
                }
                if !tmin.is_finite() || tmax - tmin > 512.0 {
                    return Vec::new();
                }
                let (ddx, ddy) = (cx - fx, cy - fy);
                let dr = r - fr;
                for tc in ramp_candidates(stops, *spread, tmin - 1.0, tmax + 1.0) {
                    let ccx = fx + tc * ddx;
                    let ccy = fy + tc * ddy;
                    let rr = fr + tc * dr;
                    if rr < 0.0 {
                        continue;
                    }
                    // |G(x) - C(tc)|^2 = R(tc)^2, quadratic in x.
                    let qb = 2.0 * (a * (p - ccx) + b * (q - ccy));
                    let qc = (p - ccx) * (p - ccx) + (q - ccy) * (q - ccy) - rr * rr;
                    let disc = qb * qb - 4.0 * qa * qc;
                    if disc < 0.0 {
                        continue;
                    }
                    let sq = disc.sqrt();
                    for root in [(-qb - sq) / (2.0 * qa), (-qb + sq) / (2.0 * qa)] {
                        if root > f64::from(x0) && root < f64::from(x1) {
                            out.push(root);
                        }
                    }
                }
            }
            _ => return Vec::new(),
        }
        out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        out
    }

    pub fn sample_device(&self, x: f64, y: f64) -> [u8; 4] {
        match self {
            Paint::Solid(c) => *c,
            Paint::Linear {
                stops,
                spread,
                linear_rgb,
                inv,
                x1,
                y1,
                x2,
                y2,
                lowp: _,
            } => {
                let (gx, gy) = inv.apply(x, y);
                let (ax, ay) = (x2 - x1, y2 - y1);
                let denom = ax * ax + ay * ay;
                if denom == 0.0 {
                    return stops.last().map_or([0; 4], |s| {
                        std::array::from_fn(|i| s.color[i].round().clamp(0.0, 255.0) as u8)
                    });
                }
                let t = ((gx - x1) * ax + (gy - y1) * ay) / denom;
                ramp(stops, t, *spread, *linear_rgb)
            }
            Paint::Radial {
                stops,
                spread,
                linear_rgb,
                inv,
                cx,
                cy,
                r,
                fx,
                fy,
                fr,
            } => {
                let (px, py) = inv.apply(x, y);
                let t = radial_t_value(*cx, *cy, *r, *fx, *fy, *fr, px, py);
                ramp(stops, t, *spread, *linear_rgb)
            }
            Paint::Pattern {
                tile,
                inv,
                opacity,
                sampling,
            } => {
                let (u, v) = apply_shader_inv(inv, x, y);
                let mut c = sample_tile(tile, u, v, true, *sampling);
                for channel in &mut c {
                    *channel *= *opacity as f32;
                }
                unpremultiply(to_premult255(c))
            }
            Paint::Image {
                tile,
                inv,
                sampling,
            } => {
                let (u, v) = apply_shader_inv(inv, x, y);
                unpremultiply(to_premult255(sample_tile(tile, u, v, false, *sampling)))
            }
        }
    }

    /// Straight float sample in 0..255 units, unrounded. Used
    /// for the low-precision gradient path.
    pub fn sample_straight_float(&self, x: f64, y: f64) -> [f64; 4] {
        match self {
            Paint::Linear {
                stops,
                spread,
                linear_rgb,
                inv,
                x1,
                y1,
                x2,
                y2,
                lowp: _,
            } => {
                let (gx, gy) = inv.apply(x, y);
                let (ax, ay) = (x2 - x1, y2 - y1);
                let denom = ax * ax + ay * ay;
                if denom == 0.0 {
                    return stops.last().map_or([0.0; 4], |s| {
                        [s.color[0], s.color[1], s.color[2], s.color[3]]
                    });
                }
                let t = ((gx - x1) * ax + (gy - y1) * ay) / denom;
                ramp_float(stops, t, *spread, *linear_rgb)
            }
            Paint::Radial {
                stops,
                spread,
                linear_rgb,
                inv,
                cx,
                cy,
                r,
                fx,
                fy,
                fr,
            } => {
                let (px, py) = inv.apply(x, y);
                let t = radial_t_value(*cx, *cy, *r, *fx, *fy, *fr, px, py);
                ramp_float(stops, t, *spread, *linear_rgb)
            }
            _ => std::array::from_fn(|i| f64::from(unpremultiply(self.sample_premult(x, y))[i])),
        }
    }

    /// Premultiplied f32 sample in 0..1 units for pattern and
    /// image paints, as the old backend shader pipeline
    /// produced before blending.
    pub fn sample_premult32(&self, x: f64, y: f64) -> Option<[f32; 4]> {
        match self {
            Paint::Pattern {
                tile,
                inv,
                opacity,
                sampling,
            } => {
                let (u, v) = apply_shader_inv(inv, x, y);
                let mut c = sample_tile(tile, u, v, true, *sampling);
                for channel in &mut c {
                    *channel *= *opacity as f32;
                }
                Some(c)
            }
            Paint::Image {
                tile,
                inv,
                sampling,
            } => {
                let (u, v) = apply_shader_inv(inv, x, y);
                Some(sample_tile(tile, u, v, false, *sampling))
            }
            _ => None,
        }
    }

    /// Straight colour bytes from the low-precision gradient
    /// stage, when this paint carries lowp linear data.
    pub fn sample_lowp_bytes(&self, x: f64, y: f64) -> Option<[u8; 4]> {
        match self {
            Paint::Linear {
                lowp: Some(lowp), ..
            } => Some(lowp.sample_bytes(x, y)),
            _ => None,
        }
    }

    /// True when the old backend would take its low-precision
    /// pipeline for this gradient: a pad-spread linear gradient,
    /// or a pad-spread concentric radial gradient. Other
    /// gradients and sampled paints take the float pipeline
    /// there.
    pub fn is_lowp_gradient(&self) -> bool {
        match self {
            Paint::Linear { spread, .. } => *spread == Spread::Pad,
            Paint::Radial {
                spread,
                cx,
                cy,
                fx,
                fy,
                fr,
                ..
            } => *spread == Spread::Pad && *fr == 0.0 && fx == cx && fy == cy,
            _ => false,
        }
    }

    /// Data for the span path of a pad concentric radial
    /// gradient without linearRGB interpolation. The condition
    /// and the parameter formula match the concentric branch
    /// of `radial_t_value`, so span samples match `ramp` over
    /// that branch exactly. Returns `None` for every other
    /// radial paint.
    pub fn concentric_radial(&self) -> Option<ConcentricRadial<'_>> {
        let Paint::Radial {
            stops,
            spread: Spread::Pad,
            linear_rgb: false,
            inv,
            cx,
            cy,
            r,
            fx,
            fy,
            fr,
        } = self
        else {
            return None;
        };
        let (dx, dy) = (cx - fx, cy - fy);
        if dx * dx + dy * dy >= 1e-12 {
            return None;
        }
        let dr = r - fr;
        if dr.abs() < 1e-12 {
            return None;
        }
        Some(ConcentricRadial {
            stops,
            inv: *inv,
            fx: *fx,
            fy: *fy,
            fr: *fr,
            dr,
        })
    }

    /// True when every gradient stop is opaque.
    pub fn is_opaque_gradient(&self) -> bool {
        match self {
            Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => {
                stops.iter().all(|s| s.color[3] == 255.0)
            }
            _ => false,
        }
    }

    /// Sample the paint in premultiplied float space, channels in
    /// 0..255 units, with no byte rounding. This matches the old
    /// backend pipeline, which interpolated and blended in float
    /// and rounded once on store.
    pub fn sample_premult(&self, x: f64, y: f64) -> [f64; 4] {
        match self {
            Paint::Solid(c) => {
                let a = f64::from(c[3]) / 255.0;
                [
                    f64::from(c[0]) * a,
                    f64::from(c[1]) * a,
                    f64::from(c[2]) * a,
                    f64::from(c[3]),
                ]
            }
            Paint::Linear {
                stops,
                spread,
                linear_rgb,
                inv,
                x1,
                y1,
                x2,
                y2,
                lowp: _,
            } => {
                let (gx, gy) = inv.apply(x, y);
                let (ax, ay) = (x2 - x1, y2 - y1);
                let denom = ax * ax + ay * ay;
                if denom == 0.0 {
                    let c = stops.last().map_or([0.0; 4], |s| {
                        [s.color[0], s.color[1], s.color[2], s.color[3]]
                    });
                    let a = c[3] / 255.0;
                    return [c[0] * a, c[1] * a, c[2] * a, c[3]];
                }
                let t = ((gx - x1) * ax + (gy - y1) * ay) / denom;
                let c = ramp_float(stops, t, *spread, *linear_rgb);
                let a = c[3] / 255.0;
                [c[0] * a, c[1] * a, c[2] * a, c[3]]
            }
            Paint::Radial {
                stops,
                spread,
                linear_rgb,
                inv,
                cx,
                cy,
                r,
                fx,
                fy,
                fr,
            } => {
                let (px, py) = inv.apply(x, y);
                let t = radial_t_value(*cx, *cy, *r, *fx, *fy, *fr, px, py);
                let c = ramp_float(stops, t, *spread, *linear_rgb);
                let a = c[3] / 255.0;
                [c[0] * a, c[1] * a, c[2] * a, c[3]]
            }
            Paint::Pattern { .. } | Paint::Image { .. } => {
                to_premult255(self.sample_premult32(x, y).unwrap_or([0.0; 4]))
            }
        }
    }
}

fn sample_tile(tile: &Tile, x: f32, y: f32, wrap: bool, sampling: Sampling) -> [f32; 4] {
    if tile.width == 0 || tile.height == 0 || !x.is_finite() || !y.is_finite() {
        return [0.0; 4];
    }
    match sampling {
        Sampling::Nearest => tile.sample_nearest(x, y, wrap),
        Sampling::Bilinear => tile.sample_bilinear(x, y, wrap),
        Sampling::Bicubic => tile.sample_bicubic(x, y, wrap),
    }
}

fn to_premult255(c: [f32; 4]) -> [f64; 4] {
    std::array::from_fn(|i| f64::from(c[i]) * 255.0)
}

/// True when the linear part of `inv` is the identity, meaning
/// device pixels map to source pixels by translation only. The
/// old backend forced nearest filtering in that case, checking
/// the f32 inverse transform for exact identity of the linear
/// part. The f64 inverse here can land a rounding step away
/// from exact 1.0 or 0.0, so compare after casting to f32.
pub fn is_translation_only(inv: Affine) -> bool {
    inv.a as f32 == 1.0 && inv.d as f32 == 1.0 && inv.b as f32 == 0.0 && inv.c as f32 == 0.0
}

/// Adapter so emission goes through the risco generic paint trait.
pub struct RiscoPaint<'a>(pub &'a Paint);

impl risco::Paint for RiscoPaint<'_> {
    fn sample(&self, point: risco::Point) -> risco::Color {
        self.0.sample_device(f64::from(point.x), f64::from(point.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops() -> Vec<Stop> {
        vec![
            Stop {
                offset: 0.0,
                color: [255.0, 0.0, 0.0, 255.0],
            },
            Stop {
                offset: 1.0,
                color: [0.0, 0.0, 255.0, 255.0],
            },
        ]
    }

    #[test]
    fn linear_ramp_and_spread() {
        let p = Paint::Linear {
            stops: stops(),
            spread: Spread::Pad,
            linear_rgb: false,
            inv: Affine::IDENTITY,
            x1: 0.0,
            y1: 0.0,
            x2: 10.0,
            y2: 0.0,
            lowp: None,
        };
        assert_eq!(p.sample_device(0.0, 5.0), [255, 0, 0, 255]);
        assert_eq!(p.sample_device(10.0, 5.0), [0, 0, 255, 255]);
        assert_eq!(p.sample_device(5.0, 5.0), [128, 0, 128, 255]);
        assert_eq!(p.sample_device(-3.0, 0.0), [255, 0, 0, 255]);
    }

    #[test]
    fn radial_concentric() {
        let p = Paint::Radial {
            stops: stops(),
            spread: Spread::Pad,
            linear_rgb: false,
            inv: Affine::IDENTITY,
            cx: 0.0,
            cy: 0.0,
            r: 10.0,
            fx: 0.0,
            fy: 0.0,
            fr: 0.0,
        };
        assert_eq!(p.sample_device(0.0, 0.0), [255, 0, 0, 255]);
        assert_eq!(p.sample_device(10.0, 0.0), [0, 0, 255, 255]);
        assert_eq!(p.sample_device(5.0, 0.0), [128, 0, 128, 255]);
    }

    #[test]
    fn repeat_spread_wraps() {
        assert!((Spread::Repeat.apply(1.25) - 0.25).abs() < 1e-9);
        assert!((Spread::Reflect.apply(1.25) - 0.75).abs() < 1e-9);
        assert!((Spread::Reflect.apply(2.25) - 0.25).abs() < 1e-9);
    }

    #[test]
    fn linear_split_xs_repeat_cycles() {
        // Device x in [30, 270] maps to gradient x in [0, 1] with
        // the gradient vector from 0.4 to 0.6, so t runs -2..3.
        let p = Paint::Linear {
            stops: stops(),
            spread: Spread::Repeat,
            linear_rgb: false,
            inv: Affine {
                a: 1.0 / 240.0,
                b: 0.0,
                c: 0.0,
                d: 1.0 / 240.0,
                e: -0.125,
                f: -0.125,
            },
            x1: 0.4,
            y1: 0.0,
            x2: 0.6,
            y2: 0.0,
            lowp: None,
        };
        let splits = p.split_xs(150, 30, 270);
        let expect = [78.0, 126.0, 174.0, 222.0];
        assert_eq!(splits.len(), expect.len(), "splits {splits:?}");
        for (got, want) in splits.iter().zip(expect.iter()) {
            assert!((got - want).abs() < 1e-6, "got {got}, want {want}");
        }
        // Just inside the right edge of the cycle ending at 174
        // the colour is near black, just past it near white.
        let inside = p.sample_device(173.999, 150.5);
        let outside = p.sample_device(174.001, 150.5);
        assert!(inside[0] < 10, "inside {inside:?}");
        assert!(outside[0] > 245, "outside {outside:?}");
    }
}
