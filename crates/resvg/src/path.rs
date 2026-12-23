// Copyright 2019 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::affine::Affine;
use crate::flatten::Subpath;
use crate::flatten::{flatten_path, flatten_path_tiny};
use crate::paint::{Paint, Spread, Stop, Tile};
use crate::raster::{
    fill_polygons, fill_polygons_exact, fill_polygons_sampled, fill_polygons_sampled_exact,
};
use crate::render::Context;
use crate::stroke::{StrokeParams, stroke_to_polygons};
use crate::surface::{Layer, Surface};

const FLATTEN_TOLERANCE: f64 = 0.2;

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
    let polys = flatten_path_tiny(path.data(), ts);
    let aa = path.rendering_mode().use_shape_antialiasing();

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
    let hairline = aa && is_hairline(ts, f64::from(stroke.width().get()));
    if stroke.dasharray().is_none() {
        // Stroke the original segments and fill the outline
        // curves in device space, as the old backend did.
        // Dashed strokes keep the polyline path below.
        let res_scale = crate::curve_stroke::compute_resolution_scale(transform);
        let outline = crate::curve_stroke::stroke_outline(
            path.data(),
            stroke.width().get(),
            stroke.linecap(),
            stroke.linejoin(),
            stroke.miterlimit().get(),
            res_scale,
        )?;
        let polys = flatten_path_tiny(&outline, ts);
        draw_polygons(
            surface,
            &polys,
            usvg::FillRule::NonZero,
            aa,
            hairline,
            &paint,
        );
        return Some(());
    }
    let user_polys = flatten_path(path.data(), Affine::IDENTITY, FLATTEN_TOLERANCE / max_scale);
    let params = StrokeParams {
        width: f64::from(stroke.width().get()),
        cap: stroke.linecap(),
        join: stroke.linejoin(),
        miterlimit: f64::from(stroke.miterlimit().get()),
        dasharray: stroke.dasharray().map(|d| d.to_vec()),
        dashoffset: stroke.dashoffset(),
    };
    let outlines = stroke_to_polygons(&user_polys, &params);
    let device_polys: Vec<crate::flatten::Subpath> = outlines
        .into_iter()
        .map(|mut sub| {
            for p in sub.points.iter_mut() {
                *p = ts.apply(p.0, p.1);
            }
            sub
        })
        .collect();
    // Tiny-skia draws strokes at most one device pixel wide with
    // its hairline walker. Exact area coverage of the outline
    // matches that walker where supersampled outline coverage
    // does not, so hairline strokes take the exact path below.
    debug_assert_eq!(hairline, aa && is_hairline(ts, params.width));

    draw_polygons(
        surface,
        &device_polys,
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
            let stops = gradient_stops(lg, opacity);
            let inv = device_to_gradient_inv(transform, lg.transform())?;
            Some(Paint::Linear {
                stops,
                spread: spread_of(lg.spread_method()),
                linear_rgb: lg.color_interpolation() == usvg::ColorInterpolation::LinearRGB,
                inv,
                x1: f64::from(lg.x1()),
                y1: f64::from(lg.y1()),
                x2: f64::from(lg.x2()),
                y2: f64::from(lg.y2()),
            })
        }
        usvg::Paint::RadialGradient(rg) => {
            let stops = gradient_stops(rg, opacity);
            let inv = device_to_gradient_inv(transform, rg.transform())?;
            Some(Paint::Radial {
                stops,
                spread: spread_of(rg.spread_method()),
                linear_rgb: rg.color_interpolation() == usvg::ColorInterpolation::LinearRGB,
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
            let (tile, inv) = render_pattern_tile(pattern, transform, ctx)?;
            let sampling = if crate::paint::is_translation_only(inv) {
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

fn gradient_stops(gradient: &usvg::BaseGradient, opacity: usvg::Opacity) -> Vec<Stop> {
    gradient
        .stops()
        .iter()
        .map(|stop| {
            let alpha = stop.opacity() * opacity;
            let c = stop.color();
            Stop {
                offset: f64::from(stop.offset().get()),
                color: [c.red, c.green, c.blue, alpha.to_u8()],
            }
        })
        .collect()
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
) -> Option<(Tile, Affine)> {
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
    Some((tile, inv))
}
