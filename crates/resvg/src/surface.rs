// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

/// A borrowed premultiplied RGBA8 target, drawn into through risco.
pub struct Surface<'a> {
    data: &'a mut [u8],
    width: u32,
    height: u32,
}

impl<'a> Surface<'a> {
    pub fn new(data: &'a mut [u8], width: u32, height: u32) -> Self {
        Self {
            data,
            width,
            height,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn data_mut(&mut self) -> &mut [u8] {
        self.data
    }

    pub fn zero(&mut self) {
        self.data.fill(0);
        // A fresh pixmap in the old backend started zeroed, and
        // slices handed in by filters may hold stale bytes.
    }

    pub fn draw_batch(&mut self, batch: &risco::Batch) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        let stride = self.width as usize * 4;
        if let Ok(mut target) = risco::SurfaceMut::new(self.data, self.width, self.height, stride) {
            target.draw_batch(batch);
        }
    }
}

/// An owned premultiplied RGBA8 layer.
pub struct Layer {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl Layer {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        Some(Self {
            data: vec![0; len],
            width,
            height,
        })
    }

    pub fn surface(&mut self) -> Surface<'_> {
        Surface::new(&mut self.data, self.width, self.height)
    }
}

fn risco_blend(mode: usvg::BlendMode) -> Option<risco::BlendMode> {
    use risco::BlendMode as R;
    Some(match mode {
        usvg::BlendMode::Normal => R::SourceOver,
        usvg::BlendMode::Multiply => R::Multiply,
        usvg::BlendMode::Screen => R::Screen,
        usvg::BlendMode::Overlay => R::Overlay,
        usvg::BlendMode::Darken => R::Darken,
        usvg::BlendMode::Lighten => R::Lighten,
        usvg::BlendMode::ColorDodge => R::ColorDodge,
        usvg::BlendMode::ColorBurn => R::ColorBurn,
        usvg::BlendMode::HardLight => R::HardLight,
        usvg::BlendMode::SoftLight => R::SoftLight,
        usvg::BlendMode::Difference => R::Difference,
        usvg::BlendMode::Exclusion => R::Exclusion,
        usvg::BlendMode::Hue
        | usvg::BlendMode::Saturation
        | usvg::BlendMode::Color
        | usvg::BlendMode::Luminosity
        | usvg::BlendMode::PlusLighter => return None,
    })
}

fn lum32(c: [f32; 3]) -> f32 {
    c[0] * 0.30 + c[1] * 0.59 + c[2] * 0.11
}

fn sat32(c: [f32; 3]) -> f32 {
    c.iter().cloned().fold(f32::MIN, f32::max) - c.iter().cloned().fold(f32::MAX, f32::min)
}

fn set_sat32(c: [f32; 3], s: f32) -> [f32; 3] {
    let mn = c.iter().cloned().fold(f32::MAX, f32::min);
    let mx = c.iter().cloned().fold(f32::MIN, f32::max);
    let satv = mx - mn;
    if satv == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    c.map(|v| (v - mn) * s / satv)
}

fn set_lum32(c: [f32; 3], target: f32) -> [f32; 3] {
    let d = target - lum32(c);
    c.map(|v| v + d)
}

fn clip_color32(c: [f32; 3], alpha: f32) -> [f32; 3] {
    let l = lum32(c);
    let mn = c.iter().cloned().fold(f32::MAX, f32::min);
    let mx = c.iter().cloned().fold(f32::MIN, f32::max);
    c.map(|v| {
        let mut v = if mx >= 0.0 {
            v
        } else {
            l + (v - l) * l / (l - mn)
        };
        v = if mx > alpha {
            l + (v - l) * (alpha - l) / (mx - l)
        } else {
            v
        };
        v.max(0.0)
    })
}

