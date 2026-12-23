// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::flatten::Subpath;
use crate::paint::{Paint, RiscoPaint, ramp_float_pad};
use risco::Paint as _;

#[derive(Clone, Copy)]
struct Edge {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    ymin: f64,
    ymax: f64,
    delta: i32,
}

impl Edge {
    fn x_at(&self, y: f64) -> f64 {
        let t = ((y - self.y0) / (self.y1 - self.y0)).clamp(0.0, 1.0);
        self.x0 + t * (self.x1 - self.x0)
    }
}

fn overlap(xa: f64, xb: f64, px: f64) -> f64 {
    let (lo, hi) = if xa <= xb { (xa, xb) } else { (xb, xa) };
    (hi.min(px + 1.0) - lo.max(px)).max(0.0)
}

fn vertex(
    paint: &Paint,
    x: f32,
    y: f32,
    sx: f32,
    sy: f32,
    alpha_scale: f64,
    flat: Option<risco::Color>,
) -> risco::Vertex {
    // The paint is sampled at (sx, sy), a hair inside the quad,
    // so a vertex exactly on a hard stop or a spread cycle
    // boundary takes the colour from inside this quad instead of
    // from the far side of the discontinuity.
    let mut color = match flat {
        Some(c) => c,
        None => RiscoPaint(paint).sample(risco::Point { x: sx, y: sy }),
    };
    if alpha_scale < 1.0 {
        color[3] = (f64::from(color[3]) * alpha_scale)
            .round()
            .clamp(0.0, 255.0) as u8;
    }
    risco::Vertex::new([x, y, 0.0], color)
}

/// Emit one axis-aligned quad in pixel coordinates.
fn emit_quad(
    batch: &mut risco::Batch,
    paint: &Paint,
    x0: i32,
    x1: i32,
    y: i32,
    alpha_scale: f64,
    force_flat: bool,
) {
    let (fx0, fx1, fy0, fy1) = (x0 as f32, x1 as f32, y as f32, (y + 1) as f32);
    let flat = if (paint.center_flat() || force_flat) && x1 - x0 == 1 {
        Some(RiscoPaint(paint).sample(risco::Point {
            x: (x0 as f32 + 0.5),
            y: (y as f32 + 0.5),
        }))
    } else {
        None
    };
    let e = 0.001f32;
    let a = vertex(paint, fx0, fy0, fx0 + e, fy0 + e, alpha_scale, flat);
    let b = vertex(paint, fx1, fy0, fx1 - e, fy0 + e, alpha_scale, flat);
    let c = vertex(paint, fx1, fy1, fx1 - e, fy1 - e, alpha_scale, flat);
    let d = vertex(paint, fx0, fy1, fx0 + e, fy1 - e, alpha_scale, flat);
    let _ = batch.quad([a, b, c, d]);
}

fn emit_span(batch: &mut risco::Batch, paint: &Paint, x0: i32, x1: i32, y: i32) {
    let chunk = paint.chunk().max(1);
    // Float boundaries become pixel splits. A boundary within
    // 0.01px of an integer counts as being on that integer.
    // Otherwise the split goes to the next pixel boundary and
    // the pixel containing the boundary is emitted flat, sampled
    // at its centre, so the discontinuity stays inside it.
    let mut splits: Vec<(i32, Option<i32>)> = Vec::new();
    for xf in paint.split_xs(y, x0, x1) {
        let rounded = xf.round();
        let (px, bp) = if (xf - rounded).abs() < 0.01 {
            (rounded as i32, None)
        } else {
            (xf.ceil() as i32, Some(xf.floor() as i32))
        };
        if px > x0 && px < x1 {
            splits.push((px, bp));
        }
    }
    splits.sort_unstable();
    splits.dedup_by(|a, b| {
        if a.0 == b.0 {
            if b.1.is_none() && a.1.is_some() {
                b.1 = a.1;
            }
            true
        } else {
            false
        }
    });

    let mut seg_start = x0;
    for &(split, boundary_pixel) in splits.iter().chain(std::iter::once(&(x1, None))) {
        let limit = boundary_pixel.unwrap_or(split);
        let mut x = seg_start;
        while x < limit {
            let remaining = (limit - x) as usize;
            let end = if chunk >= remaining {
                limit
            } else {
                x.saturating_add(chunk.min(remaining) as i32)
            };
            emit_quad(batch, paint, x, end, y, 1.0, false);
            x = end;
        }
        if let Some(bp) = boundary_pixel {
            if bp >= seg_start && bp < split {
                emit_quad(batch, paint, bp, bp + 1, y, 1.0, true);
            }
        }
        seg_start = split;
    }
}

/// Destination for covered pixels from the coverage sweep.
///
/// `span` covers a run of fully covered pixels in one row.
/// `pixel` covers one partially covered pixel, with `coverage`
/// in `(0, 1)`.
trait FillSink {
    fn span(&mut self, x0: i32, x1: i32, y: i32);
    fn pixel(&mut self, x: i32, y: i32, coverage: f64);
}

/// Fill sink that emits quads into a risco batch. Vertex colours
/// carry the paint, so this suits paints that are flat or affine
/// over a quad (solid colours and gradients).
struct BatchSink<'a> {
    batch: &'a mut risco::Batch,
    paint: &'a Paint,
}

impl FillSink for BatchSink<'_> {
    fn span(&mut self, x0: i32, x1: i32, y: i32) {
        emit_span(self.batch, self.paint, x0, x1, y);
    }

    fn pixel(&mut self, x: i32, y: i32, coverage: f64) {
        emit_quad(self.batch, self.paint, x, x + 1, y, coverage, false);
    }
}

/// Blend one premultiplied float sample (0..255 units) over a
/// premultiplied destination pixel, source-over, with the
/// sample scaled by coverage. Rounding happens once, on store,
/// as in the old backend pipeline.
fn blend_sampled(dst: &mut [u8], sample: [f64; 4], coverage: f64) {
    let sa = sample[3] * coverage;
    if sa <= 0.0 {
        return;
    }
    let rest = 1.0 - sa / 255.0;
    for c in 0..4 {
        let v = sample[c] * coverage + f64::from(dst[c]) * rest;
        dst[c] = v.round().clamp(0.0, 255.0) as u8;
    }
}

/// Blend one premultiplied f32 sample (0..1 units) over a
/// premultiplied destination pixel, source-over, with coverage
/// scaling in f32 and one rounding on store, as in the old
/// backend pipeline.
fn blend_sampled32(dst: &mut [u8], sample: [f32; 4], coverage: f64) {
    const FACTOR: f32 = 1.0 / 255.0;
    let cov_byte = (coverage * 255.0).round().clamp(0.0, 255.0) as u32;
    if cov_byte == 0 {
        return;
    }
    let cov = cov_byte as f32 * FACTOR;
    let sa = sample[3] * cov;
    let inv_sa = 1.0 - sa;
    for c in 0..4 {
        let s = sample[c] * cov;
        let d = f32::from(dst[c]) * FACTOR;
        let out = crate::paint::mad32(d, inv_sa, s);
        let v = out.max(0.0).min(1.0) * 255.0;
        dst[c] = v.round_ties_even().clamp(0.0, 255.0) as u8;
    }
}

/// Fill sink for sampled paints (patterns and images). Each
/// covered pixel samples the paint at its centre and blends into
/// the premultiplied target bytes directly. No per-pixel geometry
/// is built, so memory stays flat for large fills while tiling,
/// filtering and transforms keep the paint's own sampling rules.
struct SampledSink<'a> {
    paint: &'a Paint,
    data: &'a mut [u8],
    width: u32,
}

impl SampledSink<'_> {
    fn put(&mut self, x: i32, y: i32, coverage: f64) {
        if x < 0 || y < 0 {
            return;
        }
        let idx = (y as usize)
            .checked_mul(self.width as usize)
            .and_then(|row| row.checked_add(x as usize))
            .and_then(|px| px.checked_mul(4));
        let Some(idx) = idx else { return };
        if idx + 4 > self.data.len() {
            return;
        }
        let data = &mut self.data[idx..idx + 4];
        if let Some(src32) = self.paint.sample_premult32(x as f64 + 0.5, y as f64 + 0.5) {
            blend_sampled32(data, src32, coverage);
            return;
        }
        let sample = self.paint.sample_premult(x as f64 + 0.5, y as f64 + 0.5);
        blend_sampled(data, sample, coverage);
    }
}

