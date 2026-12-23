// Copyright 2019 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::affine::Affine;
use crate::flatten::Subpath;
use crate::flatten::flatten_path_tiny;
use crate::paint::{Paint, Spread, Stop, Tile};
use crate::raster::{
    fill_polygons, fill_polygons_exact, fill_polygons_sampled, fill_polygons_sampled_exact,
};
use crate::render::Context;
use crate::surface::{Layer, Surface};

pub fn render(
    path: &usvg::Path,
    ctx: &Context,
    transform: usvg::Transform,
    surface: &mut Surface<'_>,
) {
    if !path.is_visible() {
        return;
    }
    if path.paint_order() == usvg::PaintOrder::FillAndStroke {
        let _ = fill_path(path, ctx, transform, surface);
        let _ = stroke_path(path, ctx, transform, surface);
    } else {
        let _ = stroke_path(path, ctx, transform, surface);
        let _ = fill_path(path, ctx, transform, surface);
    }
}

pub fn fill_path(
    path: &usvg::Path,
    ctx: &Context,
    transform: usvg::Transform,
    surface: &mut Surface<'_>,
) -> Option<()> {
    let fill = path.fill()?;

    if path.data().bounds().width() == 0.0 || path.data().bounds().height() == 0.0 {
        return None;
    }

    let paint = build_paint(fill.paint(), fill.opacity(), transform, ctx)?;

    let ts = Affine::from_transform(transform);
    let aa = path.rendering_mode().use_shape_antialiasing();
    let polys = flatten_path_tiny(path.data(), ts, aa, surface.width(), surface.height());

    draw_polygons(surface, &polys, fill.rule(), aa, false, &paint);
    Some(())
}

fn stroke_path(
    path: &usvg::Path,
    ctx: &Context,
    transform: usvg::Transform,
    surface: &mut Surface<'_>,
) -> Option<()> {
    let stroke = path.stroke()?;
    let paint = build_paint(stroke.paint(), stroke.opacity(), transform, ctx)?;

    let ts = Affine::from_transform(transform);
    let max_scale = ts.max_scale();
    if max_scale <= 0.0 || !max_scale.is_finite() {
        return None;
    }
    let aa = path.rendering_mode().use_shape_antialiasing();
    // Tiny-skia draws strokes at most one device pixel wide with
    // its hairline walker. Exact area coverage of the outline
    // matches that walker where supersampled outline coverage
    // does not, so hairline strokes take the exact path below.
    let hairline = aa && is_hairline(ts, f64::from(stroke.width().get()));

    // Dash and stroke the original segments, then fill the
    // outline curves in device space, as the old backend did.
    let res_scale = crate::curve_stroke::compute_resolution_scale(transform);
    let dash = stroke.dasharray().map(|array| (array, stroke.dashoffset()));

    // Solid hairline strokes take the antialiased hairline
    // walker, as in the old backend.
    if let Paint::Solid(color) = paint {
        if let Some(factor) =
            crate::curve_stroke::hairline_coverage(transform, stroke.width().get(), aa)
        {
            let segs = crate::curve_stroke::user_segments(path.data());
            let dashed = crate::curve_stroke::dashed_user_segments(&segs, dash, res_scale)?;
            let (premult, alpha, opaque) = crate::raster::solid_hairline_premult(color, factor);
            let (width, height) = (surface.width(), surface.height());
            let clip = usvg::IntRect::from_xywh(0, 0, width, height)?;
            let mut sink = crate::raster::SolidSink::new_hairline(
                surface.data_mut(),
                width,
                premult,
                alpha,
                opaque,
            );
            crate::curve_stroke::stroke_hairline(
                &dashed,
                transform,
                stroke.linecap(),
                clip,
                &mut sink,
            );
            return Some(());
        }
    }

    let outline = crate::curve_stroke::stroke_outline(
        path.data(),
        stroke.width().get(),
        stroke.linecap(),
        stroke.linejoin(),
        stroke.miterlimit().get(),
        res_scale,
        dash,
    )?;
    let polys = flatten_path_tiny(&outline, ts, aa, surface.width(), surface.height());
    draw_polygons(
        surface,
        &polys,
        usvg::FillRule::NonZero,
        aa,
        hairline,
        &paint,
    );
    Some(())
}

