use std::path::{Path, PathBuf};

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use image::{imageops::FilterType, Rgb, RgbImage};
use serde_json::{json, Value};

use crate::error::{AppError, Result};
use crate::workers::WorkerOutput;

#[derive(Debug, Clone)]
pub struct ThumbOptions {
    pub overlay_text: Option<String>,
    pub badge_text: Option<String>,
    pub width: u32,
    pub height: u32,
    pub bg_path: Option<PathBuf>,
}

impl Default for ThumbOptions {
    fn default() -> Self {
        Self {
            overlay_text: None,
            badge_text: None,
            width: 1280,
            height: 720,
            bg_path: None,
        }
    }
}

/// Native Rust thumbnail generator.
/// Renders a high-contrast modern thumbnail PNG using `image` + `ab_glyph`.
pub fn generate_thumbnail(job_dir: &Path, opts: &ThumbOptions) -> Result<WorkerOutput> {
    let thumbs_dir = job_dir.join("thumbs");
    std::fs::create_dir_all(&thumbs_dir)?;

    let width = opts.width.max(320);
    let height = opts.height.max(180);
    let overlay_text = resolve_overlay_text(job_dir, opts.overlay_text.as_deref());
    let out_path = thumbs_dir.join("thumb_01.png");

    let mut img = if let Some(bg) = opts.bg_path.as_ref().filter(|p| p.is_file()) {
        let opened = image::open(bg).map_err(|e| AppError::Worker {
            worker: "thumb_native".to_string(),
            message: format!("Falha ao abrir imagem de fundo '{}': {e}", bg.display()),
        })?;
        opened
            .resize_exact(width, height, FilterType::Lanczos3)
            .to_rgb8()
    } else {
        render_atmospheric_background(width, height)
    };

    // Dark lower gradient band for headline legibility
    let band_top = ((height as f32) * 0.48) as u32;
    let band_height = height.saturating_sub(band_top).max(1) as f32;
    for y in band_top..height {
        let alpha = ((y - band_top) as f32 / band_height).clamp(0.0, 1.0) * 0.78;
        for x in 0..width {
            let p = img.get_pixel_mut(x, y);
            p[0] = ((p[0] as f32) * (1.0 - alpha)) as u8;
            p[1] = ((p[1] as f32) * (1.0 - alpha)) as u8;
            p[2] = ((p[2] as f32) * (1.0 - alpha) + 2.0 * alpha) as u8;
        }
    }

    // Minimal geometric frame accents
    let margin: i32 = 32;
    let arm: i32 = 42;
    let thickness: i32 = 4;
    let accent = Rgb([163, 230, 53]);
    let w_i = width as i32;
    let h_i = height as i32;

    // Top-left & Bottom-right clean framing lines
    fill_rect(&mut img, margin, margin, arm, thickness, accent);
    fill_rect(&mut img, margin, margin, thickness, arm, accent);
    fill_rect(&mut img, w_i - margin - arm, h_i - margin - thickness, arm, thickness, accent);
    fill_rect(&mut img, w_i - margin - thickness, h_i - margin - arm, thickness, arm, accent);

    // Top channel/category pill
    let badge = opts
        .badge_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("DESTAQUE")
        .chars()
        .take(28)
        .collect::<String>();
    fill_rect(&mut img, 64, 52, 420, 46, Rgb([28, 34, 28]));

    let font = load_system_bold_font();
    let used_ttf = font.is_some();

    if let Some(ref font) = font {
        draw_text(
            &mut img,
            font,
            24.0,
            82,
            63,
            &badge,
            Rgb([163, 230, 53]),
        );

        let wrapped = wrap_text(&overlay_text.to_uppercase(), 20, 3);
        let mut y_cursor = ((height as f32) * 0.52) as i32;
        for line in &wrapped {
            // Heavy drop shadow
            draw_text(&mut img, font, 78.0, 78, y_cursor + 5, line, Rgb([0, 0, 0]));
            draw_text(&mut img, font, 78.0, 74, y_cursor, line, Rgb([245, 242, 232]));
            y_cursor += 92;
        }
    } else {
        // Minimal fallback visual stripe when no system TTF font is installed
        fill_rect(&mut img, 74, ((height as f32) * 0.56) as i32, 640, 14, Rgb([245, 242, 232]));
        fill_rect(&mut img, 74, ((height as f32) * 0.64) as i32, 460, 14, Rgb([163, 230, 53]));
    }

    img.save(&out_path).map_err(|e| AppError::Worker {
        worker: "thumb_native".to_string(),
        message: format!("Falha ao salvar thumbnail '{}': {e}", out_path.display()),
    })?;

    let file_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
    let metrics = json!({
        "width": width,
        "height": height,
        "fallback": !used_ttf,
        "renderer": if used_ttf { "rust_native_ab_glyph" } else { "rust_native_basic" },
        "overlay_text": overlay_text,
        "bytes": file_bytes,
    });

    let meta_path = thumbs_dir.join("thumb_01_meta.json");
    let meta_payload = json!({
        "image": out_path.to_string_lossy(),
        "overlay_text": overlay_text,
        "width": width,
        "height": height,
        "fallback": !used_ttf,
        "renderer": metrics["renderer"],
        "bytes": file_bytes,
    });
    std::fs::write(
        &meta_path,
        serde_json::to_string_pretty(&meta_payload)?,
    )?;

    Ok(WorkerOutput {
        status: "ok".to_string(),
        artifacts: vec![
            out_path.to_string_lossy().to_string(),
            meta_path.to_string_lossy().to_string(),
        ],
        metrics,
        message: Some(format!(
            "Thumbnail renderizada nativamente em Rust ({width}x{height})"
        )),
    })
}

