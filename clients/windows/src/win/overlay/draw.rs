//! Drawing: Direct2D into a 32-bit bitmap with alpha, shown by a layered
//! window (UpdateLayeredWindow). The windows never take the focus, and clicks
//! pass through them except on the box while it asks something.

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2, D2D1_LINE_JOIN_ROUND,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1GradientStopCollection, ID2D1PathGeometry,
    ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_LINE_SPACING_METHOD_PROPORTIONAL, DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
    DWRITE_READING_DIRECTION_RIGHT_TO_LEFT, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat2, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetBitmapBits, GetDC, HALFTONE, HBITMAP, HDC,
    HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows::core::{Interface, w};
use windows_numerics::{Matrix3x2, Vector2};

use crate::overlay::figures::{Point, Stroke};
use crate::overlay::place::{self, Look};
use crate::overlay::view::Rect;
use crate::overlay::words;

/// The logo in three sizes (32, 64 and 128 pixels), premultiplied BGRA.
static LOGO: &[u8] = include_bytes!("../../../assets/logo.bgra");
const LOGO_SIDES: [u32; 3] = [32, 64, 128];

pub type Rgba = (f32, f32, f32, f32);

/// The colours of the logo: its light blue, its deep one, its navy core.
pub const ACCENT: Rgba = (0.25, 0.82, 0.98, 1.0);
pub const DEEP: Rgba = (0.25, 0.37, 0.99, 1.0);
pub const NIGHT: Rgba = (0.012, 0.020, 0.16, 1.0);
/// Text and signs on `ACCENT`.
pub const ON_ACCENT: Rgba = (0.0, 0.016, 0.30, 1.0);
pub const HEARING: Rgba = (0.42, 0.95, 0.78, 1.0);
pub const GOOD: Rgba = (0.36, 0.86, 0.56, 1.0);
pub const WARN: Rgba = (1.0, 0.78, 0.30, 1.0);
pub const BAD: Rgba = (1.0, 0.42, 0.45, 1.0);
pub const PAPER: Rgba = (0.043, 0.063, 0.161, 0.96);
pub const INK: Rgba = (0.97, 0.97, 0.98, 1.0);
pub const FAINT: Rgba = (0.68, 0.70, 0.75, 1.0);

pub fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("overlay: {what}: {e}")
}

/// A bitmap with alpha in memory, sized in physical pixels.
pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    pub w: i32,
    pub h: i32,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Result<Canvas, String> {
        let (w, h) = (w.max(1), h.max(1));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the DC and the bitmap are owned by the Canvas and freed once in Drop.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err("overlay: no memory DC".into());
            }
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(err("bitmap")(e));
                }
            };
            let old = SelectObject(dc, bitmap.into());
            Ok(Canvas { dc, bitmap, old, w, h })
        }
    }

    pub fn bitmap(&self) -> HBITMAP {
        self.bitmap
    }

    /// The pixels, for looking at what was painted.
    #[cfg(test)]
    pub fn pixels(&self) -> Vec<u8> {
        let mut pixels = vec![0u8; (self.w * self.h * 4) as usize];
        // SAFETY: the buffer holds the whole bitmap.
        unsafe {
            let _ = GdiFlush();
            GetBitmapBits(self.bitmap, pixels.len() as i32, pixels.as_mut_ptr().cast());
        }
        pixels
    }

    /// Show the canvas in the layered window `hwnd` at x, y.
    pub fn show(&self, hwnd: HWND, x: i32, y: i32, alpha: f64) -> Result<(), String> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE { cx: self.w, cy: self.h };
        // SAFETY: all pointers are valid for the call; the DC holds our bitmap.
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&POINT { x, y }),
                Some(&size),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
        .map_err(err("show"))
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: created in new() and freed once.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// The screen in this area, small (the overlay's own windows are not part of
/// what it reads).
pub fn look(area: Rect) -> Option<Look> {
    let (cols, rows) = (place::COLS as i32, place::ROWS as i32);
    let (x, y, w, h) = (area.x as i32, area.y as i32, area.w as i32, area.h as i32);
    let small = Canvas::new(cols, rows).ok()?;
    let mut pixels = vec![0u8; (cols * rows * 4) as usize];
    // SAFETY: the screen's DC is released here; `pixels` holds what is copied.
    unsafe {
        let screen = GetDC(None);
        SetStretchBltMode(small.dc, HALFTONE);
        let ok = StretchBlt(
            small.dc,
            0,
            0,
            cols,
            rows,
            Some(screen),
            x,
            y,
            w.max(1),
            h.max(1),
            SRCCOPY,
        )
        .as_bool();
        ReleaseDC(None, screen);
        let _ = GdiFlush();
        if !ok || GetBitmapBits(small.bitmap, pixels.len() as i32, pixels.as_mut_ptr().cast()) == 0 {
            return None;
        }
    }
    let light = (pixels.chunks(4))
        .map(|p| (0.114 * p[0] as f32 + 0.587 * p[1] as f32 + 0.299 * p[2] as f32) as u8)
        .collect();
    Some(Look {
        cols: cols as usize,
        rows: rows as usize,
        light,
    })
}