impl FillSink for SampledSink<'_> {
    fn span(&mut self, x0: i32, x1: i32, y: i32) {
        for x in x0..x1 {
            self.put(x, y, 1.0);
        }
    }

    fn pixel(&mut self, x: i32, y: i32, coverage: f64) {
        self.put(x, y, coverage);
    }
}

/// Low-precision pipeline arithmetic, matching the old
/// backend's u16 stages: gradient colours round to bytes, then
/// premultiply, coverage scaling and source-over all use
/// div255(v) = (v + 255) >> 8 on u16 products.
fn div255(v: u32) -> u32 {
    (v + 255) >> 8
}

struct LowpSink<'a> {
    paint: &'a Paint,
    data: &'a mut [u8],
    width: u32,
    opaque: bool,
}

#[inline]
fn lowp_straight(paint: &Paint, x: i32, y: i32) -> [u32; 4] {
    match paint.sample_lowp_bytes(x as f64 + 0.5, y as f64 + 0.5) {
        Some(b) => b.map(u32::from),
        None => {
            let c = paint.sample_straight_float(x as f64 + 0.5, y as f64 + 0.5);
            std::array::from_fn(|i| c[i].round().clamp(0.0, 255.0) as u32)
        }
    }
}

impl LowpSink<'_> {
    fn put(&mut self, x: i32, y: i32, coverage_byte: u32) {
        if x < 0 || y < 0 {
            return;
        }
        let idx = (y as usize)
            .checked_mul(self.width as usize)
            .and_then(|row| row.checked_add(x as usize))
            .and_then(|px| px.checked_mul(4));
        let Some(idx) = idx else { return };
        if idx + 4 > self.data.len() {
            return;
        }
        let straight: [u32; 4] = lowp_straight(self.paint, x, y);
        let cov = coverage_byte.min(255);
        let data = &mut self.data[idx..idx + 4];
        if self.opaque {
            // Opaque gradients take the lerp coverage path in
            // the old backend: div255(dst * inv(cov) + src * cov).
            let rest = 255 - cov;
            for channel in 0..3 {
                let out = div255(u32::from(data[channel]) * rest + straight[channel] * cov);
                data[channel] = out.min(255) as u8;
            }
            let out_a = div255(u32::from(data[3]) * rest + 255 * cov);
            data[3] = out_a.min(255) as u8;
            return;
        }
        let ab = straight[3];
        let sa = div255(ab * cov);
        let rest = 255 - sa;
        for channel in 0..3 {
            let p = div255(div255(straight[channel] * ab) * cov);
            let out = p + div255(u32::from(data[channel]) * rest);
            data[channel] = out.min(255) as u8;
        }
        let out_a = sa + div255(u32::from(data[3]) * rest);
        data[3] = out_a.min(255) as u8;
    }
}

/// Blend one full-coverage lowp sample over a pixel. This is
/// the coverage-255 case of the arithmetic in `LowpSink::put`:
/// `div255(v * 255)` is `v` for every byte `v`, so the opaque
/// case copies the straight bytes and the premultiplied case
/// drops the coverage multiplies.
#[inline]
fn blend_lowp_full(dst: &mut [u8], straight: [u32; 4], opaque: bool) {
    if opaque {
        dst[0] = straight[0] as u8;
        dst[1] = straight[1] as u8;
        dst[2] = straight[2] as u8;
        dst[3] = 255;
        return;
    }
    let ab = straight[3];
    let rest = 255 - ab;
    for channel in 0..3 {
        let p = div255(straight[channel] * ab);
        let out = p + div255(u32::from(dst[channel]) * rest);
        dst[channel] = out.min(255) as u8;
    }
    let out_a = ab + div255(u32::from(dst[3]) * rest);
    dst[3] = out_a.min(255) as u8;
}

impl LowpSink<'_> {
    /// Fill one full-coverage span along a single row slice,
    /// hoisting row constants out of the per-pixel sampling.
    /// Paints without a span form return false without
    /// touching the target, and the caller falls back to
    /// per-pixel `put`.
    fn span_fast(&mut self, x0: i32, x1: i32, y: i32) -> bool {
        enum Fast<'a> {
            Linear(&'a crate::paint::LowpLinear),
            Radial(crate::paint::ConcentricRadial<'a>),
        }
        let paint = self.paint;
        let fast = match paint {
            Paint::Linear {
                lowp: Some(lowp), ..
            } if lowp.t_values_monotonic() => Fast::Linear(lowp),
            _ => match paint.concentric_radial() {
                Some(radial) => Fast::Radial(radial),
                None => return false,
            },
        };
        let width = self.width as usize;
        if y < 0 || x0 < 0 || x1 < x0 || x1 as usize > width {
            return false;
        }
        let row_start = ((y as usize) * width + x0 as usize) * 4;
        let row_end = row_start + ((x1 - x0) as usize) * 4;
        let Some(row) = self.data.get_mut(row_start..row_end) else {
            return false;
        };
        let opaque = self.opaque;
        match fast {
            Fast::Linear(lowp) => {
                let yf = (y as f64 + 0.5) as f32;
                let yterm = lowp.row_term(yf);
                let mut idx = 0usize;
                for (dst, x) in row.chunks_exact_mut(4).zip(x0..x1) {
                    let xf = (x as f64 + 0.5) as f32;
                    let straight = lowp.sample_bytes_row(xf, yterm, &mut idx).map(u32::from);
                    blend_lowp_full(dst, straight, opaque);
                }
            }
            Fast::Radial(radial) => {
                let inv = radial.inv;
                let yf = y as f64 + 0.5;
                let cy = inv.c * yf;
                let dy = inv.d * yf;
                let ey2 = if inv.b == 0.0 {
                    let ey = dy + inv.f - radial.fy;
                    ey * ey
                } else {
                    0.0
                };
                for (dst, x) in row.chunks_exact_mut(4).zip(x0..x1) {
                    let xf = x as f64 + 0.5;
                    let px = inv.a * xf + cy + inv.e;
                    let ex = px - radial.fx;
                    let ss = if inv.b == 0.0 {
                        ex * ex + ey2
                    } else {
                        let py = inv.b * xf + dy + inv.f;
                        let ey = py - radial.fy;
                        ex * ex + ey * ey
                    };
                    let t = (ss.sqrt() - radial.fr) / radial.dr;
                    let c = ramp_float_pad(radial.stops, t);
                    let straight = std::array::from_fn(|i| c[i].round().clamp(0.0, 255.0) as u32);
                    blend_lowp_full(dst, straight, opaque);
                }
            }
        }
        true
    }
}

impl FillSink for LowpSink<'_> {
    fn span(&mut self, x0: i32, x1: i32, y: i32) {
        if self.span_fast(x0, x1, y) {
            return;
        }
        // Paints without a span form keep per-pixel sampling,
        // but fully covered pixels still take the coverage-255
        // reduction in `blend_lowp_full` over one row slice
        // instead of the checked indexing in `put`.
        if x0 < 0 || y < 0 || x1 <= x0 {
            for x in x0..x1 {
                self.put(x, y, 255);
            }
            return;
        }
        let width = self.width as usize;
        let start = (y as usize)
            .checked_mul(width)
            .and_then(|row| row.checked_add(x0 as usize))
            .and_then(|px| px.checked_mul(4));
        let end = (y as usize)
            .checked_mul(width)
            .and_then(|row| row.checked_add(x1 as usize))
            .and_then(|px| px.checked_mul(4));
        let (Some(start), Some(end)) = (start, end) else {
            for x in x0..x1 {
                self.put(x, y, 255);
            }
            return;
        };
        let paint = self.paint;
        let opaque = self.opaque;
        let Some(row) = self.data.get_mut(start..end) else {
            for x in x0..x1 {
                self.put(x, y, 255);
            }
            return;
        };
        for (i, chunk) in row.chunks_exact_mut(4).enumerate() {
            let straight = lowp_straight(paint, x0 + i as i32, y);
            blend_lowp_full(chunk, straight, opaque);
        }
    }

    fn pixel(&mut self, x: i32, y: i32, coverage: f64) {
        let cov = (coverage * 255.0).round().clamp(0.0, 255.0) as u32;
        self.put(x, y, cov);
    }
}

/// Low-precision sink for one solid colour. The premultiplied
/// bytes follow the old backend uniform colour setup:
/// float premultiply of the straight bytes, scaled by 255 and
/// truncated after +0.5.
pub(crate) struct SolidSink<'a> {
    data: &'a mut [u8],
    width: u32,
    premult: [u32; 3],
    alpha: u32,
    opaque: bool,
}

