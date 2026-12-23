// Copyright 2017 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

/*!
[resvg](https://github.com/linebender/resvg) is an SVG rendering library.

This fork renders through [risco](https://github.com/jlucaso1/risco)
on the CPU. The pixmap type stays the tiny-skia one for API
compatibility. Rasterization, painting, blending, clipping, masks
and layer compositing run over risco batches and surfaces.
*/

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![allow(clippy::field_reassign_with_default)]
#![allow(clippy::identity_op)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::uninlined_format_args)]
#![allow(clippy::upper_case_acronyms)]
#![allow(clippy::wrong_self_convention)]

pub use risco;
pub use tiny_skia;
pub use usvg;

mod affine;
mod clip;
mod filter;
mod flatten;
mod geom;
mod image;
mod mask;
mod paint;
mod path;
mod raster;
mod render;
mod stroke;
mod surface;

pub(crate) use surface::Surface;

/// Renders a tree into premultiplied RGBA8 bytes through risco.
///
/// `data` must hold exactly `width * height * 4` bytes. Returns
/// false without touching `data` when the size does not match.
pub fn render_rgba(
    tree: &usvg::Tree,
    transform: tiny_skia::Transform,
    data: &mut [u8],
    width: u32,
    height: u32,
) -> bool {
    let Some(expected) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
    else {
        return false;
    };
    if data.len() != expected || width == 0 || height == 0 {
        return false;
    }
    let max_bbox = max_filter_bbox(width, height);
    let ctx = render::Context {
        max_bbox,
        needed_bbox: tiny_skia::IntRect::from_xywh(0, 0, width, height).unwrap(),
    };
    let mut surface = Surface::new(data, width, height);
    render::render_nodes(tree.root(), &ctx, transform, &mut surface);
    true
}

/// Renders a tree onto the pixmap.
///
/// `transform` will be used as a root transform.
/// Can be used to position SVG inside the `pixmap`.
///
/// The produced content is in the sRGB color space.
pub fn render(
    tree: &usvg::Tree,
    transform: tiny_skia::Transform,
    pixmap: &mut tiny_skia::PixmapMut,
) {
    let max_bbox = max_filter_bbox(pixmap.width(), pixmap.height());

    let ctx = render::Context {
        max_bbox,
        needed_bbox: tiny_skia::IntRect::from_xywh(0, 0, pixmap.width(), pixmap.height()).unwrap(),
    };
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut surface = Surface::new(pixmap.data_mut(), width, height);
    render::render_nodes(tree.root(), &ctx, transform, &mut surface);
}

/// Renders a node onto the pixmap.
///
/// `transform` will be used as a root transform.
/// Can be used to position SVG inside the `pixmap`.
///
/// The expected pixmap size can be retrieved from `usvg::Node::abs_layer_bounding_box()`.
///
/// Returns `None` when `node` has a zero size.
///
/// The produced content is in the sRGB color space.
pub fn render_node(
    node: &usvg::Node,
    mut transform: tiny_skia::Transform,
    pixmap: &mut tiny_skia::PixmapMut,
) -> Option<()> {
    let bbox = node.abs_layer_bounding_box()?;

    let max_bbox = max_filter_bbox(pixmap.width(), pixmap.height());

    transform = transform.pre_translate(-bbox.x(), -bbox.y());

    let ctx = render::Context {
        max_bbox,
        needed_bbox: tiny_skia::IntRect::from_xywh(0, 0, pixmap.width(), pixmap.height()).unwrap(),
    };
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut surface = Surface::new(pixmap.data_mut(), width, height);
    render::render_node(node, &ctx, transform, &mut surface);

    Some(())
}

pub(crate) fn render_tree_into(
    tree: &usvg::Tree,
    transform: tiny_skia::Transform,
    surface: &mut Surface<'_>,
) {
    let (width, height) = (surface.width(), surface.height());
    let ctx = render::Context {
        max_bbox: max_filter_bbox(width, height),
        needed_bbox: tiny_skia::IntRect::from_xywh(0, 0, width, height).unwrap(),
    };
    render::render_nodes(tree.root(), &ctx, transform, surface);
}

pub(crate) trait OptionLog {
    fn log_none<F: FnOnce()>(self, f: F) -> Self;
}

impl<T> OptionLog for Option<T> {
    #[inline]
    fn log_none<F: FnOnce()>(self, f: F) -> Self {
        self.or_else(|| {
            f();
            None
        })
    }
}

fn max_filter_bbox(width: u32, height: u32) -> tiny_skia::IntRect {
    tiny_skia::IntRect::from_xywh(
        i32::try_from(width).unwrap_or(i32::MAX).saturating_mul(-2),
        i32::try_from(height).unwrap_or(i32::MAX).saturating_mul(-2),
        width.saturating_mul(5),
        height.saturating_mul(5),
    )
    .unwrap_or_else(|| {
        tiny_skia::IntRect::from_ltrb(i32::MIN / 2, i32::MIN / 2, i32::MAX / 2, i32::MAX / 2)
            .unwrap()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn max_filter_bbox_is_clamped() {
        let bbox = super::max_filter_bbox(u32::MAX, u32::MAX);
        assert_eq!(bbox.left(), i32::MIN / 2);
        assert_eq!(bbox.top(), i32::MIN / 2);
        assert_eq!(bbox.right(), i32::MAX / 2);
        assert_eq!(bbox.bottom(), i32::MAX / 2);
    }

    #[test]
    fn solid_rect_renders_via_rgba_api() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect x="1" y="1" width="2" height="2" fill="#ff0000"/></svg>"##;
        let tree =
            usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default())
                .unwrap();
        let mut data = vec![0u8; 4 * 4 * 4];
        assert!(super::render_rgba(
            &tree,
            tiny_skia::Transform::identity(),
            &mut data,
            4,
            4
        ));
        let px = |x: usize, y: usize| {
            let i = (y * 4 + x) * 4;
            [data[i], data[i + 1], data[i + 2], data[i + 3]]
        };
        assert_eq!(px(1, 1), [255, 0, 0, 255]);
        assert_eq!(px(2, 2), [255, 0, 0, 255]);
        assert_eq!(px(0, 0), [0, 0, 0, 0]);
        assert_eq!(px(3, 3), [0, 0, 0, 0]);
    }
}