/// A text ready to draw, with its size.
pub struct Text {
    layout: IDWriteTextLayout,
    pub w: f32,
    pub h: f32,
}

pub struct Painter {
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
    round: ID2D1StrokeStyle,
    d2d: ID2D1Factory,
    arrow: ID2D1PathGeometry,
    arrow_scale: f32,
    shine: ID2D1GradientStopCollection,
    logo: Vec<(u32, ID2D1Bitmap)>,
}

/// The agent's pointer, its tip at 0,0: a soft wedge that leans, unlike the
/// system arrow, so the two are never confused.
const ARROW: [(f32, f32); 4] = [(0.0, 0.0), (6.4, 24.0), (11.6, 13.4), (23.2, 9.4)];

fn color(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.0,
        g: c.1,
        b: c.2,
        a: c.3,
    }
}

fn at(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl Painter {
    pub fn new(scale: f32) -> Result<Painter, String> {
        // SAFETY: factories and resources are created and used on this thread only.
        unsafe {
            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).map_err(err("Direct2D"))?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0, // one unit is one physical pixel; sizes are scaled by the caller
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = d2d.CreateDCRenderTarget(&props).map_err(err("render target"))?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).map_err(err("DirectWrite"))?;
            let style = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 1.0,
                ..Default::default()
            };
            let round = d2d.CreateStrokeStyle(&style, None).map_err(err("stroke"))?;
            let arrow = d2d.CreatePathGeometry().map_err(err("pointer"))?;
            let sink = arrow.Open().map_err(err("pointer"))?;
            let p = ARROW.map(|(x, y)| at(x * scale, y * scale));
            sink.BeginFigure(p[0], D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&p[1..]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().map_err(err("pointer"))?;
            let stop = |position: f32, c: Rgba| D2D1_GRADIENT_STOP {
                position,
                color: color(c),
            };
            let stops = [stop(0.0, NIGHT), stop(0.22, DEEP), stop(1.0, ACCENT)];
            let shine = target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .map_err(err("colours"))?;
            let mut logo = Vec::new();
            let mut from = 0;
            for side in LOGO_SIDES {
                let bytes = (side * side * 4) as usize;
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: props.pixelFormat,
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                let size = D2D_SIZE_U {
                    width: side,
                    height: side,
                };
                let data = LOGO[from..from + bytes].as_ptr().cast();
                let bitmap = target
                    .CreateBitmap(size, Some(data), side * 4, &props)
                    .map_err(err("logo"))?;
                logo.push((side, bitmap));
                from += bytes;
            }
            Ok(Painter {
                target,
                write,
                round,
                d2d,
                arrow,
                arrow_scale: scale,
                shine,
                logo,
            })
        }
    }

    /// Clear `canvas` and draw on it.
    pub fn paint(&self, canvas: &Canvas, draw: impl FnOnce(&Painter)) -> Result<(), String> {
        let rect = RECT {
            left: 0,
            top: 0,
            right: canvas.w,
            bottom: canvas.h,
        };
        // SAFETY: the DC outlives the calls; BeginDraw is always ended.
        unsafe {
            self.target.BindDC(canvas.dc, &rect).map_err(err("bind"))?;
            self.target.BeginDraw();
            self.target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.target.Clear(Some(&color((0.0, 0.0, 0.0, 0.0))));
            draw(self);
            self.target.EndDraw(None, None).map_err(err("draw"))
        }
    }

    fn brush(&self, c: Rgba) -> Option<ID2D1SolidColorBrush> {
        // SAFETY: a plain resource of the target.
        unsafe { self.target.CreateSolidColorBrush(&color(c), None) }.ok()
    }

    pub fn panel(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, c: Rgba) {
        let Some(b) = self.brush(c) else { return };
        let r = rounded(x, y, w, h, radius);
        // SAFETY: valid for the call, inside BeginDraw.
        unsafe { self.target.FillRoundedRectangle(&r, &b) };
    }

    #[allow(clippy::too_many_arguments)] // plain drawing: a box, its corner, a pen
    pub fn outline(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, width: f32, c: Rgba) {
        let Some(b) = self.brush(c) else { return };
        let r = rounded(x, y, w, h, radius);
        // SAFETY: as above.
        unsafe { self.target.DrawRoundedRectangle(&r, &b, width, None) };
    }

    pub fn dot(&self, x: f32, y: f32, r: f32, c: Rgba) {
        let Some(b) = self.brush(c) else { return };
        // SAFETY: as above.
        unsafe { self.target.FillEllipse(&circle(x, y, r), &b) };
    }

    pub fn ring(&self, x: f32, y: f32, r: f32, width: f32, c: Rgba) {
        let Some(b) = self.brush(c) else { return };
        // SAFETY: as above.
        unsafe { self.target.DrawEllipse(&circle(x, y, r), &b, width, None) };
    }

    pub fn line(&self, from: (f32, f32), to: (f32, f32), width: f32, c: Rgba) {
        let Some(b) = self.brush(c) else { return };
        // SAFETY: as above.
        unsafe {
            self.target
                .DrawLine(at(from.0, from.1), at(to.0, to.1), &b, width, &self.round)
        };
    }

    /// The logo in a square of `side` pixels with its middle at x, y.
    pub fn logo(&self, x: f32, y: f32, side: f32, shows: f32) {
        let best = self.logo.iter().find(|(s, _)| *s as f32 >= side).or(self.logo.last());
        let Some((_, bitmap)) = best else { return };
        let to = D2D_RECT_F {
            left: x - side / 2.0,
            top: y - side / 2.0,
            right: x + side / 2.0,
            bottom: y + side / 2.0,
        };
        // SAFETY: valid for the call, inside BeginDraw.
        unsafe {
            self.target
                .DrawBitmap(bitmap, Some(&to), shows, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None)
        };
    }

    fn geometry(&self, lines: &[Vec<(f32, f32)>], filled: bool) -> Option<ID2D1PathGeometry> {
        // SAFETY: the sink is closed before the geometry is used.
        unsafe {
            let g = self.d2d.CreatePathGeometry().ok()?;
            let sink = g.Open().ok()?;
            for line in lines.iter().filter(|l| l.len() > 1) {
                let p: Vec<Vector2> = line.iter().map(|q| at(q.0, q.1)).collect();
                let closed = filled || line.first() == line.last();
                let (begin, end) = (
                    if filled {
                        D2D1_FIGURE_BEGIN_FILLED
                    } else {
                        D2D1_FIGURE_BEGIN_HOLLOW
                    },
                    if closed {
                        D2D1_FIGURE_END_CLOSED
                    } else {
                        D2D1_FIGURE_END_OPEN
                    },
                );
                sink.BeginFigure(p[0], begin);
                sink.AddLines(&p[1..]);
                sink.EndFigure(end);
            }
            sink.Close().ok()?;
            Some(g)
        }
    }

    /// Lines of one pen, joined: where they cross they are no darker.
    pub fn strokes(&self, lines: &[Vec<(f32, f32)>], width: f32, c: Rgba) {
        let (Some(g), Some(b)) = (self.geometry(lines, false), self.brush(c)) else {
            return;
        };
        // SAFETY: as above.
        unsafe { self.target.DrawGeometry(&g, &b, width, &self.round) };
    }

    /// What the lines enclose.
    pub fn fill(&self, lines: &[Vec<(f32, f32)>], c: Rgba) {
        let (Some(g), Some(b)) = (self.geometry(lines, true), self.brush(c)) else {
            return;
        };
        // SAFETY: as above.
        unsafe { self.target.FillGeometry(&g, &b, None) };
    }

    /// The lines of a symbol (an emoji) of the system's font inside a place
    /// on the screen, in the order the font has them. Empty: no such symbol.
    pub fn symbol_lines(&self, symbol: &str, place: Rect) -> Vec<Stroke> {
        self.symbol_outline(symbol, place).unwrap_or_default()
    }

    fn symbol_outline(&self, symbol: &str, place: Rect) -> Option<Vec<Stroke>> {
        // The first sign decides; what follows only changes its looks.
        let code = symbol.chars().find(|c| !c.is_whitespace())? as u32;
        const EM: f32 = 200.0;
        const POINTS: usize = 700;
        // SAFETY: plain calls with valid arguments; the sink is closed before use.
        unsafe {
            let mut fonts = None;
            self.write.GetSystemFontCollection(&mut fonts, false).ok()?;
            let fonts = fonts?;
            let (mut index, mut exists) = (0, Default::default());
            fonts
                .FindFamilyName(w!("Segoe UI Emoji"), &mut index, &mut exists)
                .ok()?;
            if !exists.as_bool() {
                return None;
            }
            let font = fonts
                .GetFontFamily(index)
                .ok()?
                .GetFirstMatchingFont(
                    DWRITE_FONT_WEIGHT(400),
                    DWRITE_FONT_STRETCH_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                )
                .ok()?;
            let face = font.CreateFontFace().ok()?;
            let mut glyph = 0u16;
            face.GetGlyphIndices(&code, 1, &mut glyph).ok()?;
            if glyph == 0 {
                return None;
            }
            let g = self.d2d.CreatePathGeometry().ok()?;
            let sink = g.Open().ok()?;
            face.GetGlyphRunOutline(EM, &glyph, None, None, 1, false, false, &sink)
                .ok()?;
            sink.Close().ok()?;
            let long = g.ComputeLength(None, 0.5).ok()?;
            if long <= 0.0 {
                return None;
            }
            let step = long / POINTS as f32;
            let mut all: Vec<Stroke> = vec![Vec::new()];
            for i in 0..=POINTS {
                let mut p = Vector2::default();
                g.ComputePointAtLength(i as f32 * step, None, 0.5, Some(&mut p), None)
                    .ok()?;
                let q = (p.X as f64, p.Y as f64);
                // A jump: the next line of the symbol begins.
                let far = |l: &Point| (l.0 - q.0).hypot(l.1 - q.1) > 1.8 * step as f64;
                if all.last().and_then(|s| s.last()).is_some_and(far) {
                    all.push(Vec::new());
                }
                all.last_mut()?.push(q);
            }
            all.retain(|s| s.len() > 2);
            let points = || all.iter().flatten();
            let low = |of: fn(&Point) -> f64| points().map(of).fold(f64::INFINITY, f64::min);
            let high = |of: fn(&Point) -> f64| points().map(of).fold(f64::NEG_INFINITY, f64::max);
            let (x, y) = (low(|p| p.0), low(|p| p.1));
            let (w, h) = (high(|p| p.0) - x, high(|p| p.1) - y);
            let by = (place.w / w.max(1.0)).min(place.h / h.max(1.0));
            let (dx, dy) = (place.x + (place.w - w * by) / 2.0, place.y + (place.h - h * by) / 2.0);
            for p in all.iter_mut().flatten() {
                *p = (dx + (p.0 - x) * by, dy + (p.1 - y) * by);
            }
            Some(all)
        }
    }

    /// The symbol in its colours, as large as its place allows.
    pub fn symbol(&self, symbol: &str, (x, y, w, h): (f32, f32, f32, f32), shows: f32) {
        // A sign of the font is about 1.25 times as wide as its letters' size
        // says, and its lines leave a small edge around it.
        let size = w.min(h) * 0.94;
        let Ok(t) = self.text(symbol, size, 400, 4.0 * w.max(h), false) else {
            return;
        };
        self.write(
            &t,
            x + (w - t.w) / 2.0,
            y + (h - t.h) / 2.0,
            t.w + 2.0,
            (1.0, 1.0, 1.0, shows),
        );
    }

    /// A microphone around x, y, `s` pixels to a unit; crossed out when closed.
    pub fn microphone(&self, x: f32, y: f32, s: f32, open: bool, c: Rgba) {
        self.panel(x - 2.6 * s, y - 7.6 * s, 5.2 * s, 9.2 * s, 2.6 * s, c);
        let cup: Vec<(f32, f32)> = (0..=8)
            .map(|i| std::f32::consts::PI * i as f32 / 8.0)
            .map(|a| (x + a.cos() * 5.0 * s, y - 0.8 * s + a.sin() * 5.0 * s))
            .collect();
        for pair in cup.windows(2) {
            self.line(pair[0], pair[1], 1.5 * s, c);
        }
        self.line((x, y + 4.4 * s), (x, y + 7.0 * s), 1.5 * s, c);
        self.line((x - 2.8 * s, y + 7.0 * s), (x + 2.8 * s, y + 7.0 * s), 1.5 * s, c);
        if !open {
            self.line(
                (x - 7.0 * s, y - 7.0 * s),
                (x + 7.0 * s, y + 7.0 * s),
                4.2 * s,
                (PAPER.0, PAPER.1, PAPER.2, 1.0),
            );
            self.line((x - 7.0 * s, y - 7.0 * s), (x + 7.0 * s, y + 7.0 * s), 1.7 * s, c);
        }
    }

    /// A gear around x, y, `s` pixels to a unit.
    pub fn gear(&self, x: f32, y: f32, s: f32, c: Rgba) {
        self.ring(x, y, 4.2 * s, 2.0 * s, c);
        for i in 0..8 {
            let (sin, cos) = (std::f32::consts::FRAC_PI_4 * i as f32).sin_cos();
            let at = |r: f32| (x + cos * r * s, y + sin * r * s);
            self.line(at(5.6), at(7.0), 2.1 * s, c);
        }
    }

    pub fn pointer_sized(&self, x: f32, y: f32, size: f32, fill: Rgba) {
        let s = self.arrow_scale;
        let shift = |dx: f32, dy: f32| Matrix3x2 {
            M11: size,
            M12: 0.0,
            M21: 0.0,
            M22: size,
            M31: dx,
            M32: dy,
        };
        // SAFETY: as above; the transform is put back.
        unsafe {
            for (spread, alpha) in [(7.0, 0.07), (5.0, 0.10), (3.4, 0.14)] {
                if let Some(b) = self.brush((0.0, 0.0, 0.0, alpha)) {
                    self.target.SetTransform(&shift(x, y + 1.6 * s));
                    self.target.DrawGeometry(&self.arrow, &b, spread * s, &self.round);
                }
            }
            self.target.SetTransform(&shift(x, y));
            if let Some(b) = self.brush((1.0, 1.0, 1.0, 1.0)) {
                self.target.DrawGeometry(&self.arrow, &b, 5.0 * s, &self.round);
            }
            // Working it shines in the logo's colours; else it tells how it went.
            let ends = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: at(0.0, 0.0),
                endPoint: at(17.0 * s, 19.0 * s),
            };
            let shine = self.target.CreateLinearGradientBrush(&ends, None, &self.shine);
            if fill == ACCENT
                && let Ok(b) = shine
            {
                self.target.DrawGeometry(&self.arrow, &b, 1.8 * s, &self.round);
                self.target.FillGeometry(&self.arrow, &b, None);
            } else if let Some(b) = self.brush(fill) {
                self.target.DrawGeometry(&self.arrow, &b, 1.8 * s, &self.round);
                self.target.FillGeometry(&self.arrow, &b, None);
            }
            self.target.SetTransform(&Matrix3x2 {
                M11: 1.0,
                M22: 1.0,
                ..Default::default()
            });
        }
    }

    /// Lay out `text` in at most `width` pixels. Its own letters decide the
    /// reading direction; `align_right` puts it at the right edge.
    pub fn text(&self, text: &str, size: f32, weight: i32, width: f32, align_right: bool) -> Result<Text, String> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let rtl = words::is_rtl(text);
        // SAFETY: the layout copies the text; metrics is a valid out value.
        unsafe {
            let format = self
                .write
                .CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    DWRITE_FONT_WEIGHT(weight),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )
                .map_err(err("font"))?;
            let _ = format.SetReadingDirection(if rtl {
                DWRITE_READING_DIRECTION_RIGHT_TO_LEFT
            } else {
                DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
            });
            // Leading is the right edge in right-to-left text.
            let _ = format.SetTextAlignment(if rtl == align_right {
                DWRITE_TEXT_ALIGNMENT_LEADING
            } else {
                DWRITE_TEXT_ALIGNMENT_TRAILING
            });
            if let Ok(f) = format.cast::<IDWriteTextFormat2>() {
                let _ = f.SetLineSpacing(&windows::Win32::Graphics::DirectWrite::DWRITE_LINE_SPACING {
                    method: DWRITE_LINE_SPACING_METHOD_PROPORTIONAL,
                    height: 1.08,
                    baseline: 1.04,
                    ..Default::default()
                });
            }
            let layout = self
                .write
                .CreateTextLayout(&units, &format, width, 4000.0)
                .map_err(err("text"))?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m).map_err(err("text size"))?;
            Ok(Text {
                layout,
                w: m.width.ceil(),
                h: m.height.ceil(),
            })
        }
    }

    /// One line of `text` that fits `width`, cut with an ellipsis if it must.
    pub fn line_of(&self, text: &str, size: f32, weight: i32, width: f32, align_right: bool) -> Result<Text, String> {
        let one = self.text(text, size, weight, 10_000.0, false)?;
        let chars = text.chars().count();
        if one.w <= width || chars < 2 {
            return self.text(text, size, weight, width, align_right);
        }
        let mut keep = ((chars as f32 * width / one.w) as usize).max(1);
        loop {
            let cut = words::shorten(text, keep);
            let t = self.text(&cut, size, weight, 10_000.0, false)?;
            if t.w <= width || keep <= 2 {
                return self.text(&cut, size, weight, width, align_right);
            }
            keep -= 1;
        }
    }

    /// Draw `t` in a column `width` wide that starts at x, y.
    pub fn write(&self, t: &Text, x: f32, y: f32, width: f32, c: Rgba) {
        let Some(b) = self.brush(c) else { return };
        // SAFETY: as above.
        unsafe {
            let _ = t.layout.SetMaxWidth(width);
            self.target
                .DrawTextLayout(at(x, y), &t.layout, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        },
        radiusX: r,
        radiusY: r,
    }
}

fn circle(x: f32, y: f32, r: f32) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE {
        point: at(x, y),
        radiusX: r,
        radiusY: r,
    }
}