impl SolidSink<'_> {
    #[inline(always)]
    fn put(&mut self, x: i32, y: i32, cov: u32) {
        if x < 0 || y < 0 {
            return;
        }
        let idx = (y as usize)
            .checked_mul(self.width as usize)
            .and_then(|row| row.checked_add(x as usize))
            .and_then(|px| px.checked_mul(4));
        let Some(idx) = idx else { return };
        if idx + 4 > self.data.len() {
            return;
        }
        let cov = cov.min(255);
        let data = &mut self.data[idx..idx + 4];
        if self.opaque {
            let rest = 255 - cov;
            for channel in 0..3 {
                let out = div255(u32::from(data[channel]) * rest + self.premult[channel] * cov);
                data[channel] = out.min(255) as u8;
            }
            let out_a = div255(u32::from(data[3]) * rest + 255 * cov);
            data[3] = out_a.min(255) as u8;
            return;
        }
        let sa = div255(self.alpha * cov);
        let rest = 255 - sa;
        for channel in 0..3 {
            let p = div255(self.premult[channel] * cov);
            let out = p + div255(u32::from(data[channel]) * rest);
            data[channel] = out.min(255) as u8;
        }
        let out_a = sa + div255(u32::from(data[3]) * rest);
        data[3] = out_a.min(255) as u8;
    }
}

impl FillSink for SolidSink<'_> {
    fn span(&mut self, x0: i32, x1: i32, y: i32) {
        // Fully covered pixels, so coverage is 255 throughout
        // and the put constants are span-wide. The reduced forms
        // keep the same integer results as put at coverage 255:
        // opaque pixels become the premultiplied bytes, and
        // translucent pixels keep one div255 per channel.
        if x0 < 0 || y < 0 || x1 <= x0 {
            for x in x0..x1 {
                self.put(x, y, 255);
            }
            return;
        }
        let width = self.width as usize;
        let start = (y as usize)
            .checked_mul(width)
            .and_then(|row| row.checked_add(x0 as usize))
            .and_then(|px| px.checked_mul(4));
        let end = (y as usize)
            .checked_mul(width)
            .and_then(|row| row.checked_add(x1 as usize))
            .and_then(|px| px.checked_mul(4));
        let (Some(start), Some(end)) = (start, end) else {
            for x in x0..x1 {
                self.put(x, y, 255);
            }
            return;
        };
        let Some(row) = self.data.get_mut(start..end) else {
            for x in x0..x1 {
                self.put(x, y, 255);
            }
            return;
        };
        if self.opaque {
            let px = [
                div255(self.premult[0] * 255).min(255) as u8,
                div255(self.premult[1] * 255).min(255) as u8,
                div255(self.premult[2] * 255).min(255) as u8,
                div255(255 * 255).min(255) as u8,
            ];
            for chunk in row.chunks_exact_mut(4) {
                chunk.copy_from_slice(&px);
            }
            return;
        }
        let sa = div255(self.alpha * 255);
        let rest = 255 - sa;
        let p = [
            div255(self.premult[0] * 255),
            div255(self.premult[1] * 255),
            div255(self.premult[2] * 255),
        ];
        for chunk in row.chunks_exact_mut(4) {
            for c in 0..3 {
                let out = p[c] + div255(u32::from(chunk[c]) * rest);
                chunk[c] = out.min(255) as u8;
            }
            let out_a = sa + div255(u32::from(chunk[3]) * rest);
            chunk[3] = out_a.min(255) as u8;
        }
    }

    fn pixel(&mut self, x: i32, y: i32, coverage: f64) {
        let cov = (coverage * 255.0).round().clamp(0.0, 255.0) as u32;
        self.put(x, y, cov);
    }
}

fn premultiply_u8(c: u8, a: u8) -> u32 {
    let premult = (f32::from(c) / 255.0) * (f32::from(a) / 255.0);
    (premult * 255.0 + 0.5) as u32
}

/// Solid premultiplied bytes and alpha for a hairline stroke
/// with coverage `factor`, following the old backend opacity
/// scaling: alpha scales by (255 * (factor * 256 as i32)) >> 8
/// over 255, then premultiply bytes truncate after +0.5.
pub fn solid_hairline_premult(color: [u8; 4], factor: f32) -> ([u32; 3], u32, bool) {
    if factor >= 1.0 {
        return (
            [
                premultiply_u8(color[0], color[3]),
                premultiply_u8(color[1], color[3]),
                premultiply_u8(color[2], color[3]),
            ],
            u32::from(color[3]),
            color[3] == 255,
        );
    }
    let scale = (factor * 256.0) as i32;
    let new_alpha = (255 * scale) >> 8;
    let opacity = new_alpha as f32 / 255.0;
    let a_float = (f32::from(color[3]) / 255.0) * opacity;
    let alpha = ((a_float * 255.0 + 0.5) as u32).min(255);
    let premult =
        std::array::from_fn(|i| (((f32::from(color[i]) / 255.0) * a_float) * 255.0 + 0.5) as u32);
    (premult, alpha, alpha == 255)
}

impl<'a> SolidSink<'a> {
    pub fn new_hairline(
        data: &'a mut [u8],
        width: u32,
        premult: [u32; 3],
        alpha: u32,
        opaque: bool,
    ) -> Self {
        SolidSink {
            data,
            width,
            premult,
            alpha,
            opaque,
        }
    }
}

impl crate::curve_stroke::HairBlitter for SolidSink<'_> {
    fn blit_v(&mut self, x: u32, y: u32, height: u32, alpha: u8) {
        for yy in y..y.saturating_add(height) {
            self.put(x as i32, yy as i32, u32::from(alpha));
        }
    }

    fn blit_anti_h(
        &mut self,
        x: u32,
        y: u32,
        aa: &mut [u8],
        runs: &mut [Option<std::num::NonZeroU16>],
    ) {
        let mut pos = x;
        let mut offset = 0usize;
        let mut i = 0usize;
        while let Some(count) = runs[i] {
            let n = u32::from(count.get());
            let alpha = aa[offset];
            for dx in 0..n {
                self.put((pos + dx) as i32, y as i32, u32::from(alpha));
            }
            pos += n;
            offset += n as usize;
            i += n as usize;
        }
    }

    fn blit_anti_h2(&mut self, x: u32, y: u32, alpha0: u8, alpha1: u8) {
        self.put(x as i32, y as i32, u32::from(alpha0));
        self.put((x + 1) as i32, y as i32, u32::from(alpha1));
    }

    fn blit_anti_v2(&mut self, x: u32, y: u32, alpha0: u8, alpha1: u8) {
        self.put(x as i32, y as i32, u32::from(alpha0));
        self.put(x as i32, (y + 1) as i32, u32::from(alpha1));
    }
}

struct SSeg {
    top: i32,
    bottom: i32,
    slope: i64,
    x_top: i64,
    delta: i32,
}

fn seg_x_sub(seg: &SSeg, sy: i32) -> i32 {
    let x = seg.x_top + seg.slope * i64::from(sy - seg.top);
    ((x + 32768) >> 16) as i32
}

