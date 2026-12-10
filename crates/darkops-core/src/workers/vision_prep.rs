use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::GenericImageView;
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::error::{AppError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedVisionImage {
    pub width: u32,
    pub height: u32,
    pub media_type: String,
    pub base64_data: String,
}

/// Open a local image, resize proportionally with Lanczos3 ONLY when its longest
/// edge exceeds `max_px` (defaults to 512 if 0), encode as JPEG in memory, and
/// return base64 data ready for Multimodal Vision APIs.
pub fn prepare_image_for_vision(path: &Path, max_px: u32) -> Result<PreparedVisionImage> {
    let max_edge = if max_px == 0 { 512 } else { max_px };

    let img = image::open(path).map_err(|e| AppError::Worker {
        worker: "vision_prep".to_string(),
        message: format!("Falha ao abrir imagem '{}': {e}", path.display()),
    })?;

    let (orig_w, orig_h) = img.dimensions();
    let resized = if orig_w > max_edge || orig_h > max_edge {
        img.resize(max_edge, max_edge, FilterType::Lanczos3)
    } else {
        img
    };

    let rgb = resized.to_rgb8();
    let (width, height) = rgb.dimensions();

    let mut buffer: Vec<u8> = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut buffer, 85);
    encoder.encode_image(&rgb).map_err(|e| AppError::Worker {
        worker: "vision_prep".to_string(),
        message: format!("Falha ao codificar imagem JPEG para Vision: {e}"),
    })?;

    let base64_data = STANDARD.encode(&buffer);

    Ok(PreparedVisionImage {
        width,
        height,
        media_type: "image/jpeg".to_string(),
        base64_data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb};
    use tempfile::TempDir;

    #[test]
    fn resizes_large_png_proportionally_to_512px_jpeg_base64() {
        let tmp = TempDir::new().unwrap();
        let img_path = tmp.path().join("sample_1200x800.png");

        let img: ImageBuffer<Rgb<u8>, Vec<u8>> =
            ImageBuffer::from_fn(1200, 800, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, 40]));
        img.save(&img_path).unwrap();

        let prepared = prepare_image_for_vision(&img_path, 512).unwrap();

        assert_eq!(prepared.width, 512);
        assert_eq!(prepared.height, 341);
        assert_eq!(prepared.media_type, "image/jpeg");
        assert!(!prepared.base64_data.is_empty());

        let decoded = STANDARD.decode(&prepared.base64_data).unwrap();
        assert!(decoded.len() > 100);
        // JPEG SOI marker
        assert_eq!(&decoded[0..2], &[0xFF, 0xD8]);

        let reopened = image::load_from_memory(&decoded).unwrap();
        assert_eq!(reopened.dimensions(), (512, 341));
    }

    #[test]
    fn keeps_small_image_dimensions_unchanged() {
        let tmp = TempDir::new().unwrap();
        let img_path = tmp.path().join("small_300x200.png");

        let img: ImageBuffer<Rgb<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(300, 200, Rgb([10, 20, 30]));
        img.save(&img_path).unwrap();

        let prepared = prepare_image_for_vision(&img_path, 512).unwrap();
        assert_eq!(prepared.width, 300);
        assert_eq!(prepared.height, 200);
        assert_eq!(prepared.media_type, "image/jpeg");
    }
}
