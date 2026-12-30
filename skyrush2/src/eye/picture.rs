//! A picture of the front window for the mind, made small and kept only in
//! memory.

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, STREAM_SEEK_END};

use super::windows as win;
use crate::world::{Rect, Window};

/// PW_RENDERFULLCONTENT: also what the graphics card draws.
const FULL: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
/// Pixels of what the mind sees beside a list.
const SEEN: u32 = 716_800;

/// The pixels of a window (blue, green, red, nothing), its rows from the top.
pub fn pixels(w: &Window) -> Option<(Rect, Vec<u8>)> {
    let at = w.at;
    if at.empty() || at.w > 16_000 || at.h > 16_000 {
        return None;
    }
    // SAFETY: every handle that is made is given back, and the buffer is as
    // large as the picture that is asked for.
    unsafe {
        let h = win::hwnd(w.handle);
        let mut whole = Default::default();
        windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut whole).ok()?;
        let (ww, wh) = (whole.right - whole.left, whole.bottom - whole.top);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, ww, wh);
        let old = SelectObject(dc, bmp.into());
        let ok = PrintWindow(h, dc, FULL).as_bool();
        SelectObject(dc, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: ww, biHeight: -wh, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut all = vec![0u8; (ww * wh * 4) as usize];
        let rows = GetDIBits(dc, bmp, 0, wh as u32, Some(all.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        if !ok || rows == 0 {
            return None;
        }
        // Without the shadow that Windows counts to the window.
        let (dx, dy) = ((at.x - whole.left).clamp(0, ww), (at.y - whole.top).clamp(0, wh));
        let (cw, ch) = (at.w.min(ww - dx), at.h.min(wh - dy));
        let mut out = Vec::with_capacity((cw * ch * 4) as usize);
        for y in dy..dy + ch {
            let from = ((y * ww + dx) * 4) as usize;
            out.extend_from_slice(&all[from..from + (cw * 4) as usize]);
        }
        Some((Rect::new(at.x, at.y, cw, ch), out))
    }
}

/// What the owner sees in this part of the screen; for the ground of the
/// speech bubble.
pub fn behind(at: Rect, front: &Window) -> super::ground::Ground {
    super::ground::Ground::new(at, &shown(at, front))
}

/// The pixels of this part of the screen.
pub fn shown(at: Rect, front: &Window) -> Vec<u8> {
    let mut out = vec![0u8; (at.w * at.h * 4) as usize];
    // SAFETY: as above.
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, at.w, at.h);
        let old = SelectObject(dc, bmp.into());
        let _ = BitBlt(dc, 0, 0, at.w, at.h, Some(screen), at.x, at.y, SRCCOPY);
        SelectObject(dc, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: at.w, biHeight: -at.h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        GetDIBits(dc, bmp, 0, at.h as u32, Some(out.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
    }
    // A desktop that is not shown gives nothing: then the window itself.
    if out.chunks_exact(4).step_by(97).all(|p| p[..3] == [0, 0, 0])
        && let Some((w, px)) = pixels(front)
    {
        for y in 0..w.h {
            let to = w.y + y - at.y;
            if !(0..at.h).contains(&to) {
                continue;
            }
            let (from, left) = ((at.x - w.x).max(0), (w.x - at.x).max(0));
            let n = (w.w - from).min(at.w - left);
            if n > 0 {
                let (a, b) = (((to * at.w + left) * 4) as usize, ((y * w.w + from) * 4) as usize);
                out[a..a + (n * 4) as usize].copy_from_slice(&px[b..b + (n * 4) as usize]);
            }
        }
    }
    out
}

pub fn window(w: &Window) -> Option<Vec<u8>> {
    let (at, px) = pixels(w)?;
    jpeg(&px, at.w as u32, at.h as u32).ok()
}

pub fn jpeg(px: &[u8], w: u32, h: u32) -> windows::core::Result<Vec<u8>> {
    within(px, w, h, SEEN)
}

/// Made small until it has no more pixels than that.
pub fn within(px: &[u8], w: u32, h: u32, most: u32) -> windows::core::Result<Vec<u8>> {
    let share = (most as f64 / (w as f64 * h as f64)).sqrt().min(1.0);
    small(px, w, h, (w.max(h) as f64 * share) as u32)
}

/// One part of a picture that shows `on`.
pub fn cut(px: &[u8], on: &Rect, part: &Rect) -> Vec<u8> {
    let p = part.meet(on);
    let mut out = Vec::with_capacity((p.w * p.h * 4) as usize);
    for y in p.y - on.y..p.y - on.y + p.h {
        let from = ((y * on.w + p.x - on.x) * 4) as usize;
        out.extend_from_slice(&px[from..from + (p.w * 4) as usize]);
    }
    out
}

/// The longer side gets no more pixels than `side`.
pub fn small(px: &[u8], w: u32, h: u32, side: u32) -> windows::core::Result<Vec<u8>> {
    let share = (side as f64 / w.max(h) as f64).min(1.0);
    let (sw, sh) = (((w as f64 * share) as u32).max(1), ((h as f64 * share) as u32).max(1));
    // SAFETY: Windows' own picture coder; the stream's memory is copied while
    // it is locked.
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bmp = f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, px)?;
        let small = f.CreateBitmapScaler()?;
        small.Initialize(&bmp, sw, sh, WICBitmapInterpolationModeFant)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&small, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let s = CreateStreamOnHGlobal(Default::default(), true)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        e.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        e.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(windows::core::Error::empty())?;
        frame.Initialize(None)?;
        frame.SetSize(sw, sh)?;
        let mut kind = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut kind)?;
        frame.WriteSource(&c, std::ptr::null())?;
        frame.Commit()?;
        e.Commit()?;
        let mut n = 0u64;
        s.Seek(0, STREAM_SEEK_END, Some(&mut n))?;
        let m = GetHGlobalFromStream(&s)?;
        let p = windows::Win32::System::Memory::GlobalLock(m);
        let out = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
        let _ = windows::Win32::System::Memory::GlobalUnlock(m);
        Ok(out)
    }
}