/// 4x4 supersampled scan conversion matching tiny-skia coverage.
fn fill_supersampled<S: FillSink>(
    sink: &mut S,
    polys: &[Subpath],
    rule: usvg::FillRule,
    col0: i32,
    col1: i32,
    row0: i32,
    row1: i32,
) {
    let mut segs: Vec<SSeg> = Vec::new();
    for sub in polys {
        let pts = &sub.points;
        if pts.len() < 2 {
            continue;
        }
        let n = pts.len();
        let seg_count = if sub.closed { n } else { n.saturating_sub(1) };
        for i in 0..seg_count {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
                continue;
            }
            let mut x0 = (a.0 * 256.0) as i32;
            let mut y0 = (a.1 * 256.0) as i32;
            let mut x1 = (b.0 * 256.0) as i32;
            let mut y1 = (b.1 * 256.0) as i32;
            if (x0, y0) == (x1, y1) || y0 == y1 {
                continue;
            }
            let delta = if y1 > y0 { 1 } else { -1 };
            if delta < 0 {
                std::mem::swap(&mut x0, &mut x1);
                std::mem::swap(&mut y0, &mut y1);
            }
            let top = (y0 + 32) >> 6;
            let bottom = (y1 + 32) >> 6;
            if top == bottom {
                continue;
            }
            let slope = (((i64::from(x1 - x0)) << 16) / i64::from(y1 - y0))
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX));
            let dy_adj = i64::from((top << 6) + 32 - y0);
            let x_top_scaled = i64::from(x0) + ((slope * dy_adj) >> 16);
            segs.push(SSeg {
                top,
                bottom,
                slope,
                x_top: x_top_scaled << 10,
                delta,
            });
        }
    }
    if segs.is_empty() {
        return;
    }
    let cols = (col1 - col0) as usize;
    // One pixel row of supersampled alpha. Contributions to a row
    // arrive from its four subrows, which are consecutive, so the
    // row emits and clears before the next row starts.
    let mut alpha = vec![0u8; cols];

    let add_catch = |acc: &mut [u8], idx: usize, v: u8| {
        let tmp = u16::from(acc[idx]) + u16::from(v);
        acc[idx] = if tmp >= 256 { 255 } else { tmp as u8 };
    };

    let mut order: Vec<usize>;
    {
        let min_top = segs.iter().map(|s| s.top).min().unwrap_or(0);
        let max_top = segs.iter().map(|s| s.top).max().unwrap_or(0);
        let range = (i64::from(max_top) - i64::from(min_top) + 1) as usize;
        if range <= 8 * segs.len() + 1024 {
            let mut pos = vec![0u32; range];
            for s in &segs {
                pos[(i64::from(s.top) - i64::from(min_top)) as usize] += 1;
            }
            let mut sum = 0u32;
            for count in &mut pos {
                let n = *count;
                *count = sum;
                sum += n;
            }
            order = vec![0usize; segs.len()];
            for (idx, s) in segs.iter().enumerate() {
                let bucket = (i64::from(s.top) - i64::from(min_top)) as usize;
                order[pos[bucket] as usize] = idx;
                pos[bucket] += 1;
            }
        } else {
            order = (0..segs.len()).collect();
            order.sort_by_key(|&i| segs[i].top);
        }
    }
    let sy0 = row0 * 4;
    let sy1 = row1 * 4;
    // Active edges stay sorted by (x, activation order). The
    // activation index breaks equal-x ties in the same order the
    // per-subrow stable sort used, so span pairing is unchanged.
    // Edge x values advance by their slope each subrow, so the
    // list only needs an insertion pass after each advance.
    let mut active: Vec<(i64, i32, usize, usize)> = Vec::new();
    let mut next = 0usize;
    let mut prev_sy = sy0;
    for sy in sy0..sy1 {
        if sy > prev_sy {
            let d = i64::from(sy - prev_sy);
            for entry in &mut active {
                entry.0 += segs[entry.2].slope * d;
            }
            prev_sy = sy;
            for i in 1..active.len() {
                let mut j = i;
                while j > 0 && (active[j - 1].0, active[j - 1].3) > (active[j].0, active[j].3) {
                    active.swap(j - 1, j);
                    j -= 1;
                }
            }
        }
        while next < order.len() && segs[order[next]].top <= sy {
            let si = order[next];
            let seg = &segs[si];
            let x = seg.x_top + seg.slope * i64::from(sy - seg.top);
            let seq = next;
            next += 1;
            let pos = active.partition_point(|a| (a.0, a.3) < (x, seq));
            active.insert(pos, (x, seg.delta, si, seq));
        }
        active.retain(|a| segs[a.2].bottom > sy);
        if !active.is_empty() {
            let s = sy % 4;
            let max_value: u8 = (64 - ((s + 1) >> 2)) as u8;
            let mut span = |li: usize, ri: usize| {
                let xl = seg_x_sub(&segs[li], sy).max(col0 * 4);
                let xr = seg_x_sub(&segs[ri], sy).min(col1 * 4);
                if xr <= xl {
                    return;
                }
                let fb = xl & 3;
                let fe = xr & 3;
                let n = (xr >> 2) - (xl >> 2) - 1;
                if n < 0 {
                    let v = ((fe - fb) << 4) as u8;
                    add_catch(&mut alpha, ((xl >> 2) - col0) as usize, v);
                } else {
                    let mut first = xl >> 2;
                    let mut count = n;
                    if fb != 0 {
                        let v = ((4 - fb) << 4) as u8;
                        add_catch(&mut alpha, ((xl >> 2) - col0) as usize, v);
                        first += 1;
                    } else {
                        count += 1;
                    }
                    let istart = (first - col0) as usize;
                    let iend = istart + count as usize;
                    for a in &mut alpha[istart..iend] {
                        *a = a.saturating_add(max_value);
                    }
                    if fe != 0 {
                        let idx = ((xr >> 2) - col0) as usize;
                        alpha[idx] = alpha[idx].saturating_add((fe << 4) as u8);
                    }
                }
            };
            match rule {
                usvg::FillRule::NonZero => {
                    let mut winding: i32 = 0;
                    let mut start: Option<usize> = None;
                    for &(_, delta, ei, _) in &active {
                        let before = winding;
                        winding += delta;
                        if before == 0 && winding != 0 {
                            start = Some(ei);
                        } else if before != 0 && winding == 0 {
                            if let Some(s) = start.take() {
                                span(s, ei);
                            }
                        }
                    }
                }
                usvg::FillRule::EvenOdd => {
                    for pair in active.chunks_exact(2) {
                        span(pair[0].2, pair[1].2);
                    }
                }
            }
        }
        if sy % 4 == 3 {
            let row = sy / 4;
            let mut x = col0;
            let mut i = 0usize;
            while x < col1 {
                let a = alpha[i];
                if a == 0 {
                    x += 1;
                    i += 1;
                    continue;
                }
                if a < 255 {
                    sink.pixel(x, row, f64::from(a) / 255.0);
                    x += 1;
                    i += 1;
                    continue;
                }
                let run_start = x;
                while x < col1 && alpha[i] >= 255 {
                    x += 1;
                    i += 1;
                }
                sink.span(run_start, x, row);
            }
            alpha.fill(0);
        }
    }
}

/// Non-antialiased scan conversion matching the old backend
/// walk: edges quantized to 1/64 pixel, walked per pixel row
/// at row centres with FDot16 slopes, span ends rounded to
/// the nearest pixel.
fn fill_center<S: FillSink>(
    sink: &mut S,
    polys: &[Subpath],
    rule: usvg::FillRule,
    col0: i32,
    col1: i32,
    row0: i32,
    row1: i32,
) {
    struct CSeg {
        top: i32,
        bottom: i32,
        slope: i64,
        x_top: i64,
        delta: i32,
    }
    let mut segs: Vec<CSeg> = Vec::new();
    for sub in polys {
        let pts = &sub.points;
        if pts.len() < 2 {
            continue;
        }
        let n = pts.len();
        let seg_count = if sub.closed { n } else { n.saturating_sub(1) };
        for i in 0..seg_count {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
                continue;
            }
            let mut x0 = (a.0 * 64.0) as i32;
            let mut y0 = (a.1 * 64.0) as i32;
            let mut x1 = (b.0 * 64.0) as i32;
            let mut y1 = (b.1 * 64.0) as i32;
            if (x0, y0) == (x1, y1) || y0 == y1 {
                continue;
            }
            let delta = if y1 > y0 { 1 } else { -1 };
            if delta < 0 {
                std::mem::swap(&mut x0, &mut x1);
                std::mem::swap(&mut y0, &mut y1);
            }
            let top = (y0 + 32) >> 6;
            let bottom = (y1 + 32) >> 6;
            if top == bottom {
                continue;
            }
            let slope = ((i64::from(x1 - x0)) << 16) / i64::from(y1 - y0);
            let dy_adj = i64::from((top << 6) + 32 - y0);
            let x_top = (i64::from(x0) + ((slope * dy_adj) >> 16)) << 10;
            segs.push(CSeg {
                top,
                bottom,
                slope,
                x_top,
                delta,
            });
        }
    }
    if segs.is_empty() {
        return;
    }

    let x_at = |seg: &CSeg, row: i32| seg.x_top + seg.slope * i64::from(row - seg.top);
    let round_px = |x: i64| ((x + 32768) >> 16) as i32;

    let mut order: Vec<usize> = (0..segs.len()).collect();
    order.sort_by_key(|&i| segs[i].top);
    let mut active: Vec<usize> = Vec::new();
    let mut next = 0usize;
    let mut inters: Vec<(i64, i32, usize)> = Vec::new();

    for row in row0..row1 {
        while next < order.len() && segs[order[next]].top <= row {
            active.push(order[next]);
            next += 1;
        }
        active.retain(|&i| segs[i].bottom > row);
        if active.is_empty() {
            continue;
        }
        inters.clear();
        for &i in &active {
            inters.push((x_at(&segs[i], row), segs[i].delta, i));
        }
        inters.sort_by_key(|&(x, _, _)| x);
        for (li, ri) in spans(&inters, rule) {
            let px0 = round_px(x_at(&segs[li], row)).max(col0);
            let px1 = round_px(x_at(&segs[ri], row)).min(col1);
            if px1 > px0 {
                sink.span(px0, px1, row);
            }
        }
    }
}