fn render_atmospheric_background(width: u32, height: u32) -> RgbImage {
    let mut img = RgbImage::new(width, height);
    let denom = height.saturating_sub(1).max(1) as f32;

    for y in 0..height {
        let color = if y % 4 == 0 {
            Rgb([8, 8, 12])
        } else {
            let ratio = y as f32 / denom;
            let r = (14.0 + 26.0 * (1.0 - (ratio - 0.5).abs() * 2.0)).clamp(0.0, 255.0) as u8;
            let g = (12.0 + 8.0 * (1.0 - ratio)).clamp(0.0, 255.0) as u8;
            let b = (18.0 + 14.0 * (1.0 - ratio)).clamp(0.0, 255.0) as u8;
            Rgb([r, g, b])
        };
        for x in 0..width {
            img.put_pixel(x, y, color);
        }
    }
    img
}

fn fill_rect(img: &mut RgbImage, x: i32, y: i32, w: i32, h: i32, color: Rgb<u8>) {
    let max_w = img.width() as i32;
    let max_h = img.height() as i32;
    let x0 = x.clamp(0, max_w);
    let y0 = y.clamp(0, max_h);
    let x1 = (x + w).clamp(0, max_w);
    let y1 = (y + h).clamp(0, max_h);

    for py in y0..y1 {
        for px in x0..x1 {
            img.put_pixel(px as u32, py as u32, color);
        }
    }
}

fn draw_text(
    img: &mut RgbImage,
    font: &FontArc,
    px_size: f32,
    start_x: i32,
    start_y: i32,
    text: &str,
    color: Rgb<u8>,
) {
    let scale = PxScale::from(px_size);
    let scaled = font.as_scaled(scale);
    let ascent = scaled.ascent();

    let mut caret_x = start_x as f32;
    let baseline_y = start_y as f32 + ascent;
    let mut prev_glyph = None;

    let img_w = img.width() as i32;
    let img_h = img.height() as i32;

    for ch in text.chars() {
        let glyph_id = scaled.glyph_id(ch);
        if let Some(prev) = prev_glyph {
            caret_x += scaled.kern(prev, glyph_id);
        }
        prev_glyph = Some(glyph_id);

        let glyph = glyph_id.with_scale_and_position(scale, ab_glyph::point(caret_x, baseline_y));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px >= 0 && px < img_w && py >= 0 && py < img_h && coverage > 0.01 {
                    let dst = img.get_pixel_mut(px as u32, py as u32);
                    let a = coverage.clamp(0.0, 1.0);
                    let inv = 1.0 - a;
                    dst[0] = (color[0] as f32 * a + dst[0] as f32 * inv) as u8;
                    dst[1] = (color[1] as f32 * a + dst[1] as f32 * inv) as u8;
                    dst[2] = (color[2] as f32 * a + dst[2] as f32 * inv) as u8;
                }
            });
        }
        caret_x += scaled.h_advance(glyph_id);
    }
}