/// Draw flattened polygons with one paint. Gradients, patterns
/// and images sample in premultiplied float and blend per pixel
/// into the surface. Solid paint emits a batch with vertex
/// colours.
fn draw_polygons(
    surface: &mut Surface<'_>,
    polys: &[Subpath],
    rule: usvg::FillRule,
    aa: bool,
    exact: bool,
    paint: &Paint,
) {
    if paint.is_sampled() || matches!(paint, Paint::Linear { .. } | Paint::Radial { .. }) {
        let (width, height) = (surface.width(), surface.height());
        if exact {
            fill_polygons_sampled_exact(surface.data_mut(), width, height, polys, rule, paint);
        } else if paint.is_lowp_gradient() {
            crate::raster::fill_polygons_lowp(
                surface.data_mut(),
                width,
                height,
                polys,
                rule,
                aa,
                paint,
            );
        } else {
            fill_polygons_sampled(surface.data_mut(), width, height, polys, rule, aa, paint);
        }
        return;
    }
    if let Paint::Solid(color) = paint {
        if !exact {
            let (width, height) = (surface.width(), surface.height());
            crate::raster::fill_polygons_solid(
                surface.data_mut(),
                width,
                height,
                polys,
                rule,
                aa,
                *color,
            );
            return;
        }
    }
    let mut batch = risco::Batch::default();
    if exact {
        fill_polygons_exact(
            &mut batch,
            polys,
            rule,
            surface.width(),
            surface.height(),
            paint,
        );
    } else {
        fill_polygons(
            &mut batch,
            polys,
            rule,
            aa,
            surface.width(),
            surface.height(),
            paint,
        );
    }
    surface.draw_batch(&batch);
}

fn is_hairline(ts: Affine, width: f64) -> bool {
    fn fast_len(x: f64, y: f64) -> f64 {
        let (mut x, mut y) = (x.abs(), y.abs());
        if x < y {
            std::mem::swap(&mut x, &mut y);
        }
        x + y * 0.5
    }
    fast_len(ts.a * width, ts.b * width) <= 1.0 && fast_len(ts.c * width, ts.d * width) <= 1.0
}

fn spread_of(m: usvg::SpreadMethod) -> Spread {
    match m {
        usvg::SpreadMethod::Pad => Spread::Pad,
        usvg::SpreadMethod::Reflect => Spread::Reflect,
        usvg::SpreadMethod::Repeat => Spread::Repeat,
    }
}

fn build_paint(
    paint: &usvg::Paint,
    opacity: usvg::Opacity,
    transform: usvg::Transform,
    ctx: &Context,
) -> Option<Paint> {
    match paint {
        usvg::Paint::Color(c) => Some(Paint::Solid([c.red, c.green, c.blue, opacity.to_u8()])),
        usvg::Paint::LinearGradient(lg) => {
            let (stops, linear_rgb) = gradient_stops(lg, opacity);
            let inv = device_to_gradient_inv(transform, lg.transform())?;
            Some(Paint::Linear {
                stops,
                spread: spread_of(lg.spread_method()),
                linear_rgb,
                inv,
                x1: f64::from(lg.x1()),
                y1: f64::from(lg.y1()),
                x2: f64::from(lg.x2()),
                y2: f64::from(lg.y2()),
            })
        }
        usvg::Paint::RadialGradient(rg) => {
            let (stops, linear_rgb) = gradient_stops(rg, opacity);
            let inv = device_to_gradient_inv(transform, rg.transform())?;
            Some(Paint::Radial {
                stops,
                spread: spread_of(rg.spread_method()),
                linear_rgb,
                inv,
                cx: f64::from(rg.cx()),
                cy: f64::from(rg.cy()),
                r: f64::from(rg.r().get()),
                fx: f64::from(rg.fx()),
                fy: f64::from(rg.fy()),
                fr: f64::from(rg.fr().get()),
            })
        }
        usvg::Paint::Pattern(pattern) => {
            let (tile, inv, nearest) = render_pattern_tile(pattern, transform, ctx)?;
            let sampling = if nearest {
                crate::paint::Sampling::Nearest
            } else {
                crate::paint::Sampling::Bicubic
            };
            Some(Paint::Pattern {
                tile,
                inv,
                opacity: f64::from(opacity.get()),
                sampling,
            })
        }
    }
}

fn gradient_stops(gradient: &usvg::BaseGradient, opacity: usvg::Opacity) -> (Vec<Stop>, bool) {
    let stops: Vec<Stop> = gradient
        .stops()
        .iter()
        .map(|stop| {
            let alpha = stop.opacity() * opacity;
            let c = stop.color();
            Stop {
                offset: f64::from(stop.offset().get()),
                color: [
                    f64::from(c.red),
                    f64::from(c.green),
                    f64::from(c.blue),
                    f64::from(alpha.to_u8()),
                ],
            }
        })
        .collect();
    if gradient.color_interpolation() == usvg::ColorInterpolation::LinearRGB && stops.len() > 1 {
        // The old backend approximated linear-light interpolation
        // by splitting stops until straight interpolation matched
        // it within half a byte step, then interpolated the split
        // stops in sRGB. Replicate the split so the sampled
        // colours follow the same approximation.
        (split_linear_rgb_stops(&stops), false)
    } else {
        let linear_rgb = gradient.color_interpolation() == usvg::ColorInterpolation::LinearRGB;
        (stops, linear_rgb)
    }
}

