use jpeg_encoder::{ColorType, Encoder};
use xcap::Monitor;

use crate::protocol::MonitorInfo;

pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub hash: u64,
    pub jpeg: Vec<u8>,
}

pub fn list_monitors() -> Result<Vec<MonitorInfo>, String> {
    let monitors = Monitor::all().map_err(|e| format!("Erro ao listar monitores: {e}"))?;
    let mut result = Vec::with_capacity(monitors.len());
    for (index, m) in monitors.into_iter().enumerate() {
        let name = m
            .friendly_name()
            .or_else(|_| m.name())
            .unwrap_or_else(|_| format!("Monitor {}", index + 1));
        result.push(MonitorInfo {
            index,
            name,
            width: m.width().unwrap_or(1920),
            height: m.height().unwrap_or(1080),
            x: m.x().unwrap_or(0),
            y: m.y().unwrap_or(0),
            is_primary: m.is_primary().unwrap_or(index == 0),
        });
    }
    Ok(result)
}

/// Reusable scratch buffers to minimize per-frame heap allocations during streaming.
pub struct CaptureBuffers {
    rgb: Vec<u8>,
    jpeg: Vec<u8>,
}

impl CaptureBuffers {
    pub fn new() -> Self {
        Self {
            rgb: Vec::with_capacity(1920 * 1080 * 3),
            jpeg: Vec::with_capacity(256 * 1024),
        }
    }
}

pub fn capture_monitor_jpeg(
    monitor_idx: usize,
    quality: u8,
    max_width: u32,
    last_hash: Option<u64>,
    force_keyframe: bool,
    bufs: &mut CaptureBuffers,
) -> Result<Option<CapturedFrame>, String> {
    let monitors = Monitor::all().map_err(|e| format!("Erro ao acessar monitores: {e}"))?;
    if monitors.is_empty() {
        return Err("Nenhum monitor encontrado".to_string());
    }
    let idx = monitor_idx.min(monitors.len() - 1);
    let monitor = &monitors[idx];

    let img = monitor
        .capture_image()
        .map_err(|e| format!("Erro ao capturar tela: {e}"))?;

    let src_w = img.width();
    let src_h = img.height();
    let raw = img.as_raw();

    if src_w == 0 || src_h == 0 || raw.len() < (src_w as usize * src_h as usize * 4) {
        return Err("Imagem capturada inválida".to_string());
    }

    let hash = fast_sample_hash(raw);
    if !force_keyframe && last_hash == Some(hash) {
        return Ok(None);
    }

    let (dst_w, dst_h) = compute_scaled_dimensions(src_w, src_h, max_width);
    rgba_to_scaled_rgb(raw, src_w, src_h, dst_w, dst_h, &mut bufs.rgb);

    bufs.jpeg.clear();
    let clamped_quality = quality.clamp(25, 95);
    let encoder = Encoder::new(&mut bufs.jpeg, clamped_quality);
    encoder
        .encode(&bufs.rgb, dst_w as u16, dst_h as u16, ColorType::Rgb)
        .map_err(|e| format!("Erro ao codificar JPEG: {e}"))?;

    Ok(Some(CapturedFrame {
        width: dst_w,
        height: dst_h,
        hash,
        jpeg: bufs.jpeg.clone(),
    }))
}

pub fn compute_scaled_dimensions(src_w: u32, src_h: u32, max_width: u32) -> (u32, u32) {
    if max_width == 0 || src_w <= max_width {
        return (src_w, src_h);
    }
    let dst_w = max_width.max(320);
    let dst_h = ((src_h as u64 * dst_w as u64) / src_w as u64).max(240) as u32;
    (dst_w, dst_h)
}

/// Fast sampled FNV-1a hash across RGBA bytes for zero-cost unchanged-screen detection.
pub fn fast_sample_hash(rgba: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    let step = (rgba.len() / 2048).max(4) & !3;
    let mut i = 0;
    while i + 3 < rgba.len() {
        let word = u32::from_le_bytes([rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]);
        hash ^= word as u64;
        hash = hash.wrapping_mul(0x100000001b3);
        i += step;
    }
    hash
}

/// Converts RGBA to RGB while downscaling with fast nearest-box sampling when needed.
pub fn rgba_to_scaled_rgb(
    rgba: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    out_rgb: &mut Vec<u8>,
) {
    let total = dst_w as usize * dst_h as usize * 3;
    out_rgb.resize(total, 0);

    if src_w == dst_w && src_h == dst_h {
        let mut o = 0;
        for px in rgba.chunks_exact(4) {
            out_rgb[o] = px[0];
            out_rgb[o + 1] = px[1];
            out_rgb[o + 2] = px[2];
            o += 3;
        }
        return;
    }

    let x_ratio = ((src_w as u64) << 16) / (dst_w as u64);
    let y_ratio = ((src_h as u64) << 16) / (dst_h as u64);
    let src_stride = src_w as usize * 4;

    let mut out_idx = 0;
    for dy in 0..dst_h {
        let sy = ((dy as u64 * y_ratio) >> 16) as usize;
        let row_offset = sy * src_stride;
        for dx in 0..dst_w {
            let sx = ((dx as u64 * x_ratio) >> 16) as usize;
            let src_idx = row_offset + sx * 4;
            out_rgb[out_idx] = rgba[src_idx];
            out_rgb[out_idx + 1] = rgba[src_idx + 1];
            out_rgb[out_idx + 2] = rgba[src_idx + 2];
            out_idx += 3;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_dimensions_preserve_aspect() {
        assert_eq!(compute_scaled_dimensions(1920, 1080, 0), (1920, 1080));
        assert_eq!(compute_scaled_dimensions(1280, 720, 1600), (1280, 720));
        assert_eq!(compute_scaled_dimensions(3840, 2160, 1600), (1600, 900));
    }

    #[test]
    fn downscale_and_strip_alpha() {
        // 4x2 RGBA image
        let mut rgba = vec![0u8; 4 * 2 * 4];
        rgba[0..4].copy_from_slice(&[10, 20, 30, 255]);
        rgba[12..16].copy_from_slice(&[40, 50, 60, 255]);
        let mut rgb = Vec::new();
        rgba_to_scaled_rgb(&rgba, 4, 2, 2, 1, &mut rgb);
        assert_eq!(rgb.len(), 2 * 1 * 3);
        assert_eq!(&rgb[0..3], &[10, 20, 30]);
    }
}