fn load_system_bold_font() -> Option<FontArc> {
    let candidates = [
        "C:/Windows/Fonts/arialbd.ttf",
        "C:/Windows/Fonts/segoeuib.ttf",
        "C:/Windows/Fonts/impact.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ];
    for candidate in candidates {
        if let Ok(bytes) = std::fs::read(candidate) {
            if let Ok(font) = FontArc::try_from_vec(bytes) {
                return Some(font);
            }
        }
    }
    None
}

fn wrap_text(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();

    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            if lines.len() >= max_lines {
                return lines;
            }
            current.push_str(word);
        }
    }
    if !current.is_empty() && lines.len() < max_lines {
        lines.push(current);
    }
    lines
}

fn read_json_object(path: &Path) -> Option<serde_json::Map<String, Value>> {
    let raw = std::fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    val.as_object().cloned()
}

pub fn resolve_overlay_text(job_dir: &Path, explicit_text: Option<&str>) -> String {
    if let Some(text) = explicit_text.map(str::trim).filter(|s| !s.is_empty()) {
        return text.to_string();
    }

    if let Some(meta) = read_json_object(&job_dir.join("05c_metadata.json")) {
        for key in ["thumbnail_text", "thumb_text", "selected_title", "title"] {
            if let Some(s) = meta.get(key).and_then(Value::as_str).map(str::trim) {
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
        if let Some(titles) = meta.get("titles").and_then(Value::as_array) {
            if let Some(first) = titles.first() {
                if let Some(s) = first.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    return s.to_string();
                }
                if let Some(s) = first
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    return s.to_string();
                }
            }
        }
    }

    if let Some(script_data) = read_json_object(&job_dir.join("03_script_and_risk.json")) {
        for key in ["title", "hook_title", "topic"] {
            if let Some(s) = script_data.get(key).and_then(Value::as_str).map(str::trim) {
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
    }

    let bus_dir = job_dir.join("bus");
    for candidate in ["04_seo_metadados.md", "02_roteiro.md", "00_brief.md"] {
        if let Ok(raw) = std::fs::read_to_string(bus_dir.join(candidate)) {
            for line in raw.lines() {
                let clean = line
                    .trim()
                    .trim_start_matches('#')
                    .trim()
                    .trim_start_matches("Briefing do Ciclo:")
                    .trim();
                if !clean.is_empty() && clean != "---" && !clean.starts_with("cycle_id:") {
                    return clean.chars().take(48).collect();
                }
            }
        }
    }

    "VÍDEO EM PRODUÇÃO".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn generates_valid_png_and_metadata_natively() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("05c_metadata.json"),
            r#"{"thumbnail_text": "NÃO PISQUE"}"#,
        )
        .unwrap();

        let out = generate_thumbnail(tmp.path(), &ThumbOptions::default()).unwrap();
        assert_eq!(out.status, "ok");
        assert_eq!(out.artifacts.len(), 2);

        let png_path = tmp.path().join("thumbs").join("thumb_01.png");
        assert!(png_path.is_file());
        let decoded = image::open(&png_path).unwrap();
        assert_eq!(decoded.width(), 1280);
        assert_eq!(decoded.height(), 720);
        assert_eq!(out.metrics["overlay_text"], "NÃO PISQUE");
    }
}