fn split_linear_rgb_stops(stops: &[Stop]) -> Vec<Stop> {
    const MAX_DEPTH: u8 = 8;
    const TOLERANCE: f32 = 0.5 / 255.0;

    type Rgba = [f32; 4];

    fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    }

    fn to_linear(c: Rgba) -> Rgba {
        let f = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        [f(c[0]), f(c[1]), f(c[2]), c[3]]
    }

    fn to_srgb(c: Rgba) -> Rgba {
        let f = |v: f32| {
            if v <= 0.0031308 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            }
        };
        [f(c[0]), f(c[1]), f(c[2]), c[3]]
    }

    fn to_f64_255(c: Rgba) -> [f64; 4] {
        std::array::from_fn(|i| f64::from(c[i].clamp(0.0, 1.0) * 255.0))
    }

    fn split(out: &mut Vec<Stop>, pos_a: f32, pos_b: f32, c0: Rgba, c1: Rgba, depth: u8) {
        let t = 0.5;
        let exact = to_srgb(mix(to_linear(c0), to_linear(c1), t));
        let approx = mix(c0, c1, 0.5);
        let close = (0..3).all(|i| (exact[i] - approx[i]).abs() <= TOLERANCE);
        if close || depth >= MAX_DEPTH {
            return;
        }
        let mid = pos_a + (pos_b - pos_a) * t;
        split(out, pos_a, mid, c0, exact, depth + 1);
        out.push(Stop {
            offset: f64::from(mid),
            color: to_f64_255(exact),
        });
        split(out, mid, pos_b, exact, c1, depth + 1);
    }

    let to_f = |s: &Stop| std::array::from_fn(|i| s.color[i] as f32 / 255.0);
    let mut out = vec![stops[0]];
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.offset < b.offset {
            split(
                &mut out,
                a.offset as f32,
                b.offset as f32,
                to_f(&a),
                to_f(&b),
                0,
            );
        }
        out.push(b);
    }
    out
}

/// Inverse map from device points to gradient user space:
/// the inverse of `node transform * gradient transform`.
fn device_to_gradient_inv(node_ts: usvg::Transform, grad_ts: usvg::Transform) -> Option<Affine> {
    let node = Affine::from_transform(node_ts);
    let grad = Affine::from_transform(grad_ts);
    let combined = node.concat(grad);
    combined.inverse()
}

fn render_pattern_tile(
    pattern: &usvg::Pattern,
    transform: usvg::Transform,
    ctx: &Context,
) -> Option<(Tile, Affine, bool)> {
    let ts2 = transform.pre_concat(pattern.transform());
    let (sx, sy) = ts2.get_scale();

    let rect = pattern.rect();
    let img_w = (rect.width() * sx).round() as u32;
    let img_h = (rect.height() * sy).round() as u32;
    if img_w == 0 || img_h == 0 {
        return None;
    }
    let mut layer = Layer::new(img_w, img_h)?;

    let tile_sx = f64::from(img_w) / f64::from(rect.width());
    let tile_sy = f64::from(img_h) / f64::from(rect.height());
    let content_ts = usvg::Transform::from_scale(tile_sx as f32, tile_sy as f32);
    let tile_ctx = Context {
        max_bbox: ctx.max_bbox,
        needed_bbox: usvg::IntRect::from_xywh(0, 0, img_w, img_h)?,
    };
    crate::render::render_nodes(pattern.root(), &tile_ctx, content_ts, &mut layer.surface());

    let tile = Tile::from_premultiplied(&layer.data, img_w, img_h);

    // Device to tile pixels: inv(node) then inv(pattern transform)
    // then subtract the pattern rect origin, then scale to tile
    // pixels.
    let node_inv = Affine::from_transform(transform).inverse()?;
    let patt_inv = Affine::from_transform(pattern.transform()).inverse()?;
    let shift = Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: -f64::from(rect.x()),
        f: -f64::from(rect.y()),
    };
    let scale = Affine {
        a: tile_sx,
        b: 0.0,
        c: 0.0,
        d: tile_sy,
        e: 0.0,
        f: 0.0,
    };
    let inv = scale.concat(shift).concat(patt_inv).concat(node_inv);
    // The old backend downgraded bicubic to nearest when the
    // inverted combined shader transform was exactly identity or
    // translation-only in f32. Replicate that check on the same
    // f32 composition, because its rounding decides the quality
    // for transformed clones whose f64 inverse lands on identity.
    let sx32 = img_w as f32 / rect.width();
    let sy32 = img_h as f32 / rect.height();
    let mut ts = usvg::Transform::identity();
    ts = ts.pre_concat(pattern.transform());
    ts = ts.pre_translate(rect.x(), rect.y());
    ts = ts.pre_scale(1.0 / sx32, 1.0 / sy32);
    let combined = ts.post_concat(transform);
    let nearest = combined
        .invert()
        .map_or(false, |i| i.is_identity() || i.is_translate());
    Some((tile, inv, nearest))
}
