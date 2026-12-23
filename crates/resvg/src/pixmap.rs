// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Owned and borrowed premultiplied RGBA8 pixel buffers.

use std::io::Cursor;
use std::path::Path;

/// Bytes per pixel in a premultiplied RGBA8 buffer.
pub const BYTES_PER_PIXEL: usize = 4;

fn premultiply_u8(c: u8, a: u8) -> u8 {
    let prod = u32::from(c) * u32::from(a) + 128;
    ((prod + (prod >> 8)) >> 8) as u8
}

fn demultiply_pixel(px: &mut [u8]) {
    let alpha = px[3];
    if alpha == 255 {
        return;
    }
    let a = f64::from(alpha) / 255.0;
    for c in &mut px[..3] {
        *c = (f64::from(*c) / a + 0.5) as u8;
    }
}

fn encode_png_bytes(data: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(data).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn data_len_for_size(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    let bytes_per_pixel = BYTES_PER_PIXEL as i32;
    let row_bytes = i32::try_from(width).ok()?.checked_mul(bytes_per_pixel)?;
    let row_bytes = row_bytes as usize;
    let last_rows = ((height - 1) as usize).checked_mul(row_bytes)?;
    let last_row = (width as usize).checked_mul(BYTES_PER_PIXEL)?;
    last_rows.checked_add(last_row)
}

/// An owned premultiplied RGBA8 buffer.
#[derive(Clone)]
pub struct Pixmap {
    data: Vec<u8>,
    width: u32,
    height: u32,
}

impl Pixmap {
    /// Creates a zero-filled pixmap. Returns `None` for a zero size
    /// or a size whose storage length does not fit.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let len = data_len_for_size(width, height)?;
        Some(Pixmap {
            data: vec![0; len],
            width,
            height,
        })
    }

    /// Returns the width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Returns the height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Returns the premultiplied RGBA8 data.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Returns mutable premultiplied RGBA8 data.
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// Consumes the pixmap and returns its data.
    pub fn take(self) -> Vec<u8> {
        self.data
    }

    /// Returns a mutable view of the pixmap data.
    pub fn as_mut(&mut self) -> PixmapMut<'_> {
        PixmapMut {
            data: &mut self.data,
            width: self.width,
            height: self.height,
        }
    }

    /// Returns a read-only view of the pixmap data.
    pub fn as_ref(&self) -> PixmapRef<'_> {
        PixmapRef {
            data: &self.data,
            width: self.width,
            height: self.height,
        }
    }

    /// Fills the pixmap with a straight RGBA8 color.
    pub fn fill(&mut self, color: [u8; 4]) {
        let a = color[3];
        let px = [
            premultiply_u8(color[0], a),
            premultiply_u8(color[1], a),
            premultiply_u8(color[2], a),
            a,
        ];
        for p in self.data.chunks_exact_mut(BYTES_PER_PIXEL) {
            p.copy_from_slice(&px);
        }
    }

    /// Copies the given rectangle out of the pixmap.
    /// Returns `None` when the rectangle is outside the pixmap.
    pub fn clone_rect(&self, rect: usvg::IntRect) -> Option<Pixmap> {
        let (x0, y0) = (rect.x(), rect.y());
        if x0 < 0
            || y0 < 0
            || (x0 as u32).checked_add(rect.width())? > self.width
            || (y0 as u32).checked_add(rect.height())? > self.height
        {
            return None;
        }

        let mut out = Pixmap::new(rect.width(), rect.height())?;
        let src_stride = self.width as usize * BYTES_PER_PIXEL;
        let dst_stride = rect.width() as usize * BYTES_PER_PIXEL;
        for row in 0..rect.height() as usize {
            let src = (y0 as usize + row) * src_stride + x0 as usize * BYTES_PER_PIXEL;
            let dst = row * dst_stride;
            out.data[dst..dst + dst_stride].copy_from_slice(&self.data[src..src + dst_stride]);
        }
        Some(out)
    }

    /// Encodes the pixmap as PNG bytes. The demultiplied copy stays
    /// alive next to the pixmap for the duration of the encode.
    pub fn encode_png(&self) -> Result<Vec<u8>, String> {
        let mut demultiplied = self.data.clone();
        for px in demultiplied.chunks_exact_mut(BYTES_PER_PIXEL) {
            demultiply_pixel(px);
        }
        encode_png_bytes(&demultiplied, self.width, self.height)
    }

    /// Encodes the pixmap as PNG bytes, demultiplying the owned
    /// buffer in place. The bytes match `encode_png` on the same
    /// pixmap, and no second full-size buffer is allocated.
    pub fn encode_png_owned(mut self) -> Result<Vec<u8>, String> {
        for px in self.data.chunks_exact_mut(BYTES_PER_PIXEL) {
            demultiply_pixel(px);
        }
        encode_png_bytes(&self.data, self.width, self.height)
    }

    /// Saves the pixmap as a PNG file.
    pub fn save_png<P: AsRef<Path>>(&self, path: P) -> Result<(), String> {
        let data = self.encode_png()?;
        std::fs::write(path, data).map_err(|e| e.to_string())
    }

    /// Saves the pixmap as a PNG file, demultiplying the owned
    /// buffer in place. The file bytes match `save_png` on the
    /// same pixmap, and no second full-size buffer is allocated.
    pub fn save_png_owned<P: AsRef<Path>>(self, path: P) -> Result<(), String> {
        let data = self.encode_png_owned()?;
        std::fs::write(path, data).map_err(|e| e.to_string())
    }

    /// Decodes PNG data into a premultiplied pixmap.
    /// Only 8-bit images are supported. Indexed PNGs are not supported.
    pub fn decode_png(data: &[u8]) -> Result<Pixmap, String> {
        let mut decoder = png::Decoder::new(Cursor::new(data));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let output_buffer_size = reader
            .output_buffer_size()
            .ok_or_else(|| "PNG image is too big".to_string())?;
        let mut img_data = vec![0; output_buffer_size];
        let info = reader
            .next_frame(&mut img_data)
            .map_err(|e| e.to_string())?;

        if info.bit_depth != png::BitDepth::Eight {
            return Err("unsupported bit depth".to_string());
        }

        let (width, height) = (info.width, info.height);
        let data_len =
            data_len_for_size(width, height).ok_or_else(|| "image is too big".to_string())?;

        img_data = match info.color_type {
            png::ColorType::Rgb => {
                let mut rgba_data = Vec::with_capacity(data_len);
                for rgb in img_data.chunks(3) {
                    rgba_data.push(rgb[0]);
                    rgba_data.push(rgb[1]);
                    rgba_data.push(rgb[2]);
                    rgba_data.push(255);
                }
                rgba_data
            }
            png::ColorType::Rgba => img_data,
            png::ColorType::Grayscale => {
                let mut rgba_data = Vec::with_capacity(data_len);
                for gray in img_data {
                    rgba_data.push(gray);
                    rgba_data.push(gray);
                    rgba_data.push(gray);
                    rgba_data.push(255);
                }
                rgba_data
            }
            png::ColorType::GrayscaleAlpha => {
                let mut rgba_data = Vec::with_capacity(data_len);
                for slice in img_data.chunks(2) {
                    let gray = slice[0];
                    let alpha = slice[1];
                    rgba_data.push(gray);
                    rgba_data.push(gray);
                    rgba_data.push(gray);
                    rgba_data.push(alpha);
                }
                rgba_data
            }
            png::ColorType::Indexed => {
                return Err("indexed PNG is not supported".to_string());
            }
        };

        let mut pixmap = Pixmap {
            data: img_data,
            width,
            height,
        };
        for px in pixmap.data.chunks_exact_mut(BYTES_PER_PIXEL) {
            let a = px[3];
            px[0] = premultiply_u8(px[0], a);
            px[1] = premultiply_u8(px[1], a);
            px[2] = premultiply_u8(px[2], a);
        }
        Ok(pixmap)
    }
}