/// Blend one premultiplied source pixel (0..255 floats) over one
/// premultiplied destination byte pixel.
fn blend_pixel(
    dst: [u8; 4],
    src_premult: [f64; 4],
    opacity: f64,
    mode: usvg::BlendMode,
) -> [u8; 4] {
    let src_a_byte = src_premult[3].clamp(0.0, 255.0);
    let a_s = (src_a_byte / 255.0) * opacity;
    if a_s <= 0.0 {
        return dst;
    }
    if mode == usvg::BlendMode::Normal {
        // Source-over in premultiplied f32, mirroring the old
        // backend pattern pipeline: texels load scaled by
        // 1/255, opacity scales premultiplied channels, then
        // mad(dst, 1 - sa, src) with a ties-to-even store.
        // Demultiplying first moves exact half values off the
        // tie point.
        const FACTOR: f32 = 1.0 / 255.0;
        let opacity32 = opacity as f32;
        let sa = (src_premult[3] as f32 * FACTOR) * opacity32;
        let inv_sa = 1.0 - sa;
        return std::array::from_fn(|i| {
            let src = (src_premult[i] as f32 * FACTOR) * opacity32;
            let dst_f = f32::from(dst[i]) * FACTOR;
            let out = dst_f.mul_add(inv_sa, src);
            (out.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
        });
    }
    if mode == usvg::BlendMode::PlusLighter {
        let da = f64::from(dst[3]);
        let mut out = [0u8; 4];
        for i in 0..3 {
            let v = src_premult[i] * opacity + f64::from(dst[i]);
            out[i] = v.round_ties_even().clamp(0.0, 255.0) as u8;
        }
        out[3] = (src_a_byte * opacity + da)
            .round_ties_even()
            .clamp(0.0, 255.0) as u8;
        return out;
    }
    if matches!(
        mode,
        usvg::BlendMode::Hue
            | usvg::BlendMode::Saturation
            | usvg::BlendMode::Color
            | usvg::BlendMode::Luminosity
    ) {
        // Non-separable modes in premultiplied f32, following
        // the old backend blend stages for premul inputs.
        const FACTOR: f32 = 1.0 / 255.0;
        let opacity32 = opacity as f32;
        let s: [f32; 4] = std::array::from_fn(|i| (src_premult[i] as f32 * FACTOR) * opacity32);
        let d: [f32; 4] = std::array::from_fn(|i| f32::from(dst[i]) * FACTOR);
        let (r, g, b, a) = (s[0], s[1], s[2], s[3]);
        let (dr, dg, db, da) = (d[0], d[1], d[2], d[3]);
        let mut rr: [f32; 3] = match mode {
            usvg::BlendMode::Hue => [r * a, g * a, b * a],
            usvg::BlendMode::Saturation | usvg::BlendMode::Luminosity => [dr * a, dg * a, db * a],
            usvg::BlendMode::Color => [r * da, g * da, b * da],
            _ => unreachable!(),
        };
        rr = match mode {
            usvg::BlendMode::Hue => {
                let rr = set_sat32(rr, sat32([dr, dg, db]) * a);
                set_lum32(rr, lum32([dr, dg, db]) * a)
            }
            usvg::BlendMode::Saturation => {
                let rr = set_sat32(rr, sat32([r, g, b]) * da);
                set_lum32(rr, lum32([dr, dg, db]) * a)
            }
            usvg::BlendMode::Color => set_lum32(rr, lum32([dr, dg, db]) * a),
            usvg::BlendMode::Luminosity => set_lum32(rr, lum32([r, g, b]) * da),
            _ => unreachable!(),
        };
        rr = clip_color32(rr, a * da);
        let inv = |v: f32| 1.0 - v;
        let out_a = a + da - a * da;
        let mut out = [0u8; 4];
        for i in 0..3 {
            let v = s[i] * inv(da) + d[i] * inv(a) + rr[i];
            out[i] = (v.max(0.0).min(1.0) * 255.0).round_ties_even() as u8;
        }
        out[3] = (out_a.max(0.0).min(1.0) * 255.0).round_ties_even() as u8;
        return out;
    }
    if matches!(
        mode,
        usvg::BlendMode::Multiply
            | usvg::BlendMode::Screen
            | usvg::BlendMode::Darken
            | usvg::BlendMode::Lighten
            | usvg::BlendMode::Difference
            | usvg::BlendMode::Exclusion
            | usvg::BlendMode::Overlay
            | usvg::BlendMode::HardLight
            | usvg::BlendMode::SoftLight
    ) {
        // Separable modes in premultiplied f32, following the
        // old backend blend stages. Dodge and burn keep the
        // straight formula below: their premultiplied forms use
        // an approximate reciprocal.
        const FACTOR: f32 = 1.0 / 255.0;
        let opacity32 = opacity as f32;
        let s: [f32; 4] = std::array::from_fn(|i| (src_premult[i] as f32 * FACTOR) * opacity32);
        let d: [f32; 4] = std::array::from_fn(|i| f32::from(dst[i]) * FACTOR);
        let (sa, da) = (s[3], d[3]);
        let inv = |v: f32| 1.0 - v;
        let two = |v: f32| v + v;
        let blend_ch = |sc: f32, dc: f32| -> f32 {
            match mode {
                usvg::BlendMode::Multiply => sc * inv(da) + dc * inv(sa) + sc * dc,
                usvg::BlendMode::Screen => sc + dc - sc * dc,
                usvg::BlendMode::Darken => sc + dc - (sc * da).max(dc * sa),
                usvg::BlendMode::Lighten => sc + dc - (sc * da).min(dc * sa),
                usvg::BlendMode::Difference => sc + dc - two((sc * da).min(dc * sa)),
                usvg::BlendMode::Exclusion => sc + dc - two(sc * dc),
                usvg::BlendMode::Overlay => {
                    sc * inv(da)
                        + dc * inv(sa)
                        + if two(dc) <= da {
                            two(sc * dc)
                        } else {
                            sa * da - two((da - dc) * (sa - sc))
                        }
                }
                usvg::BlendMode::HardLight => {
                    sc * inv(da)
                        + dc * inv(sa)
                        + if two(sc) <= sa {
                            two(sc * dc)
                        } else {
                            sa * da - two((da - dc) * (sa - sc))
                        }
                }
                usvg::BlendMode::SoftLight => {
                    let m = if da > 0.0 { dc / da } else { 0.0 };
                    let s2 = two(sc);
                    let m4 = two(two(m));
                    let dark_src = dc * (sa + (s2 - sa) * (1.0 - m));
                    let dark_dst = (m4 * m4 + m4) * (m - 1.0) + 7.0 * m;
                    let lite_dst = m.sqrt() - m;
                    let lite_src =
                        dc * sa + da * (s2 - sa) * if two(dc) <= da { dark_dst } else { lite_dst };
                    sc * inv(da) + dc * inv(sa) + if s2 <= sa { dark_src } else { lite_src }
                }
                _ => unreachable!(),
            }
        };
        let mut out = [0u8; 4];
        for i in 0..3 {
            let v = blend_ch(s[i], d[i]);
            out[i] = (v.max(0.0).min(1.0) * 255.0).round_ties_even() as u8;
        }
        let out_a = match mode {
            usvg::BlendMode::Multiply => sa * inv(da) + da * inv(sa) + sa * da,
            usvg::BlendMode::Screen => sa + da - sa * da,
            _ => da.mul_add(inv(sa), sa),
        };
        out[3] = (out_a.max(0.0).min(1.0) * 255.0).round_ties_even() as u8;
        return out;
    }
    let a_b = f64::from(dst[3]) / 255.0;
    let cs: [f64; 3] = if src_a_byte > 0.0 {
        std::array::from_fn(|i| (src_premult[i] / src_a_byte).clamp(0.0, 1.0))
    } else {
        [0.0; 3]
    };
    let cb: [f64; 3] = if dst[3] > 0 {
        std::array::from_fn(|i| f64::from(dst[i]) / f64::from(dst[3]))
    } else {
        [0.0; 3]
    };
    let r = risco_blend(mode).expect("separable mode");
    let out = risco::composite(
        &r,
        [cb[0] as f32, cb[1] as f32, cb[2] as f32, a_b as f32],
        [cs[0] as f32, cs[1] as f32, cs[2] as f32, a_s as f32],
    );
    std::array::from_fn(|i| (out[i].clamp(0.0, 1.0) * 255.0).round_ties_even() as u8)
}

/// Composite a premultiplied layer over the destination at an
/// integer offset, with group opacity and blend mode.
pub fn composite_over(
    dst: &mut Surface<'_>,
    src: &[u8],
    src_width: u32,
    src_height: u32,
    dx: i32,
    dy: i32,
    opacity: f64,
    mode: usvg::BlendMode,
) {
    let (dw, dh) = (i64::from(dst.width), i64::from(dst.height));
    let x0 = i64::from(dx).max(0);
    let y0 = i64::from(dy).max(0);
    let x1 = (i64::from(dx) + i64::from(src_width)).min(dw);
    let y1 = (i64::from(dy) + i64::from(src_height)).min(dh);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let ddata = dst.data_mut();
    let dstride = dw as usize * 4;
    if mode == usvg::BlendMode::Normal && (0.0..=1.0).contains(&opacity) {
        if opacity == 0.0 {
            return;
        }
        // Same arithmetic as the normal case of `blend_pixel`,
        // without the per-pixel mode dispatch and f64 alpha
        // check. At opacity 1 an opaque source pixel copies
        // verbatim because the byte round trip through 1/255
        // and back is exact (see the unit test).
        let sx0 = (x0 - i64::from(dx)) as usize;
        let sx1 = (x1 - i64::from(dx)) as usize;
        let last_src = ((y1 - 1 - i64::from(dy)) as usize * src_width as usize + sx1) * 4;
        let last_dst = (y1 - 1) as usize * dstride + x1 as usize * 4;
        if src.len() >= last_src && ddata.len() >= last_dst {
            const FACTOR: f32 = 1.0 / 255.0;
            let opacity32 = opacity as f32;
            for y in y0..y1 {
                let sy = (y - i64::from(dy)) as usize;
                let src_row = &src
                    [sy * src_width as usize * 4 + sx0 * 4..sy * src_width as usize * 4 + sx1 * 4];
                let dst_row = &mut ddata[y as usize * dstride + x0 as usize * 4
                    ..y as usize * dstride + x1 as usize * 4];
                for (sp, dp) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                    if sp[3] == 0 {
                        continue;
                    }
                    if opacity == 1.0 && sp[3] == 255 {
                        dp.copy_from_slice(sp);
                        continue;
                    }
                    let sa = (f32::from(sp[3]) * FACTOR) * opacity32;
                    let inv_sa = 1.0 - sa;
                    for c in 0..4 {
                        let s = (f32::from(sp[c]) * FACTOR) * opacity32;
                        let d = f32::from(dp[c]) * FACTOR;
                        let out = d.mul_add(inv_sa, s);
                        dp[c] = (out.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8;
                    }
                }
            }
            return;
        }
    }
    for y in y0..y1 {
        let sy = (y - i64::from(dy)) as usize;
        for x in x0..x1 {
            let sx = (x - i64::from(dx)) as usize;
            let si = (sy * src_width as usize + sx) * 4;
            let sp = [
                f64::from(src[si]),
                f64::from(src[si + 1]),
                f64::from(src[si + 2]),
                f64::from(src[si + 3]),
            ];
            if sp[3] <= 0.0 {
                continue;
            }
            let di = y as usize * dstride + x as usize * 4;
            let dpx = [ddata[di], ddata[di + 1], ddata[di + 2], ddata[di + 3]];
            let out = blend_pixel(dpx, sp, opacity, mode);
            ddata[di..di + 4].copy_from_slice(&out);
        }
    }
}

fn layer_texel(data: &[u8], width: u32, height: u32, x: f32, y: f32) -> [f32; 4] {
    const FACTOR: f32 = 1.0 / 255.0;
    let cx = x.max(0.0).min(f32::from_bits((width as f32).to_bits() - 1));
    let cy = y
        .max(0.0)
        .min(f32::from_bits((height as f32).to_bits() - 1));
    let ix = (cx as i32).clamp(0, width as i32 - 1) as usize;
    let row = (cy as i32).clamp(0, height as i32 - 1) as usize;
    let i = (row * width as usize + ix) * 4;
    [
        f32::from(data[i]) * FACTOR,
        f32::from(data[i + 1]) * FACTOR,
        f32::from(data[i + 2]) * FACTOR,
        f32::from(data[i + 3]) * FACTOR,
    ]
}

fn layer_bilinear(data: &[u8], width: u32, height: u32, u: f32, v: f32) -> [f32; 4] {
    let fx = crate::paint::fract32(u + 0.5);
    let fy = crate::paint::fract32(v + 0.5);
    let wx = [1.0 - fx, fx];
    let wy = [1.0 - fy, fy];
    let mut acc = [0.0f32; 4];
    let mut sy = v + -0.5;
    for j in 0..2 {
        let mut sx = u + -0.5;
        for i in 0..2 {
            let t = layer_texel(data, width, height, sx, sy);
            let w = wx[i] * wy[j];
            for c in 0..4 {
                acc[c] = crate::paint::mad32(w, t[c], acc[c]);
            }
            sx += 1.0;
        }
        sy += 1.0;
    }
    acc
}

/// Composite a layer through an affine transform (`rest`, mapping
/// layer pixels to destination pixels, with the layer origin at
/// `layer_x, layer_y` in rest space), sampling bilinearly in f32
/// like the old backend pattern shader.
#[allow(clippy::too_many_arguments)]
pub fn composite_transformed(
    dst: &mut Surface<'_>,
    layer: &Layer,
    layer_x: i32,
    layer_y: i32,
    rest: usvg::Transform,
    opacity: f64,
    mode: usvg::BlendMode,
) {
    if rest.is_identity() {
        composite_over(
            dst,
            &layer.data,
            layer.width,
            layer.height,
            layer_x,
            layer_y,
            opacity,
            mode,
        );
        return;
    }
    if layer.width == 0 || layer.height == 0 {
        return;
    }
    // Combined shader transform in f32, as in the old backend:
    // the layer origin translation post-concatenated with
    // `rest`, then inverted.
    let combined =
        usvg::Transform::from_translate(layer_x as f32, layer_y as f32).post_concat(rest);
    let Some(inv) = combined.invert() else {
        return;
    };
    // Transformed layer rect corners, mapped in f32 like the
    // old backend mapped the rect path points.
    let rect_corners = [
        (layer_x as f32, layer_y as f32),
        ((layer_x + layer.width as i32) as f32, layer_y as f32),
        (
            (layer_x + layer.width as i32) as f32,
            (layer_y + layer.height as i32) as f32,
        ),
        (layer_x as f32, (layer_y + layer.height as i32) as f32),
    ];
    let mut rect_points: Vec<(f64, f64)> = Vec::with_capacity(4);
    let (mut minx, mut miny) = (f32::INFINITY, f32::INFINITY);
    let (mut maxx, mut maxy) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for &(cx, cy) in &rect_corners {
        let mut p = usvg::Point::from_xy(cx, cy);
        rest.map_point(&mut p);
        minx = minx.min(p.x);
        miny = miny.min(p.y);
        maxx = maxx.max(p.x);
        maxy = maxy.max(p.y);
        rect_points.push((f64::from(p.x), f64::from(p.y)));
    }
    let x0 = minx.floor().max(0.0) as i32;
    let y0 = miny.floor().max(0.0) as i32;
    let x1 = maxx.ceil().min(dst.width as f32) as i32;
    let y1 = maxy.ceil().min(dst.height as f32) as i32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    // Antialiased boundary coverage of the transformed layer
    // rect, as a pattern fill of the rect would produce.
    let rect_poly = crate::flatten::Subpath {
        points: rect_points,
        closed: true,
    };
    let (cov_data, cov_w, cov_ox, cov_oy) =
        crate::raster::coverage_map(&[rect_poly], dst.width, dst.height);
    let coverage_at = |x: i32, y: i32| -> f64 {
        let cx = x - cov_ox;
        let cy = y - cov_oy;
        if cx < 0 || cy < 0 || cx as u32 >= cov_w {
            return 0.0;
        }
        let idx = cy as usize * cov_w as usize + cx as usize;
        cov_data.get(idx).map_or(0.0, |&a| f64::from(a) / 255.0)
    };

    let dstride = dst.width as usize * 4;
    let data = dst.data_mut();
    for y in y0..y1 {
        for x in x0..x1 {
            let cov = coverage_at(x, y);
            if cov <= 0.0 {
                continue;
            }
            let xf = x as f32 + 0.5;
            let yf = y as f32 + 0.5;
            let u = crate::paint::mad32(xf, inv.sx, crate::paint::mad32(yf, inv.kx, inv.tx));
            let v = crate::paint::mad32(xf, inv.ky, crate::paint::mad32(yf, inv.sy, inv.ty));
            let sp32 = layer_bilinear(&layer.data, layer.width, layer.height, u, v);
            let cov_byte = (cov * 255.0).round().clamp(0.0, 255.0) as u32;
            let cov32 = cov_byte as f32 * (1.0 / 255.0);
            if sp32[3] * cov32 <= 0.0 {
                continue;
            }
            let di = y as usize * dstride + x as usize * 4;
            if mode == usvg::BlendMode::Normal {
                // Source-over in premultiplied f32 like the old
                // backend pattern pipeline: opacity scale, then
                // coverage scale, then mad(dst, 1 - sa, src) with
                // a ties-to-even store. Going through 255-scaled
                // f64 and an FMA moves exact ties off the tie point.
                const FACTOR: f32 = 1.0 / 255.0;
                let opacity32 = opacity as f32;
                let s: [f32; 4] = std::array::from_fn(|i| (sp32[i] * opacity32) * cov32);
                if s[3] <= 0.0 {
                    continue;
                }
                let inv_sa = 1.0 - s[3];
                for c in 0..4 {
                    let d = f32::from(data[di + c]) * FACTOR;
                    let out = crate::paint::mad32(d, inv_sa, s[c]);
                    data[di + c] = (out.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8;
                }
                continue;
            }
            let sp: [f64; 4] = std::array::from_fn(|i| f64::from(sp32[i] * cov32) * 255.0);
            let dpx = [data[di], data[di + 1], data[di + 2], data[di + 3]];
            let out = blend_pixel(dpx, sp, opacity, mode);
            data[di..di + 4].copy_from_slice(&out);
        }
    }
}

fn scale_premult(px: &mut [u8], m: u32) {
    // DestinationIn in the old backend low-precision pipeline:
    // div255(c * m) = (c * m + 255) >> 8.
    if m == 255 {
        return;
    }
    if m == 0 {
        px.fill(0);
        return;
    }
    for c in px.iter_mut() {
        *c = ((*c as u32 * m + 255) >> 8) as u8;
    }
}

/// Multiply destination pixels by a per-pixel alpha mask
/// (one byte per pixel, same dimensions).
pub fn apply_alpha_mask(dst: &mut Surface<'_>, mask: &[u8]) {
    let data = dst.data_mut();
    for (i, chunk) in data.chunks_exact_mut(4).enumerate() {
        if i >= mask.len() {
            break;
        }
        scale_premult(chunk, u32::from(mask[i]));
    }
}

/// Multiply destination pixels by the luminance of a
/// premultiplied RGBA mask (same dimensions).
pub fn apply_luminance_mask(dst: &mut Surface<'_>, mask: &[u8]) {
    let data = dst.data_mut();
    for (chunk, mpx) in data.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
        // Match the old backend: demultiply in f32, take the
        // luminance, multiply the alpha back in, scale to bytes,
        // and round up.
        let a = f32::from(mpx[3]) / 255.0;
        let lum = if mpx[3] == 0 {
            0.0
        } else {
            let r = f32::from(mpx[0]) / 255.0 / a;
            let g = f32::from(mpx[1]) / 255.0 / a;
            let b = f32::from(mpx[2]) / 255.0 / a;
            (r * 0.2126 + g * 0.7152 + b * 0.0722) * a * 255.0
        };
        let m = lum.clamp(0.0, 255.0).ceil() as u32;
        scale_premult(chunk, m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_over_composite_copies_opaque() {
        let mut dst_data = vec![0u8; 4 * 4];
        let src: Vec<u8> = vec![255, 0, 0, 255, 0, 128, 0, 128];
        {
            let mut dst = Surface::new(&mut dst_data, 2, 1);
            composite_over(&mut dst, &src, 2, 1, 0, 0, 1.0, usvg::BlendMode::Normal);
        }
        assert_eq!(&dst_data[0..4], &[255, 0, 0, 255]);
        // Half green over transparent black stays premultiplied.
        assert_eq!(&dst_data[4..8], &[0, 128, 0, 128]);
    }

    #[test]
    fn multiply_blend() {
        let mut dst_data = vec![200u8, 100, 50, 255];
        let src = vec![30u8, 180, 90, 255];
        {
            let mut dst = Surface::new(&mut dst_data, 1, 1);
            composite_over(&mut dst, &src, 1, 1, 0, 0, 1.0, usvg::BlendMode::Multiply);
        }
        assert_eq!(dst_data, vec![24, 71, 18, 255]);
    }

    #[test]
    fn byte_round_trip_through_255_is_exact() {
        for v in 0..=255u8 {
            let s = f32::from(v) * (1.0 / 255.0);
            assert_eq!((s.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8, v);
        }
    }

    #[test]
    fn normal_composite_matches_blend_pixel() {
        // Deterministic pseudo-random source and destination
        // bytes, composited at an offset. Every output pixel
        // must match the general `blend_pixel` path byte for
        // byte at each opacity.
        let mut state = 0x1234_5678u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        };
        let (sw, sh) = (13u32, 7u32);
        let src: Vec<u8> = (0..sw * sh * 4).map(|_| next()).collect();
        let (dw, dh) = (19u32, 11u32);
        let base: Vec<u8> = (0..dw * dh * 4).map(|_| next()).collect();
        for opacity in [1.0f64, 0.65, 0.35, 0.0] {
            let mut data = base.clone();
            {
                let mut dst = Surface::new(&mut data, dw, dh);
                composite_over(
                    &mut dst,
                    &src,
                    sw,
                    sh,
                    3,
                    2,
                    opacity,
                    usvg::BlendMode::Normal,
                );
            }
            for y in 0..dh {
                for x in 0..dw {
                    let di = ((y * dw + x) * 4) as usize;
                    let want = if x >= 3 && y >= 2 && x < 3 + sw && y < 2 + sh {
                        let si = (((y - 2) * sw + (x - 3)) * 4) as usize;
                        let sp = [
                            f64::from(src[si]),
                            f64::from(src[si + 1]),
                            f64::from(src[si + 2]),
                            f64::from(src[si + 3]),
                        ];
                        if sp[3] <= 0.0 {
                            base[di..di + 4].try_into().unwrap()
                        } else {
                            blend_pixel(
                                base[di..di + 4].try_into().unwrap(),
                                sp,
                                opacity,
                                usvg::BlendMode::Normal,
                            )
                        }
                    } else {
                        base[di..di + 4].try_into().unwrap()
                    };
                    assert_eq!(&data[di..di + 4], &want, "pixel at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn alpha_mask_scales() {
        let mut data = vec![200u8, 100, 50, 255];
        {
            let mut s = Surface::new(&mut data, 1, 1);
            apply_alpha_mask(&mut s, &[128]);
        }
        assert_eq!(data, vec![100, 50, 25, 128]);
    }
}
