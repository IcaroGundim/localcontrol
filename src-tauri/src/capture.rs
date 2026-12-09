use jpeg_encoder::{ChromaSubsamplingMethod, ColorType, Encoder, SamplingFactor};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;
use xcap::{Frame, Monitor, VideoRecorder, VideoRecorderOptions};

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

/// Reusable scratch buffers to avoid per-frame allocations during high-FPS encoding.
pub struct CaptureBuffers {
    rgb: Vec<u8>,
    jpeg: Vec<u8>,
    x_map: Vec<usize>,
    cached_src_w: u32,
    cached_dst_w: u32,
}

impl CaptureBuffers {
    pub fn new() -> Self {
        Self {
            rgb: Vec::with_capacity(1280 * 720 * 3),
            jpeg: Vec::with_capacity(192 * 1024),
            x_map: Vec::new(),
            cached_src_w: 0,
            cached_dst_w: 0,
        }
    }
}

/// High-throughput capturer that caches the active `Monitor` handle and prefers
/// hardware DXGI Desktop Duplication (`VideoRecorder`), with transparent GDI fallback.
pub struct MonitorCapturer {
    current_idx: Option<usize>,
    monitor: Option<Monitor>,
    dxgi: Option<(VideoRecorder, Receiver<Frame>)>,
    dxgi_failed: bool,
    last_raw: Option<(u32, u32, Vec<u8>)>,
}

impl MonitorCapturer {
    pub fn new() -> Self {
        Self {
            current_idx: None,
            monitor: None,
            dxgi: None,
            dxgi_failed: false,
            last_raw: None,
        }
    }

    fn stop_dxgi(&mut self) {
        if let Some((recorder, _rx)) = self.dxgi.take() {
            let _ = recorder.stop();
        }
    }

    fn ensure_monitor(&mut self, monitor_idx: usize) -> Result<(), String> {
        if self.current_idx == Some(monitor_idx) && self.monitor.is_some() {
            return Ok(());
        }

        self.stop_dxgi();
        self.last_raw = None;
        self.dxgi_failed = false;

        let monitors = Monitor::all().map_err(|e| format!("Erro ao acessar monitores: {e}"))?;
        if monitors.is_empty() {
            return Err("Nenhum monitor encontrado".to_string());
        }
        let idx = monitor_idx.min(monitors.len() - 1);
        let mon = monitors.into_iter().nth(idx).unwrap();

        if let Ok((recorder, rx)) =
            mon.video_recorder_with_options(VideoRecorderOptions::default().fps(60))
        {
            if recorder.start().is_ok() {
                self.dxgi = Some((recorder, rx));
            } else {
                self.dxgi_failed = true;
            }
        } else {
            self.dxgi_failed = true;
        }

        self.monitor = Some(mon);
        self.current_idx = Some(idx);
        Ok(())
    }

