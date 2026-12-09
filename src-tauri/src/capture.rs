use jpeg_encoder::{ChromaSubsamplingMethod, ColorType, Encoder, SamplingFactor};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering},
    Arc, Condvar, Mutex,
};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use xcap::Monitor;

use crate::protocol::{encode_video_frame, MonitorInfo};

pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub jpeg: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorSnapshot {
    pub x_norm: f64,
    pub y_norm: f64,
    pub visible: bool,
    pub clicking: bool,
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

#[cfg(target_os = "windows")]
pub fn read_cursor_on_monitor(mon: &MonitorInfo) -> Option<CursorSnapshot> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorInfo, GetCursorPos, CURSORINFO, CURSOR_SHOWING,
    };

    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let mut ci = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        let visible = GetCursorInfo(&mut ci).is_ok() && (ci.flags.0 & CURSOR_SHOWING.0) != 0;
        let clicking = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;

        let w = mon.width.max(1) as i32;
        let h = mon.height.max(1) as i32;
        if pt.x < mon.x || pt.x >= mon.x + w || pt.y < mon.y || pt.y >= mon.y + h {
            return Some(CursorSnapshot {
                x_norm: 0.0,
                y_norm: 0.0,
                visible: false,
                clicking: false,
            });
        }

        let x_norm = (pt.x - mon.x) as f64 / (w - 1).max(1) as f64;
        let y_norm = (pt.y - mon.y) as f64 / (h - 1).max(1) as f64;
        Some(CursorSnapshot {
            x_norm,
            y_norm,
            visible,
            clicking,
        })
    }
}

#[cfg(not(target_os = "windows"))]
pub fn read_cursor_on_monitor(_mon: &MonitorInfo) -> Option<CursorSnapshot> {
    None
}

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PixelLayout {
    Bgra,
    Rgba,
}

/// Reusable scratch buffers for zero-allocation downscaling and JPEG encoding.
pub struct CaptureBuffers {
    bgr: Vec<u8>,
    jpeg: Vec<u8>,
    x_map: Vec<usize>,
    cached_src_w: u32,
    cached_dst_w: u32,
}

impl CaptureBuffers {
    pub fn new() -> Self {
        Self {
            bgr: Vec::with_capacity(1280 * 720 * 3),
            jpeg: Vec::with_capacity(192 * 1024),
            x_map: Vec::new(),
            cached_src_w: 0,
            cached_dst_w: 0,
        }
    }
}