/// Fill flattened polygons into a risco batch.
///
/// With `aa`, coverage follows the tiny-skia scan converter. The
/// image is supersampled 4 by 4. Coordinates are truncated to
/// 1/256 pixel. Each edge is walked per subrow with its x rounded
/// to the nearest subpixel, and per-subrow alphas accumulate as in
/// tiny-skia AlphaRuns (64 per full subrow, 63 in the last subrow).
/// With `aa` false a pixel is filled when its centre lies inside.
pub fn fill_polygons(
    batch: &mut risco::Batch,
    polys: &[Subpath],
    rule: usvg::FillRule,
    aa: bool,
    width: u32,
    height: u32,
    paint: &Paint,
) {
    let mut sink = BatchSink { batch, paint };
    let mode = if aa {
        FillMode::Super
    } else {
        FillMode::Center
    };
    sweep(polys, rule, mode, width, height, &mut sink);
}

/// Fill with exact area coverage. Used for hairline strokes, which
/// tiny-skia draws with its hairline walker instead of an outline
/// fill. Exact area matches that walker within one step on the
/// straight hairlines in the test suite, where supersampled
/// outline coverage differs by a subrow step.
pub fn fill_polygons_exact(
    batch: &mut risco::Batch,
    polys: &[Subpath],
    rule: usvg::FillRule,
    width: u32,
    height: u32,
    paint: &Paint,
) {
    let mut sink = BatchSink { batch, paint };
    sweep(polys, rule, FillMode::Exact, width, height, &mut sink);
}

/// Fill flattened polygons with a sampled paint (pattern or image)
/// straight into premultiplied target bytes, source-over. Coverage
/// and sampling match `fill_polygons`. The target must hold at
/// least `width * height * 4` bytes.
pub fn fill_polygons_sampled(
    data: &mut [u8],
    width: u32,
    height: u32,
    polys: &[Subpath],
    rule: usvg::FillRule,
    aa: bool,
    paint: &Paint,
) {
    let mut sink = SampledSink { paint, data, width };
    let mode = if aa {
        FillMode::Super
    } else {
        FillMode::Center
    };
    sweep(polys, rule, mode, width, height, &mut sink);
}

/// Fill with a low-precision gradient paint straight into
/// premultiplied target bytes, source-over. Coverage and
/// sampling match `fill_polygons`.
pub fn fill_polygons_lowp(
    data: &mut [u8],
    width: u32,
    height: u32,
    polys: &[Subpath],
    rule: usvg::FillRule,
    aa: bool,
    paint: &Paint,
) {
    let mut sink = LowpSink {
        paint,
        data,
        width,
        opaque: paint.is_opaque_gradient(),
    };
    let mode = if aa {
        FillMode::Super
    } else {
        FillMode::Center
    };
    sweep(polys, rule, mode, width, height, &mut sink);
}

/// Fill with a solid paint straight into premultiplied target
/// bytes, source-over, using low-precision pipeline arithmetic.
pub fn fill_polygons_solid(
    data: &mut [u8],
    width: u32,
    height: u32,
    polys: &[Subpath],
    rule: usvg::FillRule,
    aa: bool,
    color: [u8; 4],
) {
    let mut sink = SolidSink {
        data,
        width,
        premult: [
            premultiply_u8(color[0], color[3]),
            premultiply_u8(color[1], color[3]),
            premultiply_u8(color[2], color[3]),
        ],
        alpha: u32::from(color[3]),
        opaque: color[3] == 255,
    };
    let mode = if aa {
        FillMode::Super
    } else {
        FillMode::Center
    };
    sweep(polys, rule, mode, width, height, &mut sink);
}

/// Sampled paint version of `fill_polygons_exact`.
pub fn fill_polygons_sampled_exact(
    data: &mut [u8],
    width: u32,
    height: u32,
    polys: &[Subpath],
    rule: usvg::FillRule,
    paint: &Paint,
) {
    let mut sink = SampledSink { paint, data, width };
    sweep(polys, rule, FillMode::Exact, width, height, &mut sink);
}

/// Coverage sink recording per-pixel alpha bytes.
struct CoverageSink {
    data: Vec<u8>,
    width: u32,
    ox: i32,
    oy: i32,
}

impl FillSink for CoverageSink {
    fn span(&mut self, x0: i32, x1: i32, y: i32) {
        let row = ((y - self.oy) as usize) * self.width as usize;
        for x in x0..x1 {
            self.data[row + (x - self.ox) as usize] = 255;
        }
    }

