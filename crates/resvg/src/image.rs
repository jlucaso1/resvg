// Copyright 2018 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::surface::{Layer, Surface, composite_over};

pub fn render(image: &usvg::Image, transform: usvg::Transform, surface: &mut Surface<'_>) {
    if !image.is_visible() {
        return;
    }
    render_inner(image.kind(), transform, image.rendering_mode(), surface);
}

pub fn render_inner(
    image_kind: &usvg::ImageKind,
    transform: usvg::Transform,
    rendering_mode: usvg::ImageRendering,
    surface: &mut Surface<'_>,
) {
    match image_kind {
        usvg::ImageKind::SVG(tree) => {
            render_vector(tree, transform, surface);
        }
        #[cfg(feature = "raster-images")]
        _ => {
            raster_images::render_raster(image_kind, transform, rendering_mode, surface);
        }
        #[cfg(not(feature = "raster-images"))]
        _ => {
            log::warn!("Images decoding was disabled by a build feature.");
        }
    }
}

fn render_vector(tree: &usvg::Tree, transform: usvg::Transform, surface: &mut Surface<'_>) {
    let Some(mut layer) = Layer::new(surface.width(), surface.height()) else {
        return;
    };
    crate::render_tree_into(tree, transform, &mut layer.surface());
    composite_over(
        surface,
        &layer.data,
        layer.width,
        layer.height,
        0,
        0,
        1.0,
        usvg::BlendMode::Normal,
    );
}

#[cfg(feature = "raster-images")]
mod raster_images {
    use crate::OptionLog;
    use crate::affine::Affine;
    use crate::flatten::Subpath;
    use crate::paint::{Paint, Sampling, Tile};
    use crate::raster::fill_polygons_sampled;
    use crate::surface::Surface;
    use std::io::Cursor;
    use usvg::ImageRendering;

    fn premultiply_rgba(data: &[u8]) -> Vec<u8> {
        let mut out = data.to_vec();
        for px in out.chunks_exact_mut(4) {
            let a = f64::from(px[3]) / 255.0;
            for c in &mut px[..3] {
                *c = (f64::from(*c) * a + 0.5) as u8;
            }
        }
        out
    }

    fn decode_raster(image: &usvg::ImageKind) -> Option<Tile> {
        match image {
            usvg::ImageKind::SVG(_) => None,
            usvg::ImageKind::JPEG(data) => {
                decode_jpeg(data).log_none(|| log::warn!("Failed to decode a JPEG image."))
            }
            usvg::ImageKind::PNG(data) => {
                decode_png(data).log_none(|| log::warn!("Failed to decode a PNG image."))
            }
            usvg::ImageKind::GIF(data) => {
                decode_gif(data).log_none(|| log::warn!("Failed to decode a GIF image."))
            }
            usvg::ImageKind::WEBP(data) => {
                decode_webp(data).log_none(|| log::warn!("Failed to decode a WebP image."))
            }
        }
    }

    fn decode_png(data: &[u8]) -> Option<Tile> {
        let pixmap = crate::Pixmap::decode_png(data).ok()?;
        Some(Tile::from_premultiplied(
            pixmap.data(),
            pixmap.width(),
            pixmap.height(),
        ))
    }

    fn decode_jpeg(data: &[u8]) -> Option<Tile> {
        use zune_jpeg::zune_core::colorspace::ColorSpace;
        use zune_jpeg::zune_core::options::DecoderOptions;

        let cursor = Cursor::new(data);
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(cursor, options);
        decoder.decode_headers().ok()?;
        let output_cs = decoder.output_colorspace()?;

        let img_data = {
            let data = decoder.decode().ok()?;
            match output_cs {
                ColorSpace::RGBA => data,
                _ => return None,
            }
        };

        let info = decoder.info()?;

        Some(Tile {
            data: img_data,
            width: info.width as u32,
            height: info.height as u32,
        })
    }

    fn decode_gif(data: &[u8]) -> Option<Tile> {
        let mut decoder = gif::DecodeOptions::new();
        decoder.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = decoder.read_info(data).ok()?;
        let first_frame = decoder.read_next_frame().ok()??;

        Some(Tile {
            data: premultiply_rgba(&first_frame.buffer),
            width: u32::from(first_frame.width),
            height: u32::from(first_frame.height),
        })
    }

    fn decode_webp(data: &[u8]) -> Option<Tile> {
        let mut decoder = image_webp::WebPDecoder::new(Cursor::new(data)).ok()?;
        let (w, h) = decoder.dimensions();
        if decoder.has_alpha() {
            let mut buf = vec![0; decoder.output_buffer_size()?];
            decoder.read_image(&mut buf).ok()?;
            Some(Tile {
                data: premultiply_rgba(&buf),
                width: w,
                height: h,
            })
        } else {
            let mut rgb = vec![0; decoder.output_buffer_size()?];
            decoder.read_image(&mut rgb).ok()?;
            let mut rgba = Vec::with_capacity(rgb.len() / 3 * 4);
            for px in rgb.chunks_exact(3) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            Some(Tile {
                data: rgba,
                width: w,
                height: h,
            })
        }
    }

    pub(crate) fn render_raster(
        image: &usvg::ImageKind,
        transform: usvg::Transform,
        rendering_mode: usvg::ImageRendering,
        surface: &mut Surface<'_>,
    ) -> Option<()> {
        let tile = decode_raster(image)?;
        let mut sampling = match rendering_mode {
            ImageRendering::OptimizeQuality | ImageRendering::HighQuality => Sampling::Bicubic,
            ImageRendering::Smooth => Sampling::Bilinear,
            ImageRendering::OptimizeSpeed
            | ImageRendering::CrispEdges
            | ImageRendering::Pixelated => Sampling::Nearest,
        };

        let ts = Affine::from_transform(transform);
        let inv = Affine::from_transform(transform.invert()?);
        let (w, h) = (f64::from(tile.width), f64::from(tile.height));
        let rect = Subpath {
            points: vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)],
            closed: true,
        };
        let device_rect = Subpath {
            points: rect.points.iter().map(|&p| ts.apply(p.0, p.1)).collect(),
            closed: true,
        };
        if crate::paint::is_translation_only(inv) {
            sampling = Sampling::Nearest;
        }
        let paint = Paint::Image {
            tile,
            inv,
            sampling,
        };
        let (width, height) = (surface.width(), surface.height());
        fill_polygons_sampled(
            surface.data_mut(),
            width,
            height,
            &[device_rect],
            usvg::FillRule::NonZero,
            true,
            &paint,
        );
        Some(())
    }
}
