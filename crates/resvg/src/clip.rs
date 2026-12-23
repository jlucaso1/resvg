// Copyright 2019 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::render::Context;
use crate::surface::{Layer, Surface, apply_alpha_mask, composite_over};

pub fn apply(clip: &usvg::ClipPath, transform: tiny_skia::Transform, target: &mut Surface<'_>) {
    let Some(mut clip_layer) = Layer::new(target.width(), target.height()) else {
        return;
    };

    draw_children(
        clip.root(),
        transform.pre_concat(clip.transform()),
        &mut clip_layer.surface(),
    );

    if let Some(nested) = clip.clip_path() {
        apply(nested, transform, target);
    }

    let alphas: Vec<u8> = clip_layer.data.chunks_exact(4).map(|px| px[3]).collect();
    apply_alpha_mask(target, &alphas);
}

fn draw_children(parent: &usvg::Group, transform: tiny_skia::Transform, surface: &mut Surface<'_>) {
    for child in parent.children() {
        match child {
            usvg::Node::Path(path) => {
                if !path.is_visible() {
                    continue;
                }
                let ctx = Context {
                    max_bbox: tiny_skia::IntRect::from_xywh(0, 0, 1, 1).unwrap(),
                    needed_bbox: tiny_skia::IntRect::from_xywh(0, 0, 1, 1).unwrap(),
                };
                let _ = crate::path::fill_path(path, &ctx, transform, surface);
            }
            usvg::Node::Text(text) => {
                draw_children(text.flattened(), transform, surface);
            }
            usvg::Node::Group(group) => {
                let transform = transform.pre_concat(group.transform());
                if let Some(clip) = group.clip_path() {
                    clip_group(group, clip, transform, surface);
                } else {
                    draw_children(group, transform, surface);
                }
            }
            _ => {}
        }
    }
}

fn clip_group(
    children: &usvg::Group,
    clip: &usvg::ClipPath,
    transform: tiny_skia::Transform,
    surface: &mut Surface<'_>,
) {
    let Some(mut clip_layer) = Layer::new(surface.width(), surface.height()) else {
        return;
    };
    draw_children(children, transform, &mut clip_layer.surface());
    apply(clip, transform, &mut clip_layer.surface());
    composite_over(
        surface,
        &clip_layer.data,
        clip_layer.width,
        clip_layer.height,
        0,
        0,
        1.0,
        usvg::BlendMode::Normal,
    );
}