    /// Captures and JPEG-encodes the next frame, using `wait_budget` when DXGI is idle.
    pub fn capture_next_jpeg(
        &mut self,
        monitor_idx: usize,
        quality: u8,
        max_width: u32,
        last_hash: Option<u64>,
        force_keyframe: bool,
        wait_budget: Duration,
        bufs: &mut CaptureBuffers,
    ) -> Result<Option<CapturedFrame>, String> {
        self.ensure_monitor(monitor_idx)?;

        if let Some((_recorder, rx)) = &self.dxgi {
            let timeout = if force_keyframe {
                Duration::from_millis(8)
            } else {
                wait_budget.min(Duration::from_millis(30))
            };

            match rx.recv_timeout(timeout) {
                Ok(mut frame) => {
                    // Drain any queued newer frame so we always encode the freshest image
                    while let Ok(newer) = rx.try_recv() {
                        frame = newer;
                    }
                    let res = encode_rgba_frame(
                        &frame.raw,
                        frame.width,
                        frame.height,
                        quality,
                        max_width,
                        last_hash,
                        force_keyframe,
                        bufs,
                    )?;
                    self.last_raw = Some((frame.width, frame.height, frame.raw));
                    return Ok(res);
                }
                Err(RecvTimeoutError::Timeout) => {
                    if force_keyframe {
                        if let Some((w, h, ref raw)) = self.last_raw {
                            return encode_rgba_frame(
                                raw,
                                w,
                                h,
                                quality,
                                max_width,
                                last_hash,
                                true,
                                bufs,
                            );
                        }
                        // First frame before DXGI emits: fall through once to capture_image()
                    } else {
                        return Ok(None);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.stop_dxgi();
                    self.dxgi_failed = true;
                }
            }
        }

        // Fallback (non-DXGI environments or initial keyframe before first DXGI update)
        let monitor = self
            .monitor
            .as_ref()
            .ok_or_else(|| "Monitor não inicializado".to_string())?;
        let img = monitor
            .capture_image()
            .map_err(|e| format!("Erro ao capturar tela: {e}"))?;

        let src_w = img.width();
        let src_h = img.height();
        let raw = img.into_raw();
        let res = encode_rgba_frame(
            &raw,
            src_w,
            src_h,
            quality,
            max_width,
            last_hash,
            force_keyframe,
            bufs,
        )?;
        if self.dxgi.is_some() {
            self.last_raw = Some((src_w, src_h, raw));
        }
        Ok(res)
    }
}

impl Drop for MonitorCapturer {
    fn drop(&mut self) {
        self.stop_dxgi();
    }
}

fn encode_rgba_frame(
    raw: &[u8],
    src_w: u32,
    src_h: u32,
    quality: u8,
    max_width: u32,
    last_hash: Option<u64>,
    force_keyframe: bool,
    bufs: &mut CaptureBuffers,
) -> Result<Option<CapturedFrame>, String> {
    if src_w == 0 || src_h == 0 || raw.len() < (src_w as usize * src_h as usize * 4) {
        return Err("Imagem capturada inválida".to_string());
    }

    let hash = fast_sample_hash(raw);
    if !force_keyframe && last_hash == Some(hash) {
        return Ok(None);
    }

    let (dst_w, dst_h) = compute_scaled_dimensions(src_w, src_h, max_width);
    bufs.jpeg.clear();

    let clamped_quality = quality.clamp(25, 95);
    let mut encoder = Encoder::new(&mut bufs.jpeg, clamped_quality);
    encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
    encoder.set_chroma_subsampling_method(ChromaSubsamplingMethod::Nearest);

    if src_w == dst_w && src_h == dst_h {
        // Zero-copy encode directly from RGBA buffer (alpha ignored by encoder)
        encoder
            .encode(raw, dst_w as u16, dst_h as u16, ColorType::Rgba)
            .map_err(|e| format!("Erro ao codificar JPEG: {e}"))?;
    } else {
        rgba_to_scaled_rgb_cached(
            raw,
            src_w,
            src_h,
            dst_w,
            dst_h,
            &mut bufs.rgb,
            &mut bufs.x_map,
            &mut bufs.cached_src_w,
            &mut bufs.cached_dst_w,
        );
        encoder
            .encode(&bufs.rgb, dst_w as u16, dst_h as u16, ColorType::Rgb)
            .map_err(|e| format!("Erro ao codificar JPEG: {e}"))?;
    }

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

fn rgba_to_scaled_rgb_cached(
    rgba: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    out_rgb: &mut Vec<u8>,
    x_map: &mut Vec<usize>,
    cached_src_w: &mut u32,
    cached_dst_w: &mut u32,
) {
    if *cached_src_w != src_w || *cached_dst_w != dst_w || x_map.len() != dst_w as usize {
        x_map.clear();
        let x_ratio = ((src_w as u64) << 16) / (dst_w as u64);
        for dx in 0..dst_w {
            x_map.push((((dx as u64 * x_ratio) >> 16) as usize) * 4);
        }
        *cached_src_w = src_w;
        *cached_dst_w = dst_w;
    }

    let total = dst_w as usize * dst_h as usize * 3;
    out_rgb.resize(total, 0);

    let y_ratio = ((src_h as u64) << 16) / (dst_h as u64);
    let src_stride = src_w as usize * 4;
    let dst_row_bytes = dst_w as usize * 3;

    for (dy, dst_row) in out_rgb.chunks_exact_mut(dst_row_bytes).enumerate() {
        let sy = ((dy as u64 * y_ratio) >> 16) as usize;
        let row_slice = &rgba[sy * src_stride..(sy + 1) * src_stride];
        for (dst_px, &sx_off) in dst_row.chunks_exact_mut(3).zip(x_map.iter()) {
            dst_px[0] = row_slice[sx_off];
            dst_px[1] = row_slice[sx_off + 1];
            dst_px[2] = row_slice[sx_off + 2];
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
        let mut rgba = vec![0u8; 4 * 2 * 4];
        rgba[0..4].copy_from_slice(&[10, 20, 30, 255]);
        rgba[12..16].copy_from_slice(&[40, 50, 60, 255]);
        let mut rgb = Vec::new();
        let mut x_map = Vec::new();
        let mut sw = 0;
        let mut dw = 0;
        rgba_to_scaled_rgb_cached(&rgba, 4, 2, 2, 1, &mut rgb, &mut x_map, &mut sw, &mut dw);
        assert_eq!(rgb.len(), 2 * 1 * 3);
        assert_eq!(&rgb[0..3], &[10, 20, 30]);
    }
}
