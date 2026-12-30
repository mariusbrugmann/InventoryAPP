use std::io::Cursor;

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{imageops::FilterType, DynamicImage, ImageReader, Limits};

const MAX_DATA_URL_BYTES: usize = 12 * 1024 * 1024;
const MAX_SIDE: u32 = 6000;
const MAX_DECODE_BYTES: u64 = 160 * 1024 * 1024;
/// About 48 mm of paper.
const MAX_HEIGHT: u32 = 384;

/// One bit per dot, rows padded to whole bytes, 1 = black.
pub struct Raster {
    pub stride: usize,
    pub bits: Vec<u8>,
}

/// `None` for anything that is not a reasonably sized PNG or JPEG data URL.
pub fn raster(data_url: &str, max_width: usize) -> Option<Raster> {
    let image = decode(data_url)?;
    let max_width = u32::try_from(max_width).ok()?;
    let image = if image.width() > max_width || image.height() > MAX_HEIGHT {
        image.resize(max_width, MAX_HEIGHT, FilterType::Triangle)
    } else {
        image
    };
    Some(dither(&image))
}

fn decode(data_url: &str) -> Option<DynamicImage> {
    if data_url.len() > MAX_DATA_URL_BYTES {
        return None;
    }
    let (kind, payload) = data_url.strip_prefix("data:image/")?.split_once(";base64,")?;
    if !matches!(kind, "png" | "jpeg" | "jpg") {
        return None;
    }
    let bytes = STANDARD.decode(payload.trim()).ok()?;
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    reader.decode().ok()
}

/// Floyd-Steinberg over the image composited onto white paper.
fn dither(image: &DynamicImage) -> Raster {
    let rgba = image.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let mut grey: Vec<f32> = rgba
        .pixels()
        .map(|p| {
            let [r, g, b, a] = p.0.map(f32::from);
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            255.0 + (luma - 255.0) * a / 255.0
        })
        .collect();
    let stride = w.div_ceil(8);
    let mut bits = vec![0u8; stride * h];
    for y in 0..h {
        for x in 0..w {
            let old = grey[y * w + x];
            let black = old < 128.0;
            if black {
                bits[y * stride + x / 8] |= 0x80 >> (x % 8);
            }
            let error = old - if black { 0.0 } else { 255.0 };
            let mut spread = |dx: isize, dy: usize, share: f32| {
                let (nx, ny) = (x as isize + dx, y + dy);
                if nx >= 0 && (nx as usize) < w && ny < h {
                    grey[ny * w + nx as usize] += error * share / 16.0;
                }
            };
            spread(1, 0, 7.0);
            spread(-1, 1, 3.0);
            spread(0, 1, 5.0);
            spread(1, 1, 1.0);
        }
    }
    Raster { stride, bits }
}
