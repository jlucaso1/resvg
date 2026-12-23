// Copyright 2018 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::OptionLog;
use crate::affine::Affine;
use crate::surface::{Layer, Surface, composite_transformed};

pub struct Context {
    pub max_bbox: tiny_skia::IntRect,
    /// The part of the target pixmap that contributes to the final image.
    pub needed_bbox: tiny_skia::IntRect,
}

pub fn render_nodes(
    parent: &usvg::Group,
    ctx: &Context,
    transform: tiny_skia::Transform,
    surface: &mut Surface<'_>,
) {
    for node in parent.children() {
        render_node(node, ctx, transform, surface);
    }
}

pub fn render_node(
    node: &usvg::Node,
    ctx: &Context,
    transform: tiny_skia::Transform,
    surface: &mut Surface<'_>,
) {
    match node {
        usvg::Node::Group(group) => {
            render_group(group, ctx, transform, surface);
        }
        usvg::Node::Path(path) => {
            crate::path::render(path, ctx, transform, surface);
        }
        usvg::Node::Image(image) => {
            crate::image::render(image, transform, surface);
        }
        usvg::Node::Text(text) => {
            render_group(text.flattened(), ctx, transform, surface);
        }
    }
}

fn render_group(
    group: &usvg::Group,
    ctx: &Context,
    transform: tiny_skia::Transform,
    surface: &mut Surface<'_>,
) -> Option<()> {
    let transform = transform.pre_concat(group.transform());

    if !group.should_isolate() {
        render_nodes(group, ctx, transform, surface);
        return Some(());
    }

    let rest = if group.filters().is_empty() {
        tiny_skia::Transform::identity()
    } else {
        let sx = transform.sx.hypot(transform.ky);
        let sy = transform.kx.hypot(transform.sy);
        tiny_skia::Transform::from_row(
            transform.sx / sx,
            transform.ky / sx,
            transform.kx / sy,
            transform.sy / sy,
            0.0,
            0.0,
        )
    };
    let inv_rest = rest.invert()?;

    let layer_ctx = Context {
        max_bbox: ctx.max_bbox.to_rect().transform(inv_rest)?.round_out()?,
        needed_bbox: ctx.needed_bbox.to_rect().transform(inv_rest)?.round_out()?,
    };
    let (layer, ibbox) = render_layer(group, &layer_ctx, inv_rest.pre_concat(transform))?;

    composite_transformed(
        surface,
        &layer,
        ibbox.x(),
        ibbox.y(),
        Affine::from_transform(rest),
        f64::from(group.opacity().get()),
        group.blend_mode(),
    );

    Some(())
}

/// Renders an isolated group into a new layer, returning it and its position.
fn render_layer(
    group: &usvg::Group,
    ctx: &Context,
    transform: tiny_skia::Transform,
) -> Option<(Layer, tiny_skia::IntRect)> {
    let bbox = group.layer_bounding_box()?.transform(transform)?;

    let mut ibbox = if group.filters().is_empty() {
        tiny_skia::IntRect::from_xywh(
            (bbox.x().floor() as i32).checked_sub(2)?,
            (bbox.y().floor() as i32).checked_sub(2)?,
            (bbox.width().ceil() as u32).checked_add(4)?,
            (bbox.height().ceil() as u32).checked_add(4)?,
        )?
    } else {
        let bbox = tiny_skia::IntRect::from_xywh(
            bbox.x().floor() as i32,
            bbox.y().floor() as i32,
            bbox.width().ceil().max(1.0) as u32,
            bbox.height().ceil().max(1.0) as u32,
        )?;
        crate::geom::fit_to_rect(bbox, ctx.max_bbox)?
    };

    if group.filters().is_empty() {
        ibbox = crate::geom::fit_to_rect(ibbox, ctx.needed_bbox)?;
    }

    let shift_ts = {
        let mut dx = bbox.x();
        let mut dy = bbox.y();
        dx -= bbox.x() - ibbox.x() as f32;
        dy -= bbox.y() - ibbox.y() as f32;
        tiny_skia::Transform::from_translate(-dx, -dy)
    };

    let transform = shift_ts.pre_concat(transform);
    let ctx = &Context {
        max_bbox: ctx.max_bbox.translate(-ibbox.x(), -ibbox.y())?,
        needed_bbox: tiny_skia::IntRect::from_xywh(0, 0, ibbox.width(), ibbox.height())?,
    };

    let mut layer = Layer::new(ibbox.width(), ibbox.height())
        .log_none(|| log::warn!("Failed to allocate a group layer for: {:?}.", ibbox))?;

    render_nodes(group, ctx, transform, &mut layer.surface());

    if !group.filters().is_empty() {
        for filter in group.filters() {
            crate::filter::apply(filter, transform, &mut layer);
        }
    }

    if let Some(clip_path) = group.clip_path() {
        crate::clip::apply(clip_path, transform, &mut layer.surface());
    }

    if let Some(mask) = group.mask() {
        crate::mask::apply(mask, ctx, transform, &mut layer);
    }

    Some((layer, ibbox))
}

#[cfg(test)]
mod tests {

    // Derived from https://github.com/servo/servo/issues/42258.
    #[test]
    fn filter_bbox_outside_int_rect() {
        let svg = r#"<svg filter="url(#f)"><filter id="f" x="2em"><feFlood/></filter><path d="M0 0H1e8V1"/></svg>"#;
        let tree =
            usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default())
                .unwrap();
        let mut pixmap = tiny_skia::Pixmap::new(1, 1).unwrap();

        // Just make sure we don't panic.
        crate::render(
            &tree,
            tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
    }
}