impl std::fmt::Debug for Pixmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pixmap")
            .field("data", &"...")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

/// A read-only view over premultiplied RGBA8 data.
pub struct PixmapRef<'a> {
    data: &'a [u8],
    width: u32,
    height: u32,
}

impl<'a> PixmapRef<'a> {
    /// Returns the width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Returns the height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Returns the premultiplied RGBA8 data.
    pub fn data(&self) -> &[u8] {
        self.data
    }
}

impl std::fmt::Debug for PixmapRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PixmapRef")
            .field("data", &"...")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

/// A mutable view over premultiplied RGBA8 data.
pub struct PixmapMut<'a> {
    data: &'a mut [u8],
    width: u32,
    height: u32,
}

impl<'a> PixmapMut<'a> {
    /// Creates a mutable view. Returns `None` for a zero size or
    /// when `data` is shorter than the required length.
    pub fn from_bytes(data: &'a mut [u8], width: u32, height: u32) -> Option<Self> {
        let data_len = data_len_for_size(width, height)?;
        if data.len() < data_len {
            return None;
        }
        Some(PixmapMut {
            data,
            width,
            height,
        })
    }

    /// Returns the width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Returns the height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Returns the premultiplied RGBA8 data.
    pub fn data(&self) -> &[u8] {
        self.data
    }

    /// Returns mutable premultiplied RGBA8 data.
    pub fn data_mut(&mut self) -> &mut [u8] {
        self.data
    }
}

impl std::fmt::Debug for PixmapMut<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PixmapMut")
            .field("data", &"...")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random_pixmap(w: u32, h: u32, opaque: bool) -> Pixmap {
        let mut pixmap = Pixmap::new(w, h).unwrap();
        let mut state = 0x1234_5678u32;
        let mut next = move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        };
        for px in pixmap.data_mut().chunks_exact_mut(4) {
            px[0] = next();
            px[1] = next();
            px[2] = next();
            px[3] = if opaque { 255 } else { next() };
        }
        pixmap
    }

    #[test]
    fn owned_encode_matches_borrowed_encode_byte_for_byte() {
        let pixmap = random_pixmap(37, 23, false);
        let borrowed = pixmap.encode_png().unwrap();
        let owned = pixmap.clone().encode_png_owned().unwrap();
        assert_eq!(owned, borrowed);
    }

    #[test]
    fn owned_encode_roundtrips_opaque_pixels() {
        let pixmap = random_pixmap(150, 150, true);
        let encoded = pixmap.clone().encode_png_owned().unwrap();
        let decoded = Pixmap::decode_png(&encoded).unwrap();
        assert_eq!(decoded.data(), pixmap.data());
    }
}