    fn pixel(&mut self, x: i32, y: i32, coverage: f64) {
        let idx = ((y - self.oy) as usize) * self.width as usize + (x - self.ox) as usize;
        self.data[idx] = (coverage * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

fn pin_unsorted_f32(value: f32, limit0: f32, limit1: f32) -> f32 {
    let (lo, hi) = if limit0 <= limit1 {
        (limit0, limit1)
    } else {
        (limit1, limit0)
    };
    if value < lo {
        lo
    } else if value > hi {
        hi
    } else {
        value
    }
}

fn sect_with_horizontal(src: [(f32, f32); 2], y: f32) -> f32 {
    let dy = src[1].1 - src[0].1;
    if dy.abs() <= 1.0 / 4096.0 {
        (src[0].0 + src[1].0) * 0.5
    } else {
        let (x0, y0) = (f64::from(src[0].0), f64::from(src[0].1));
        let (x1, y1) = (f64::from(src[1].0), f64::from(src[1].1));
        let result = x0 + (f64::from(y) - y0) * (x1 - x0) / (y1 - y0);
        pin_unsorted_f32(result as f32, src[0].0, src[1].0)
    }
}

fn sect_with_vertical(src: [(f32, f32); 2], x: f32) -> f32 {
    let dx = src[1].0 - src[0].0;
    if dx.abs() <= 1.0 / 4096.0 {
        (src[0].1 + src[1].1) * 0.5
    } else {
        let (x0, y0) = (f64::from(src[0].0), f64::from(src[0].1));
        let (x1, y1) = (f64::from(src[1].0), f64::from(src[1].1));
        (y0 + (f64::from(x) - x0) * (y1 - y0) / (x1 - x0)) as f32
    }
}

/// Clip one segment against the target rect like the old
/// backend line clipper: chop in Y first (in f64, pinned to the
/// segment range, cast back to f32), then turn the parts past
/// the left or right edge into vertical segments on that edge.
/// Segments wholly past an edge collapse onto the edge itself.
fn clip_segment(src: [(f32, f32); 2], clip: (f32, f32, f32, f32), out: &mut Vec<Subpath>) {
    let (left, top, right, bottom) = clip;
    let (i0, i1) = if src[0].1 < src[1].1 { (0, 1) } else { (1, 0) };
    if src[i1].1 <= top || src[i0].1 >= bottom {
        return;
    }
    let mut tmp = src;
    if src[i0].1 < top {
        tmp[i0] = (sect_with_horizontal(src, top), top);
    }
    if tmp[i1].1 > bottom {
        tmp[i1] = (sect_with_horizontal(src, bottom), bottom);
    }
    let (j0, j1, mut reverse) = if src[0].0 < src[1].0 {
        (0, 1, false)
    } else {
        (1, 0, true)
    };
    let result: Vec<(f32, f32)> = if tmp[j1].0 <= left {
        tmp[0].0 = left;
        tmp[1].0 = left;
        reverse = false;
        tmp.to_vec()
    } else if tmp[j0].0 >= right {
        tmp[0].0 = right;
        tmp[1].0 = right;
        reverse = false;
        tmp.to_vec()
    } else {
        let mut res = Vec::with_capacity(4);
        if tmp[j0].0 < left {
            res.push((left, tmp[j0].1));
            let y = pin_unsorted_f32(sect_with_vertical(tmp, left), tmp[0].1, tmp[1].1);
            res.push((left, y));
        } else {
            res.push(tmp[j0]);
        }
        if tmp[j1].0 > right {
            let y = pin_unsorted_f32(sect_with_vertical(tmp, right), tmp[0].1, tmp[1].1);
            res.push((right, y));
            res.push((right, tmp[j1].1));
        } else {
            res.push(tmp[j1]);
        }
        res
    };
    let pts: Vec<(f32, f32)> = if reverse {
        result.iter().rev().copied().collect()
    } else {
        result
    };
    for pair in pts.windows(2) {
        out.push(Subpath {
            points: vec![
                (f64::from(pair[0].0), f64::from(pair[0].1)),
                (f64::from(pair[1].0), f64::from(pair[1].1)),
            ],
            closed: false,
        });
    }
}

/// Supersampled coverage alpha map over the polygons' device
/// bounding box, returned with its origin. Used for
/// antialiased layer boundary coverage when compositing a
/// transformed layer. When the polygons extend past the target,
/// their segments are clipped to the target rect first, as the
/// old backend clipped edges before building them. The fixed
/// point slope of a clipped segment differs from the slope of
/// the original segment by enough to move some edge pixels by
/// one supersample step, so spans must not just be clamped.
pub(crate) fn coverage_map(polys: &[Subpath], width: u32, height: u32) -> (Vec<u8>, u32, i32, i32) {
    let mut bounds = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for sub in polys {
        for p in &sub.points {
            bounds.0 = bounds.0.min(p.0);
            bounds.1 = bounds.1.min(p.1);
            bounds.2 = bounds.2.max(p.0);
            bounds.3 = bounds.3.max(p.1);
        }
    }
    if !bounds.0.is_finite() {
        return (Vec::new(), 0, 0, 0);
    }
    let contained = bounds.0 >= 0.0
        && bounds.1 >= 0.0
        && bounds.2 <= f64::from(width)
        && bounds.3 <= f64::from(height);
    let clipped: Vec<Subpath> = if contained {
        Vec::new()
    } else {
        let clip = (0.0f32, 0.0f32, width as f32, height as f32);
        let mut out = Vec::new();
        for sub in polys {
            let pts = &sub.points;
            if pts.len() < 2 {
                continue;
            }
            let seg_count = if sub.closed { pts.len() } else { pts.len() - 1 };
            for i in 0..seg_count {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
                    continue;
                }
                clip_segment(
                    [(a.0 as f32, a.1 as f32), (b.0 as f32, b.1 as f32)],
                    clip,
                    &mut out,
                );
            }
        }
        out
    };
    let polys: &[Subpath] = if contained { polys } else { &clipped };
    let (mut minx, mut miny) = (f64::INFINITY, f64::INFINITY);
    let (mut maxx, mut maxy) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for sub in polys {
        for p in &sub.points {
            minx = minx.min(p.0);
            miny = miny.min(p.1);
            maxx = maxx.max(p.0);
            maxy = maxy.max(p.1);
        }
    }
    if !minx.is_finite() {
        return (Vec::new(), 0, 0, 0);
    }
    let col0 = minx.floor().max(0.0) as i32;
    let col1 = maxx.ceil().min(f64::from(width)) as i32;
    let row0 = miny.floor().max(0.0) as i32;
    let row1 = maxy.ceil().min(f64::from(height)) as i32;
    if col1 <= col0 || row1 <= row0 {
        return (Vec::new(), 0, col0, row0);
    }
    let w = (col1 - col0) as u32;
    let mut sink = CoverageSink {
        data: vec![0u8; (w * (row1 - row0) as u32) as usize],
        width: w,
        ox: col0,
        oy: row0,
    };
    sweep(
        polys,
        usvg::FillRule::NonZero,
        FillMode::Super,
        width,
        height,
        &mut sink,
    );
    (sink.data, w, col0, row0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FillMode {
    Super,
    Exact,
    Center,
}

fn sweep<S: FillSink>(
    polys: &[Subpath],
    rule: usvg::FillRule,
    mode: FillMode,
    width: u32,
    height: u32,
    sink: &mut S,
) {
    if width == 0 || height == 0 {
        return;
    }
    let mut edges: Vec<Edge> = Vec::new();
    let (mut minx, mut miny) = (f64::INFINITY, f64::INFINITY);
    let (mut maxx, mut maxy) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for sub in polys {
        let pts = &sub.points;
        if pts.len() < 2 {
            continue;
        }
        for p in pts {
            minx = minx.min(p.0);
            miny = miny.min(p.1);
            maxx = maxx.max(p.0);
            maxy = maxy.max(p.1);
        }
        if mode != FillMode::Exact {
            continue;
        }
        let n = pts.len();
        let seg_count = if sub.closed { n } else { n.saturating_sub(1) };
        for i in 0..seg_count {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            if a == b || a.1 == b.1 {
                continue;
            }
            if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
                continue;
            }
            edges.push(Edge {
                x0: a.0,
                y0: a.1,
                x1: b.0,
                y1: b.1,
                ymin: a.1.min(b.1),
                ymax: a.1.max(b.1),
                delta: if b.1 > a.1 { 1 } else { -1 },
            });
        }
    }
    if !minx.is_finite() || (mode == FillMode::Exact && edges.is_empty()) {
        return;
    }

    let col0 = minx.floor().max(0.0) as i32;
    let col1 = maxx.ceil().min(f64::from(width)) as i32;
    let row0 = miny.floor().max(0.0) as i32;
    let row1 = maxy.ceil().min(f64::from(height)) as i32;
    if col1 <= col0 || row1 <= row0 {
        return;
    }
    if mode == FillMode::Super {
        fill_supersampled(sink, polys, rule, col0, col1, row0, row1);
        return;
    }
    if mode == FillMode::Center {
        fill_center(sink, polys, rule, col0, col1, row0, row1);
        return;
    }
    let cols = (col1 - col0) as usize;

    // Bucket edges by their first row, then sweep.
    let mut order: Vec<usize> = (0..edges.len()).collect();
    order.sort_by_key(|&i| edges[i].ymin.floor().max(0.0) as i32);
    let row_start = |e: &Edge| e.ymin.floor().max(0.0) as i32;
    let row_end = |e: &Edge| e.ymax.ceil().min(f64::from(height)) as i32;

    let mut active: Vec<usize> = Vec::new();
    let mut next = 0usize;
    let mut coverage = vec![0.0f64; cols];
    let mut crit: Vec<f64> = Vec::new();
    let mut inters: Vec<(f64, i32, usize)> = Vec::new();

    for row in row0..row1 {
        while next < order.len() && row_start(&edges[order[next]]) <= row {
            active.push(order[next]);
            next += 1;
        }
        active.retain(|&i| row_end(&edges[i]) > row);
        if active.is_empty() {
            continue;
        }
        let ry0 = f64::from(row);
        let ry1 = ry0 + 1.0;

        crit.clear();
        crit.push(ry0);
        crit.push(ry1);
        for &i in &active {
            let e = &edges[i];
            for vy in [e.y0, e.y1] {
                if vy > ry0 && vy < ry1 {
                    crit.push(vy);
                }
            }
            // Y values where this edge crosses an integer x inside
            // the row strip. Between two such values the set of
            // fully covered pixels in a span cannot change.
            let ya = e.ymin.max(ry0);
            let yb = e.ymax.min(ry1);
            if yb > ya && e.x1 != e.x0 {
                let xa = e.x_at(ya);
                let xb = e.x_at(yb);
                let (lo, hi) = if xa <= xb { (xa, xb) } else { (xb, xa) };
                let mut k = lo.floor() + 1.0;
                while k < hi {
                    let t = (k - e.x0) / (e.x1 - e.x0);
                    let y = e.y0 + t * (e.y1 - e.y0);
                    if y > ry0 && y < ry1 {
                        crit.push(y);
                    }
                    k += 1.0;
                }
            }
        }
        crit.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        crit.dedup_by(|a, b| (*a - *b).abs() < 1e-12);

        coverage.iter_mut().for_each(|c| *c = 0.0);

        for pair in crit.windows(2) {
            let (ya, yb) = (pair[0], pair[1]);
            let h = yb - ya;
            if h <= 0.0 {
                continue;
            }
            let ym = (ya + yb) / 2.0;
            inters.clear();
            for &i in &active {
                let e = &edges[i];
                if ym >= e.ymin && ym < e.ymax {
                    inters.push((e.x_at(ym), e.delta, i));
                }
            }
            if inters.len() < 2 {
                continue;
            }
            inters.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            for (li, ri) in spans(&inters, rule) {
                let el = &edges[li];
                let er = &edges[ri];
                let (xa_ya, xa_yb) = (el.x_at(ya), el.x_at(yb));
                let (xb_ya, xb_yb) = (er.x_at(ya), er.x_at(yb));
                let lo = xa_ya.min(xa_yb).min(xb_ya).min(xb_yb);
                let hi = xa_ya.max(xa_yb).max(xb_ya).max(xb_yb);
                let px0 = (lo.floor() as i32).max(col0);
                let px1 = (hi.ceil() as i32).min(col1);
                let mut px = px0;
                while px < px1 {
                    let o = (overlap(xa_ya, xb_ya, f64::from(px))
                        + overlap(xa_yb, xb_yb, f64::from(px)))
                        * 0.5
                        * h;
                    coverage[(px - col0) as usize] += o;
                    px += 1;
                }
            }
        }

        let mut x = col0;
        while x < col1 {
            let c = coverage[(x - col0) as usize];
            if c <= 1e-9 {
                x += 1;
                continue;
            }
            if c < 0.999999 {
                sink.pixel(x, row, c);
                x += 1;
                continue;
            }
            let run_start = x;
            while x < col1 && coverage[(x - col0) as usize] >= 0.999999 {
                x += 1;
            }
            sink.span(run_start, x, row);
        }
    }
}

fn for_each_span<T>(
    inters: &[(T, i32, usize)],
    rule: usvg::FillRule,
    mut f: impl FnMut(usize, usize),
) {
    match rule {
        usvg::FillRule::NonZero => {
            let mut winding: i32 = 0;
            let mut start: Option<usize> = None;
            for &(_, delta, ei) in inters {
                let before = winding;
                winding += delta;
                if before == 0 && winding != 0 {
                    start = Some(ei);
                } else if before != 0 && winding == 0 {
                    if let Some(s) = start.take() {
                        f(s, ei);
                    }
                }
            }
        }
        usvg::FillRule::EvenOdd => {
            for pair in inters.chunks_exact(2) {
                f(pair[0].2, pair[1].2);
            }
        }
    }
}

/// Pair sorted intersections into spans. Returns edge index pairs.
fn spans<T>(inters: &[(T, i32, usize)], rule: usvg::FillRule) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for_each_span(inters, rule, |li, ri| out.push((li, ri)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::Paint;

    fn render(polys: &[Subpath], rule: usvg::FillRule, w: u32, h: u32) -> risco::Offscreen {
        let mut batch = risco::Batch::default();
        fill_polygons(
            &mut batch,
            polys,
            rule,
            true,
            w,
            h,
            &Paint::Solid([255, 0, 0, 255]),
        );
        let mut target = risco::Offscreen::new(w, h).unwrap();
        target.clear([0, 0, 0, 255]);
        target.draw_batch(&batch);
        target
    }

    #[test]
    fn rect_fills_exactly() {
        let polys = vec![Subpath {
            points: vec![(2.0, 2.0), (8.0, 2.0), (8.0, 6.0), (2.0, 6.0)],
            closed: true,
        }];
        let t = render(&polys, usvg::FillRule::NonZero, 10, 10);
        assert_eq!(t.pixel(2, 2), Some([255, 0, 0, 255]));
        assert_eq!(t.pixel(7, 5), Some([255, 0, 0, 255]));
        assert_eq!(t.pixel(8, 2), Some([0, 0, 0, 255]));
        assert_eq!(t.pixel(1, 2), Some([0, 0, 0, 255]));
    }

    #[test]
    fn half_pixel_edge_gets_half_coverage() {
        let polys = vec![Subpath {
            points: vec![(2.5, 2.0), (8.0, 2.0), (8.0, 6.0), (2.5, 6.0)],
            closed: true,
        }];
        let t = render(&polys, usvg::FillRule::NonZero, 10, 10);
        let left = t.pixel(2, 3).unwrap();
        assert!((128..=129).contains(&left[0]), "left {left:?}");
        assert_eq!(t.pixel(3, 3), Some([255, 0, 0, 255]));
    }

    #[test]
    fn triangle_coverage_sums_to_area() {
        let polys = vec![Subpath {
            points: vec![(1.0, 1.0), (9.0, 1.0), (1.0, 9.0)],
            closed: true,
        }];
        let t = render(&polys, usvg::FillRule::NonZero, 12, 12);
        let mut sum = 0.0f64;
        for y in 0..12 {
            for x in 0..12 {
                sum += f64::from(t.pixel(x, y).unwrap()[0]) / 255.0;
            }
        }
        // Right triangle legs 8, area 32. The 4x4 supersampling
        // rounds the hypotenuse to subpixel centers, which biases
        // this triangle by about one pixel of area.
        assert!((sum - 32.0).abs() < 1.5, "coverage sum {sum}");
    }

    #[test]
    fn even_odd_hole() {
        let outer = Subpath {
            points: vec![(1.0, 1.0), (9.0, 1.0), (9.0, 9.0), (1.0, 9.0)],
            closed: true,
        };
        let inner = Subpath {
            points: vec![(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)],
            closed: true,
        };
        let t = render(&[outer, inner], usvg::FillRule::EvenOdd, 10, 10);
        assert_eq!(t.pixel(2, 2), Some([255, 0, 0, 255]));
        assert_eq!(t.pixel(5, 5), Some([0, 0, 0, 255]));
        let t2 = render(
            &[
                Subpath {
                    points: vec![(1.0, 1.0), (9.0, 1.0), (9.0, 9.0), (1.0, 9.0)],
                    closed: true,
                },
                Subpath {
                    points: vec![(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)],
                    closed: true,
                },
            ],
            usvg::FillRule::NonZero,
            10,
            10,
        );
        // Same orientation winding fills the hole under NonZero.
        assert_eq!(t2.pixel(5, 5), Some([255, 0, 0, 255]));
    }

    fn tile(data: &[u8], width: u32, height: u32) -> crate::paint::Tile {
        crate::paint::Tile {
            data: data.to_vec(),
            width,
            height,
        }
    }

    fn sampled(
        polys: &[Subpath],
        aa: bool,
        w: u32,
        h: u32,
        paint: &Paint,
        clear_premult: [u8; 4],
    ) -> Vec<u8> {
        let mut data = vec![0u8; (w * h * 4) as usize];
        for px in data.chunks_exact_mut(4) {
            px.copy_from_slice(&clear_premult);
        }
        fill_polygons_sampled(&mut data, w, h, polys, usvg::FillRule::NonZero, aa, paint);
        data
    }

    fn px(data: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        data[i..i + 4].try_into().unwrap()
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Subpath> {
        vec![Subpath {
            points: vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            closed: true,
        }]
    }

    #[test]
    fn sampled_pattern_tiles_wrap_and_keep_transparent_texels() {
        use crate::affine::Affine;
        use crate::paint::Sampling;
        // 2 by 2 premultiplied: red, transparent / green, half blue.
        let data = [255, 0, 0, 255, 0, 0, 0, 0, 0, 255, 0, 255, 0, 0, 128, 128];
        let paint = Paint::Pattern {
            tile: tile(&data, 2, 2),
            inv: Affine::IDENTITY,
            opacity: 1.0,
            sampling: Sampling::Nearest,
        };
        let out = sampled(&rect(0.0, 0.0, 6.0, 4.0), true, 6, 4, &paint, [0, 0, 0, 0]);
        assert_eq!(px(&out, 6, 0, 0), [255, 0, 0, 255]);
        assert_eq!(px(&out, 6, 1, 0), [0, 0, 0, 0]);
        assert_eq!(px(&out, 6, 0, 1), [0, 255, 0, 255]);
        assert_eq!(px(&out, 6, 1, 1), [0, 0, 128, 128]);
        // Wrap repeats the tile in both axes.
        assert_eq!(px(&out, 6, 2, 0), [255, 0, 0, 255]);
        assert_eq!(px(&out, 6, 3, 3), [0, 0, 128, 128]);
    }

    #[test]
    fn sampled_pattern_opacity_scales_alpha() {
        use crate::affine::Affine;
        use crate::paint::Sampling;
        let paint = Paint::Pattern {
            tile: tile(&[200, 0, 0, 200], 1, 1),
            inv: Affine::IDENTITY,
            opacity: 0.5,
            sampling: Sampling::Nearest,
        };
        let out = sampled(&rect(0.0, 0.0, 2.0, 1.0), true, 2, 1, &paint, [0, 0, 0, 0]);
        assert_eq!(px(&out, 2, 0, 0), [100, 0, 0, 100]);
    }

    #[test]
    fn sampled_image_bilinear_upscale() {
        use crate::affine::Affine;
        use crate::paint::Sampling;
        let paint = Paint::Image {
            tile: tile(&[0, 0, 0, 255, 255, 255, 255, 255], 2, 1),
            inv: Affine {
                a: 0.5,
                b: 0.0,
                c: 0.0,
                d: 0.5,
                e: 0.0,
                f: 0.0,
            },
            sampling: Sampling::Bilinear,
        };
        let out = sampled(&rect(0.0, 0.0, 4.0, 1.0), false, 4, 1, &paint, [0, 0, 0, 0]);
        let reds: Vec<u8> = (0..4).map(|x| px(&out, 4, x, 0)[0]).collect();
        assert_eq!(reds, [0, 64, 191, 255]);
    }

    #[test]
    fn sampled_transform_rotates_the_tile() {
        use crate::affine::Affine;
        use crate::paint::Sampling;
        // Device (x, y) maps to tile (y, x).
        let paint = Paint::Pattern {
            tile: tile(&[0, 0, 0, 255, 255, 255, 255, 255], 2, 1),
            inv: Affine {
                a: 0.0,
                b: 1.0,
                c: 1.0,
                d: 0.0,
                e: 0.0,
                f: 0.0,
            },
            opacity: 1.0,
            sampling: Sampling::Nearest,
        };
        let out = sampled(&rect(0.0, 0.0, 2.0, 4.0), true, 2, 4, &paint, [0, 0, 0, 0]);
        assert_eq!(px(&out, 2, 0, 0), [0, 0, 0, 255]);
        assert_eq!(px(&out, 2, 0, 1), [255, 255, 255, 255]);
        assert_eq!(px(&out, 2, 1, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn sampled_partial_coverage_blends_over_destination() {
        use crate::affine::Affine;
        use crate::paint::Sampling;
        let paint = Paint::Pattern {
            tile: tile(&[255, 0, 0, 255], 1, 1),
            inv: Affine::IDENTITY,
            opacity: 1.0,
            sampling: Sampling::Nearest,
        };
        let out = sampled(
            &rect(2.5, 0.0, 6.0, 2.0),
            true,
            8,
            2,
            &paint,
            [0, 0, 255, 255],
        );
        assert_eq!(px(&out, 8, 2, 1), [128, 0, 127, 255]);
        assert_eq!(px(&out, 8, 3, 1), [255, 0, 0, 255]);
        assert_eq!(px(&out, 8, 1, 1), [0, 0, 255, 255]);
    }

    #[test]
    fn sampled_fill_matches_batch_fill_within_one_step() {
        use crate::affine::Affine;
        use crate::paint::Sampling;
        let data = [
            100, 15, 20, 128, 20, 180, 60, 255, 0, 0, 0, 0, 12, 35, 71, 90, 240, 220, 20, 255, 10,
            10, 10, 64,
        ];
        let paint = Paint::Pattern {
            tile: tile(&data, 3, 2),
            inv: Affine {
                a: 0.75,
                b: 0.125,
                c: -0.25,
                d: 0.625,
                e: 1.5,
                f: -0.5,
            },
            opacity: 0.9,
            sampling: Sampling::Bilinear,
        };
        let polys = vec![Subpath {
            points: vec![(1.5, 1.5), (11.0, 2.0), (9.0, 10.0), (2.0, 9.0)],
            closed: true,
        }];
        let (w, h) = (14, 12);
        let mut batch = risco::Batch::default();
        fill_polygons(
            &mut batch,
            &polys,
            usvg::FillRule::NonZero,
            true,
            w,
            h,
            &paint,
        );
        let mut target = risco::Offscreen::new(w, h).unwrap();
        target.clear([10, 20, 30, 255]);
        target.draw_batch(&batch);
        let want = target.pixels().to_vec();
        // Premultiplied storage of the same clear colour.
        let got = sampled(&polys, true, w, h, &paint, [10, 20, 30, 255]);
        assert_eq!(want.len(), got.len());
        for (i, (a, b)) in want.iter().zip(got.iter()).enumerate() {
            assert!(a.abs_diff(*b) <= 1, "byte {i}: batch {a}, sampled {b}");
        }
    }

    /// Reference lowp sink driving `put` per pixel, as spans
    /// did before the span fast path.
    struct RefLowp<'a>(LowpSink<'a>);

    impl FillSink for RefLowp<'_> {
        fn span(&mut self, x0: i32, x1: i32, y: i32) {
            for x in x0..x1 {
                self.0.put(x, y, 255);
            }
        }

        fn pixel(&mut self, x: i32, y: i32, coverage: f64) {
            let cov = (coverage * 255.0).round().clamp(0.0, 255.0) as u32;
            self.0.put(x, y, cov);
        }
    }

    fn lowp_span_matches_put(paint: &Paint, polys: &[Subpath], w: u32, h: u32) {
        let mut fill_data = vec![0u8; (w * h * 4) as usize];
        let mut ref_data = vec![0u8; (w * h * 4) as usize];
        for (i, px) in fill_data.chunks_exact_mut(4).enumerate() {
            let v = [
                (i * 37 % 251) as u8,
                (i * 91 % 241) as u8,
                (i * 53 % 239) as u8,
                (i * 71 % 256) as u8,
            ];
            px.copy_from_slice(&v);
        }
        ref_data.copy_from_slice(&fill_data);
        fill_polygons_lowp(
            &mut fill_data,
            w,
            h,
            polys,
            usvg::FillRule::NonZero,
            true,
            paint,
        );
        let mut sink = RefLowp(LowpSink {
            paint,
            data: &mut ref_data,
            width: w,
            opaque: paint.is_opaque_gradient(),
        });
        sweep(
            polys,
            usvg::FillRule::NonZero,
            FillMode::Super,
            w,
            h,
            &mut sink,
        );
        assert_eq!(fill_data, ref_data);
    }

    #[test]
    fn lowp_linear_span_matches_put() {
        use crate::paint::{LowpLinear, Spread, Stop};
        use usvg::Transform;
        let stops = vec![
            Stop {
                offset: 0.0,
                color: [230.0, 40.0, 90.0, 200.0],
            },
            Stop {
                offset: 0.45,
                color: [20.0, 200.0, 120.0, 128.0],
            },
            Stop {
                offset: 1.0,
                color: [30.0, 60.0, 240.0, 255.0],
            },
        ];
        // Gradient vector pointing left, so the row parameter
        // decreases with x.
        let lowp = LowpLinear::new(
            Transform::identity(),
            Transform::identity(),
            24.0,
            2.0,
            4.0,
            18.0,
            &stops,
        );
        let paint = Paint::Linear {
            stops,
            spread: Spread::Pad,
            linear_rgb: false,
            inv: crate::affine::Affine::IDENTITY,
            x1: 24.0,
            y1: 2.0,
            x2: 4.0,
            y2: 18.0,
            lowp,
        };
        let polys = vec![Subpath {
            points: vec![(1.5, 1.5), (27.5, 3.0), (25.0, 19.5), (2.0, 17.0)],
            closed: true,
        }];
        lowp_span_matches_put(&paint, &polys, 30, 22);
    }

    #[test]
    fn lowp_radial_span_matches_put() {
        use crate::affine::Affine;
        use crate::paint::{Spread, Stop};
        let stops = vec![
            Stop {
                offset: 0.0,
                color: [250.0, 240.0, 200.0, 255.0],
            },
            Stop {
                offset: 0.4,
                color: [90.0, 170.0, 230.0, 160.0],
            },
            Stop {
                offset: 1.0,
                color: [5.0, 40.0, 90.0, 255.0],
            },
        ];
        // Rotated inverse mapping, so the row term varies
        // with x as well.
        let paint = Paint::Radial {
            stops,
            spread: Spread::Pad,
            linear_rgb: false,
            inv: Affine {
                a: 0.8,
                b: 0.3,
                c: -0.2,
                d: 0.9,
                e: 2.0,
                f: 3.0,
            },
            cx: 14.0,
            cy: 10.0,
            r: 12.0,
            fx: 14.0,
            fy: 10.0,
            fr: 0.0,
        };
        let polys = vec![Subpath {
            points: vec![(0.5, 0.5), (29.5, 1.0), (28.0, 21.5), (1.0, 20.0)],
            closed: true,
        }];
        lowp_span_matches_put(&paint, &polys, 30, 22);
    }
}
