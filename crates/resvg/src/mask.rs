// Copyright 2019 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::affine::Affine;
use crate::flatten::Subpath;
use crate::paint::Paint;
use crate::raster::fill_polygons;
use crate::render::Context;
use crate::surface::{Layer, apply_alpha_mask, apply_luminance_mask};

pub fn apply(
    mask: &usvg::Mask,
    ctx: &Context,
    transform: tiny_skia::Transform,
    target: &mut Layer,
) {
    if mask.root().children().is_empty() {
        target.surface().zero();
        return;
    }

    let Some(mut mask_layer) = Layer::new(target.width, target.height) else {
        return;
    };

    {
        crate::render::render_nodes(mask.root(), ctx, transform, &mut mask_layer.surface());

        // Clip the mask by its region rectangle.
        let rect = mask.rect().to_rect();
        let ts = Affine::from_transform(transform);
        let corners = [
            (f64::from(rect.x()), f64::from(rect.y())),
            (f64::from(rect.right()), f64::from(rect.y())),
            (f64::from(rect.right()), f64::from(rect.bottom())),
            (f64::from(rect.x()), f64::from(rect.bottom())),
        ];
        let region = Subpath {
            points: corners.iter().map(|&p| ts.apply(p.0, p.1)).collect(),
            closed: true,
        };
        let mut region_layer = match Layer::new(target.width, target.height) {
            Some(l) => l,
            None => return,
        };
        let mut batch = risco::Batch::default();
        fill_polygons(
            &mut batch,
            &[region],
            usvg::FillRule::NonZero,
            true,
            target.width,
            target.height,
            &Paint::Solid([255, 255, 255, 255]),
        );
        region_layer.surface().draw_batch(&batch);
        let alphas: Vec<u8> = region_layer.data.chunks_exact(4).map(|px| px[3]).collect();
        apply_alpha_mask(&mut mask_layer.surface(), &alphas);
    }

    if let Some(nested) = mask.mask() {
        self::apply(nested, ctx, transform, target);
    }

    if mask.kind() == usvg::MaskType::Luminance
        && mask.color_interpolation() == usvg::ColorInterpolation::LinearRGB
    {
        into_linear_rgb(&mut mask_layer.data);
    }

    match mask.kind() {
        usvg::MaskType::Luminance => {
            apply_luminance_mask(&mut target.surface(), &mask_layer.data);
        }
        usvg::MaskType::Alpha => {
            let alphas: Vec<u8> = mask_layer.data.chunks_exact(4).map(|px| px[3]).collect();
            apply_alpha_mask(&mut target.surface(), &alphas);
        }
    }
}

fn into_linear_rgb(data: &mut [u8]) {
    for px in data.chunks_exact_mut(4) {
        let a = f32::from(px[3]) / 255.0;
        if a <= 0.0 {
            continue;
        }
        for c in px[..3].iter_mut() {
            let idx = (f32::from(*c) / a + 0.5) as u8 as usize;
            *c = (f32::from(SRGB_TO_LINEAR_RGB_TABLE[idx]) * a + 0.5) as u8;
        }
    }
}

/// Precomputed sRGB to LinearRGB table.
///
/// ```text
/// if (C_srgb <= 0.04045)
///     C_lin = C_srgb / 12.92;
///  else
///     C_lin = pow((C_srgb + 0.055) / 1.055, 2.4);
/// ```
#[rustfmt::skip]
const SRGB_TO_LINEAR_RGB_TABLE: &[u8; 256] = &[
    0,   0,   0,   0,   0,   0,  0,    1,   1,   1,   1,   1,   1,   1,   1,   1,
    1,   1,   2,   2,   2,   2,  2,    2,   2,   2,   3,   3,   3,   3,   3,   3,
    4,   4,   4,   4,   4,   5,  5,    5,   5,  6,   6,   6,   6,   7,   7,   7,
    8,   8,   8,   8,   9,   9,  9,   10,  10,  10,  11,  11,  12,  12,  12,  13,
    13,  13,  14,  14,  15,  15,  16,  16,  17,  17,  17,  18,  18,  19,  19,  20,
    20,  21,  22,  22,  23,  23,  24,  24,  25,  25,  26,  27,  27,  28,  29,  29,
    30,  30,  31,  32,  32,  33,  34,  35,  35,  36,  37,  37,  38,  39,  40,  41,
    41,  42,  43,  44,  45,  45,  46,  47,  48,  49,  50,  51,  51,  52,  53,  54,
    55,  56,  57,  58,  59,  60,  61,  62,  63,  64,  65,  66,  67,  68,  69,  70,
    71,  72,  73,  74,  76,  77,  78,  79,  80,  81,  82,  84,  85,  86,  87,  88,
    90,  91,  92,  93,  95,  96,  97,  99, 100, 101, 103, 104, 105, 107, 108, 109,
    111, 112, 114, 115, 116, 118, 119, 121, 122, 124, 125, 127, 128, 130, 131, 133,
    134, 136, 138, 139, 141, 142, 144, 146, 147, 149, 151, 152, 154, 156, 157, 159,
    161, 163, 164, 166, 168, 170, 171, 173, 175, 177, 179, 181, 183, 184, 186, 188,
    190, 192, 194, 196, 198, 200, 202, 204, 206, 208, 210, 212, 214, 216, 218, 220,
    222, 224, 226, 229, 231, 233, 235, 237, 239, 242, 244, 246, 248, 250, 253, 255,
];