/// Persistent Windows DXGI Desktop Duplication + persistent GDI BitBlt fallback.
/// Reuses a single GPU staging texture and a single BGRA buffer across frames.
#[cfg(target_os = "windows")]
mod win_cap {
    use super::*;
    use windows::core::Interface;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11Texture2D,
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        D3D11_CREATE_DEVICE_SINGLETHREADED, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
        D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::{
        IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_WAIT_TIMEOUT,
        DXGI_OUTDUPL_FRAME_INFO,
    };
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HBITMAP,
        HDC, HGDIOBJ, SRCCOPY,
    };

    pub struct DxgiState {
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        duplication: IDXGIOutputDuplication,
        staging: Option<(u32, u32, ID3D11Texture2D)>,
    }

    impl DxgiState {
        pub fn new_for_monitor(mon: &MonitorInfo) -> Result<Self, String> {
            unsafe {
                let mut device: Option<ID3D11Device> = None;
                let mut context: Option<ID3D11DeviceContext> = None;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    Default::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
                .map_err(|e| format!("D3D11CreateDevice falhou: {e}"))?;

                let device = device.ok_or("D3D11Device nulo")?;
                let context = context.ok_or("D3D11DeviceContext nulo")?;
                let dxgi_device = device
                    .cast::<IDXGIDevice>()
                    .map_err(|e| format!("IDXGIDevice cast falhou: {e}"))?;
                let adapter = dxgi_device
                    .GetAdapter()
                    .map_err(|e| format!("GetAdapter falhou: {e}"))?;

                let mut output_idx = 0u32;
                let mut matched_dup: Option<IDXGIOutputDuplication> = None;
                while let Ok(output) = adapter.EnumOutputs(output_idx) {
                    output_idx += 1;
                    if let Ok(desc) = output.GetDesc() {
                        let r: RECT = desc.DesktopCoordinates;
                        let matches = (r.left == mon.x && r.top == mon.y)
                            || (mon.is_primary && output_idx == 1);
                        if matches {
                            if let Ok(output1) = output.cast::<IDXGIOutput1>() {
                                if let Ok(dup) = output1.DuplicateOutput(&dxgi_device) {
                                    matched_dup = Some(dup);
                                    if r.left == mon.x && r.top == mon.y {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }

                let duplication =
                    matched_dup.ok_or_else(|| "DXGI OutputDuplication indisponível".to_string())?;

                Ok(Self {
                    device,
                    context,
                    duplication,
                    staging: None,
                })
            }
        }

        /// Returns `Ok(Some((w, h)))` when a new GPU frame was copied into `out_bgra`,
        /// `Ok(None)` on wait timeout / no desktop change, or `Err` if duplication was lost.
        pub fn acquire_into(
            &mut self,
            timeout_ms: u32,
            out_bgra: &mut Vec<u8>,
        ) -> Result<Option<(u32, u32)>, String> {
            unsafe {
                let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut resource: Option<IDXGIResource> = None;
                match self
                    .duplication
                    .AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource)
                {
                    Err(err) => {
                        if err.code() == DXGI_ERROR_WAIT_TIMEOUT {
                            return Ok(None);
                        }
                        let _ = self.duplication.ReleaseFrame();
                        return Err(format!("AcquireNextFrame falhou: {err}"));
                    }
                    Ok(()) => {
                        if frame_info.LastPresentTime == 0 && frame_info.AccumulatedFrames == 0 {
                            let _ = self.duplication.ReleaseFrame();
                            return Ok(None);
                        }

                        let res = match resource {
                            Some(r) => r,
                            None => {
                                let _ = self.duplication.ReleaseFrame();
                                return Ok(None);
                            }
                        };

                        let copy_result = (|| -> Result<(u32, u32), String> {
                            let src_tex: ID3D11Texture2D =
                                res.cast().map_err(|e| format!("Texture2D cast: {e}"))?;
                            let mut desc = D3D11_TEXTURE2D_DESC::default();
                            src_tex.GetDesc(&mut desc);
                            let w = desc.Width;
                            let h = desc.Height;

                            let need_new_staging = match &self.staging {
                                Some((sw, sh, _)) => *sw != w || *sh != h,
                                None => true,
                            };
                            if need_new_staging {
                                let mut staging_desc = desc;
                                staging_desc.BindFlags = 0;
                                staging_desc.MiscFlags = 0;
                                staging_desc.Usage = D3D11_USAGE_STAGING;
                                staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                                let mut tex: Option<ID3D11Texture2D> = None;
                                self.device
                                    .CreateTexture2D(&staging_desc, None, Some(&mut tex))
                                    .map_err(|e| format!("CreateTexture2D staging: {e}"))?;
                                self.staging = Some((w, h, tex.ok_or("Staging nulo")?));
                            }

                            let staging_tex = &self.staging.as_ref().unwrap().2;
                            self.context.CopyResource(staging_tex, &src_tex);

                            let staging_res: ID3D11Resource =
                                staging_tex.cast().map_err(|e| format!("Resource cast: {e}"))?;
                            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                            self.context
                                .Map(&staging_res, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                                .map_err(|e| format!("Map staging: {e}"))?;

                            let row_bytes = (w * 4) as usize;
                            let total = row_bytes * (h as usize);
                            out_bgra.resize(total, 0);
                            let src_ptr = mapped.pData as *const u8;

                            if mapped.RowPitch as usize == row_bytes {
                                let slice = std::slice::from_raw_parts(src_ptr, total);
                                out_bgra.copy_from_slice(slice);
                            } else {
                                let pitch = mapped.RowPitch as usize;
                                for row in 0..(h as usize) {
                                    let src_row =
                                        std::slice::from_raw_parts(src_ptr.add(row * pitch), row_bytes);
                                    out_bgra[row * row_bytes..(row + 1) * row_bytes]
                                        .copy_from_slice(src_row);
                                }
                            }

                            self.context.Unmap(&staging_res, 0);
                            Ok((w, h))
                        })();

                        let _ = self.duplication.ReleaseFrame();
                        copy_result.map(Some)
                    }
                }
            }
        }
    }

    pub struct GdiState {
        hdc_screen: HDC,
        hdc_mem: HDC,
        hbmp: HBITMAP,
        old_obj: HGDIOBJ,
        bits_ptr: *const u8,
        width: u32,
        height: u32,
        x: i32,
        y: i32,
    }

    unsafe impl Send for GdiState {}

    impl GdiState {
        pub fn new(mon: &MonitorInfo) -> Result<Self, String> {
            unsafe {
                let hdc_screen = GetDC(None);
                if hdc_screen.is_invalid() {
                    return Err("GetDC(NULL) falhou".to_string());
                }
                let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
                if hdc_mem.is_invalid() {
                    let _ = ReleaseDC(None, hdc_screen);
                    return Err("CreateCompatibleDC falhou".to_string());
                }

                let w = mon.width.max(1);
                let h = mon.height.max(1);
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w as i32,
                        biHeight: -(h as i32), // top-down DIB
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };

                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                let hbmp =
                    CreateDIBSection(Some(hdc_mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                        .map_err(|e| format!("CreateDIBSection falhou: {e}"))?;
                if bits.is_null() {
                    let _ = DeleteObject(hbmp.into());
                    let _ = DeleteDC(hdc_mem);
                    let _ = ReleaseDC(None, hdc_screen);
                    return Err("CreateDIBSection retornou ponteiro nulo".to_string());
                }

                let old_obj = SelectObject(hdc_mem, hbmp.into());
                Ok(Self {
                    hdc_screen,
                    hdc_mem,
                    hbmp,
                    old_obj,
                    bits_ptr: bits as *const u8,
                    width: w,
                    height: h,
                    x: mon.x,
                    y: mon.y,
                })
            }
        }

        pub fn capture_into(&self, out_bgra: &mut Vec<u8>) -> Result<(u32, u32), String> {
            unsafe {
                BitBlt(
                    self.hdc_mem,
                    0,
                    0,
                    self.width as i32,
                    self.height as i32,
                    Some(self.hdc_screen),
                    self.x,
                    self.y,
                    SRCCOPY | CAPTUREBLT,
                )
                .map_err(|e| format!("BitBlt falhou: {e}"))?;

                let total = (self.width as usize) * (self.height as usize) * 4;
                out_bgra.resize(total, 0);
                let slice = std::slice::from_raw_parts(self.bits_ptr, total);
                out_bgra.copy_from_slice(slice);
                Ok((self.width, self.height))
            }
        }
    }

    impl Drop for GdiState {
        fn drop(&mut self) {
            unsafe {
                let _ = SelectObject(self.hdc_mem, self.old_obj);
                let _ = DeleteObject(self.hbmp.into());
                let _ = DeleteDC(self.hdc_mem);
                let _ = ReleaseDC(None, self.hdc_screen);
            }
        }
    }
}

struct SharedRawSlot {
    seq: u64,
    width: u32,
    height: u32,
    layout: PixelLayout,
    from_dxgi: bool,
    force_keyframe: bool,
    pixels: Vec<u8>,
}

/// Spawns a 2-stage pipelined screen capture + SIMD JPEG encoder.
/// Stage 1 (Capture thread): grabs raw BGRA via persistent DXGI (or persistent GDI fallback).
/// Stage 2 (Encoder thread): runs parallel AVX2 SIMD JPEG encoding and pushes to `watch::Sender`.
pub fn spawn_capture_pipeline(
    running: Arc<AtomicBool>,
    active_monitor: Arc<AtomicUsize>,
    quality: Arc<AtomicU8>,
    max_width: Arc<AtomicU32>,
    max_fps: Arc<AtomicU8>,
    force_keyframe: Arc<AtomicBool>,
    frame_tx: watch::Sender<(u64, Vec<u8>)>,
) {
    let slot = Arc::new((
        Mutex::new(SharedRawSlot {
            seq: 0,
            width: 0,
            height: 0,
            layout: PixelLayout::Bgra,
            from_dxgi: false,
            force_keyframe: false,
            pixels: Vec::new(),
        }),
        Condvar::new(),
    ));

    // Stage 1: Hardware DXGI / Persistent GDI producer thread
    let slot_prod = slot.clone();
    let run_prod = running.clone();
    let mon_prod = active_monitor.clone();
    let fps_prod = max_fps.clone();
    let fk_prod = force_keyframe.clone();

    std::thread::spawn(move || {
        let mut current_mon_idx: Option<usize> = None;
        let mut monitors_cache: Vec<MonitorInfo> = Vec::new();
        let mut local_raw: Vec<u8> = Vec::with_capacity(1920 * 1080 * 4);
        let mut last_sent = Instant::now() - Duration::from_secs(2);

        #[cfg(target_os = "windows")]
        let mut dxgi: Option<win_cap::DxgiState> = None;
        #[cfg(target_os = "windows")]
        let mut gdi: Option<win_cap::GdiState> = None;
        #[cfg(target_os = "windows")]
        let mut dxgi_retry_at = Instant::now();

        #[cfg(not(target_os = "windows"))]
        let mut xcap_mon: Option<Monitor> = None;

        while run_prod.load(Ordering::Relaxed) {
            let tick_start = Instant::now();
            let fps = fps_prod.load(Ordering::Relaxed).clamp(5, 60) as u64;
            let frame_budget = Duration::from_millis(1000 / fps);
            let target_idx = mon_prod.load(Ordering::Relaxed);

            if current_mon_idx != Some(target_idx) || monitors_cache.is_empty() {
                if let Ok(mons) = list_monitors() {
                    if !mons.is_empty() {
                        let clamped = target_idx.min(mons.len() - 1);
                        let mon_info = &mons[clamped];
                        #[cfg(target_os = "windows")]
                        {
                            dxgi = win_cap::DxgiState::new_for_monitor(mon_info).ok();
                            gdi = win_cap::GdiState::new(mon_info).ok();
                            dxgi_retry_at = Instant::now() + Duration::from_secs(3);
                        }
                        #[cfg(not(target_os = "windows"))]
                        {
                            xcap_mon = Monitor::all()
                                .ok()
                                .and_then(|v| v.into_iter().nth(clamped));
                        }
                        monitors_cache = mons;
                        current_mon_idx = Some(clamped);
                        fk_prod.store(true, Ordering::Relaxed);
                    }
                }
            }

            let forced = fk_prod.swap(false, Ordering::Relaxed)
                || last_sent.elapsed() >= Duration::from_millis(1200);

            let mut captured: Option<(u32, u32, PixelLayout, bool)> = None;

            #[cfg(target_os = "windows")]
            {
                if dxgi.is_none() && Instant::now() >= dxgi_retry_at {
                    if let Some(idx) = current_mon_idx {
                        if let Some(mon_info) = monitors_cache.get(idx) {
                            dxgi = win_cap::DxgiState::new_for_monitor(mon_info).ok();
                            dxgi_retry_at = Instant::now() + Duration::from_secs(4);
                        }
                    }
                }

                if let Some(ref mut d) = dxgi {
                    let wait_ms = if forced {
                        4
                    } else {
                        frame_budget.as_millis().clamp(4, 25) as u32
                    };
                    match d.acquire_into(wait_ms, &mut local_raw) {
                        Ok(Some((w, h))) => {
                            captured = Some((w, h, PixelLayout::Bgra, true));
                        }
                        Ok(None) => {
                            if forced {
                                if let Some(ref g) = gdi {
                                    if let Ok((w, h)) = g.capture_into(&mut local_raw) {
                                        captured = Some((w, h, PixelLayout::Bgra, false));
                                    }
                                }
                            }
                        }
                        Err(_) => {
                            dxgi = None;
                            dxgi_retry_at = Instant::now() + Duration::from_secs(2);
                        }
                    }
                } else if let Some(ref g) = gdi {
                    if let Ok((w, h)) = g.capture_into(&mut local_raw) {
                        captured = Some((w, h, PixelLayout::Bgra, false));
                    }
                }
            }

            #[cfg(not(target_os = "windows"))]
            {
                if let Some(ref m) = xcap_mon {
                    if let Ok(img) = m.capture_image() {
                        let w = img.width();
                        let h = img.height();
                        local_raw = img.into_raw();
                        captured = Some((w, h, PixelLayout::Rgba, false));
                    }
                }
            }

            if let Some((w, h, layout, from_dxgi)) = captured {
                last_sent = Instant::now();
                let (lock, cv) = &*slot_prod;
                let mut guard = lock.lock().unwrap();
                std::mem::swap(&mut guard.pixels, &mut local_raw);
                guard.width = w;
                guard.height = h;
                guard.layout = layout;
                guard.from_dxgi = from_dxgi;
                guard.force_keyframe |= forced;
                guard.seq = guard.seq.wrapping_add(1);
                cv.notify_one();
            }

            let elapsed = tick_start.elapsed();
            if elapsed < frame_budget {
                std::thread::sleep(frame_budget - elapsed);
            }
        }

        let (_lock, cv) = &*slot_prod;
        cv.notify_all();
    });

    // Stage 2: Parallel SIMD JPEG encoder consumer thread
    std::thread::spawn(move || {
        let mut bufs = CaptureBuffers::new();
        let mut last_seq = 0u64;
        let mut out_seq = 0u64;
        let mut last_hash: Option<u64> = None;
        let mut local_pixels: Vec<u8> = Vec::with_capacity(1920 * 1080 * 4);

        while running.load(Ordering::Relaxed) {
            let (w, h, layout, from_dxgi, forced) = {
                let (lock, cv) = &*slot;
                let mut guard = lock.lock().unwrap();
                while guard.seq == last_seq && running.load(Ordering::Relaxed) {
                    let (g, _) = cv.wait_timeout(guard, Duration::from_millis(100)).unwrap();
                    guard = g;
                }
                if !running.load(Ordering::Relaxed) {
                    break;
                }
                if guard.seq == last_seq {
                    continue;
                }
                last_seq = guard.seq;
                std::mem::swap(&mut local_pixels, &mut guard.pixels);
                let fk = guard.force_keyframe;
                guard.force_keyframe = false;
                (guard.width, guard.height, guard.layout, guard.from_dxgi, fk)
            };

            let q = quality.load(Ordering::Relaxed);
            let mw = max_width.load(Ordering::Relaxed);
            let mon_idx = active_monitor.load(Ordering::Relaxed);

            // When DXGI reported LastPresentTime != 0, skip expensive CPU hashing!
            let hash_opt = if from_dxgi {
                None
            } else {
                let hval = fast_sample_hash(&local_pixels);
                if !forced && last_hash == Some(hval) {
                    continue;
                }
                Some(hval)
            };

            if let Ok(frame) = encode_raw_frame(&local_pixels, w, h, layout, q, mw, &mut bufs) {
                if let Some(hv) = hash_opt {
                    last_hash = Some(hv);
                }
                out_seq += 1;
                let packet = encode_video_frame(
                    mon_idx as u16,
                    frame.width,
                    frame.height,
                    out_seq,
                    &frame.jpeg,
                );
                let _ = frame_tx.send((out_seq, packet));
            }
        }
    });
}

fn encode_raw_frame(
    raw: &[u8],
    src_w: u32,
    src_h: u32,
    layout: PixelLayout,
    quality: u8,
    max_width: u32,
    bufs: &mut CaptureBuffers,
) -> Result<CapturedFrame, String> {
    if src_w == 0 || src_h == 0 || raw.len() < (src_w as usize * src_h as usize * 4) {
        return Err("Imagem capturada inválida".to_string());
    }

    let (dst_w, dst_h) = compute_scaled_dimensions(src_w, src_h, max_width);
    bufs.jpeg.clear();

    let clamped_quality = quality.clamp(25, 95);
    let mut encoder = Encoder::new(&mut bufs.jpeg, clamped_quality);
    encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
    encoder.set_chroma_subsampling_method(ChromaSubsamplingMethod::Nearest);

    if src_w == dst_w && src_h == dst_h {
        let color = match layout {
            PixelLayout::Bgra => ColorType::Bgra,
            PixelLayout::Rgba => ColorType::Rgba,
        };
        encoder
            .encode(raw, dst_w as u16, dst_h as u16, color)
            .map_err(|e| format!("Erro ao codificar JPEG: {e}"))?;
    } else {
        scale_4ch_to_3ch_cached(
            raw,
            src_w,
            src_h,
            dst_w,
            dst_h,
            &mut bufs.bgr,
            &mut bufs.x_map,
            &mut bufs.cached_src_w,
            &mut bufs.cached_dst_w,
        );
        let color = match layout {
            PixelLayout::Bgra => ColorType::Bgr,
            PixelLayout::Rgba => ColorType::Rgb,
        };
        encoder
            .encode(&bufs.bgr, dst_w as u16, dst_h as u16, color)
            .map_err(|e| format!("Erro ao codificar JPEG: {e}"))?;
    }

    Ok(CapturedFrame {
        width: dst_w,
        height: dst_h,
        jpeg: bufs.jpeg.clone(),
    })
}

pub fn compute_scaled_dimensions(src_w: u32, src_h: u32, max_width: u32) -> (u32, u32) {
    if max_width == 0 || src_w <= max_width {
        return (src_w, src_h);
    }
    let dst_w = max_width.max(320);
    let dst_h = ((src_h as u64 * dst_w as u64) / src_w as u64).max(240) as u32;
    (dst_w, dst_h)
}

pub fn fast_sample_hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    let step = (bytes.len() / 2048).max(4) & !3;
    let mut i = 0;
    while i + 3 < bytes.len() {
        let word = u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        hash ^= word as u64;
        hash = hash.wrapping_mul(0x100000001b3);
        i += step;
    }
    hash
}

fn scale_4ch_to_3ch_cached(
    src_4ch: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    out_3ch: &mut Vec<u8>,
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
    out_3ch.resize(total, 0);

    let y_ratio = ((src_h as u64) << 16) / (dst_h as u64);
    let src_stride = src_w as usize * 4;
    let dst_row_bytes = dst_w as usize * 3;

    for (dy, dst_row) in out_3ch.chunks_exact_mut(dst_row_bytes).enumerate() {
        let sy = ((dy as u64 * y_ratio) >> 16) as usize;
        let row_slice = &src_4ch[sy * src_stride..(sy + 1) * src_stride];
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
        scale_4ch_to_3ch_cached(&rgba, 4, 2, 2, 1, &mut rgb, &mut x_map, &mut sw, &mut dw);
        assert_eq!(rgb.len(), 2 * 1 * 3);
        assert_eq!(&rgb[0..3], &[10, 20, 30]);
    }
}
