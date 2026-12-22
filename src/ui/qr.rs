//! Crisp QR code element for bot bind/recovery dialogs.
//!
//! Encodes data with the pure-Rust `qrcode` crate, draws a four-module white quiet
//! zone, and caches the resulting raster pixels in a small thread-local LRU. The
//! image is drawn with nearest-neighbour sampling so module edges stay sharp.

use std::cell::RefCell;

use qrcode::QrCode;
use rune::{Color, El, ImageFilter, Pixels, SurfaceFit, el, text};

use crate::theme::ZCodeTokens;

const QUIET_ZONE_MODULES: usize = 4;
const MAX_QR_CACHE: usize = 8;

struct CachedQr {
    data: String,
    size_key: u32,
    pixels: Pixels,
}

#[derive(Default)]
struct QrCache {
    entries: Vec<CachedQr>,
}

thread_local! {
    static QR_CACHE: RefCell<QrCache> = RefCell::new(QrCache::default());
}

/// Rasterize `data` into a white-backed square QR image of `pixel_size` pixels.
/// Returns `None` when the data cannot be encoded (for example, too long).
fn qr_rgba(data: &str, pixel_size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let code = QrCode::new(data.as_bytes()).ok()?;
    let modules = code.width();
    if modules == 0 {
        return None;
    }
    let colors = code.to_colors();
    let total_modules = modules + QUIET_ZONE_MODULES * 2;
    let target = pixel_size.max(total_modules as u32);
    let mut rgba = vec![255u8; (target as usize) * (target as usize) * 4];
    for y in 0..target {
        let module_y = (y as usize * total_modules) / target as usize;
        if module_y < QUIET_ZONE_MODULES || module_y >= QUIET_ZONE_MODULES + modules {
            continue;
        }
        let row = module_y - QUIET_ZONE_MODULES;
        for x in 0..target {
            let module_x = (x as usize * total_modules) / target as usize;
            if module_x < QUIET_ZONE_MODULES || module_x >= QUIET_ZONE_MODULES + modules {
                continue;
            }
            let col = module_x - QUIET_ZONE_MODULES;
            if colors[row * modules + col] == qrcode::Color::Dark {
                let offset = ((y as usize) * (target as usize) + (x as usize)) * 4;
                rgba[offset] = 0;
                rgba[offset + 1] = 0;
                rgba[offset + 2] = 0;
                rgba[offset + 3] = 255;
            }
        }
    }
    Some((target, target, rgba))
}

fn cached_qr_pixels(data: &str, size: f32) -> Option<Pixels> {
    let size_key = if size.is_finite() {
        size.max(0.0) as u32
    } else {
        0
    };
    if let Some(pixels) = QR_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let index = cache
            .entries
            .iter()
            .position(|entry| entry.data == data && entry.size_key == size_key)?;
        let entry = cache.entries.remove(index);
        let pixels = entry.pixels.clone();
        cache.entries.insert(0, entry);
        Some(pixels)
    }) {
        return Some(pixels);
    }

    let display_size = if size.is_finite() && size > 0.0 {
        size
    } else {
        160.0
    };
    let pixel_size = display_size.round().max(1.0) as u32;
    let (width, height, rgba) = qr_rgba(data, pixel_size)?;
    let pixels = Pixels::from_rgba(width, height, rgba);
    QR_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache
            .entries
            .retain(|entry| !(entry.data == data && entry.size_key == size_key));
        cache.entries.insert(
            0,
            CachedQr {
                data: data.to_string(),
                size_key,
                pixels: pixels.clone(),
            },
        );
        if cache.entries.len() > MAX_QR_CACHE {
            cache.entries.truncate(MAX_QR_CACHE);
        }
    });
    Some(pixels)
}

/// Build a QR code element displaying `data` at `size` points square.
pub fn view(key: &str, data: &str, size: f32, t: &ZCodeTokens) -> El {
    let display_size = if size.is_finite() && size > 0.0 {
        size
    } else {
        160.0
    };
    if let Some(pixels) = cached_qr_pixels(data, display_size) {
        return el()
            .key(key.to_string())
            .size(display_size, display_size)
            .fill(Color::WHITE)
            .pixels_fit(&pixels, SurfaceFit::Fit)
            .image_filter(ImageFilter::Nearest);
    }
    let ty = t.typography();
    el().key(key.to_string())
        .size(display_size, display_size)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(t.surface)
        .border(0.5, t.border)
        .child(
            text("QR")
                .key(format!("{key}-fallback-label"))
                .font(ty.xs_medium)
                .color(t.foreground_subtle),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_raster_has_white_quiet_zone_and_dark_modules() {
        let (width, height, rgba) = qr_rgba("https://example.com/bind?code=TEST-123", 160)
            .expect("sample QR payload should encode");
        assert_eq!(width, 160);
        assert_eq!(height, 160);
        assert_eq!(rgba.len(), (width * height * 4) as usize);

        for (x, y) in [(0u32, 0u32), (159, 0), (0, 159), (159, 159)] {
            let offset = ((y * width + x) * 4) as usize;
            assert_eq!(&rgba[offset..offset + 4], &[255, 255, 255, 255]);
        }
        assert!(rgba.chunks_exact(4).any(|pixel| pixel == [0, 0, 0, 255]));
        assert!(
            rgba.chunks_exact(4)
                .any(|pixel| pixel == [255, 255, 255, 255])
        );
    }
}
