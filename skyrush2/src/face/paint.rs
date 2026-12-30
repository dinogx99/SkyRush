//! Draws the face with Direct2D on a picture in memory, which Windows then
//! lays over the screen.

use windows::Win32::Foundation::{POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

pub mod bubble;
pub mod panel;

use super::{Look, Mood, snap};
use crate::words::arabic;

/// A picture in memory that Direct2D draws on.
pub struct Canvas {
    pub dc: HDC,
    bmp: HBITMAP,
    bits: *mut u8,
    pub w: i32,
    pub h: i32,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Result<Canvas> {
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        // SAFETY: the picture belongs to the DC until both go in `drop`.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            SelectObject(dc, bmp.into());
            Ok(Canvas { dc, bmp, bits: bits.cast(), w, h })
        }
    }
    pub fn picture(&self) -> HBITMAP {
        self.bmp
    }
    pub fn size(&self) -> SIZE {
        SIZE { cx: self.w, cy: self.h }
    }
    /// Blue, green, red, alpha; for tests and trials.
    pub fn pixels(&self) -> Vec<u8> {
        // SAFETY: the section is as large as it was made.
        unsafe { std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize) }.to_vec()
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: both were made in `new`.
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bmp.into());
        }
    }
}

type Rgb = (f32, f32, f32);
const INK: Rgb = (0.035, 0.052, 0.115);
const MINT: Rgb = (0.42, 1.0, 0.80);
const SKY: Rgb = (0.33, 0.71, 1.0);
const VIOLET: Rgb = (0.63, 0.46, 1.0);
const ROSE: Rgb = (1.0, 0.47, 0.70);
const AMBER: Rgb = (1.0, 0.76, 0.38);
const CORAL: Rgb = (1.0, 0.47, 0.40);
const WHITE: Rgb = (1.0, 1.0, 1.0);

fn color(c: Rgb, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: a.clamp(0.0, 1.0) }
}
fn at(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

/// The three colours of the light in a mood, and how fast it flows.
fn light(m: Mood) -> ([Rgb; 3], f32) {
    match m {
        Mood::Rising => ([VIOLET, SKY, ROSE], 0.5),
        Mood::Listening | Mood::Typing => ([SKY, MINT, VIOLET], 0.7),
        Mood::Thinking => ([MINT, VIOLET, SKY], 2.6),
        Mood::Doing => ([SKY, MINT, SKY], 1.4),
        Mood::Waiting => ([SKY, VIOLET, SKY], 0.55),
        Mood::Asking => ([AMBER, ROSE, AMBER], 0.9),
        Mood::Done => ([MINT, SKY, MINT], 0.4),
        Mood::Failed => ([CORAL, AMBER, CORAL], 0.4),
    }
}

/// Sizes of the capsule before scaling to the screen.
pub const HIGH: f32 = 60.0;
pub const ROUND: f32 = 66.0;
pub const WIDEST: f32 = 560.0;
pub const HIGHEST: f32 = 420.0;
/// Room for its glow.
pub const GLOW: f32 = 26.0;
/// "Yes" and "No" at the right end, when it asks.
pub const BUTTON: f32 = 58.0;

pub struct Painter {
    d2d: ID2D1Factory,
    write: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    text: IDWriteTextFormat,
    small: IDWriteTextFormat,
}

impl Painter {
    pub fn new() -> Result<Painter> {
        // SAFETY: plain making of factories; everything lives on one thread.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let target = d2d.CreateDCRenderTarget(&props)?;
            let format = |size: f32, weight| -> Result<IDWriteTextFormat> {
                let f = write.CreateTextFormat(w!("Segoe UI Variable Display"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let dots = write.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
                Ok(f)
            };
            Ok(Painter { text: format(16.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?, small: format(12.0, DWRITE_FONT_WEIGHT_NORMAL)?, d2d, write, target })
        }
    }

    fn solid(&self, c: Rgb, a: f32) -> Result<ID2D1SolidColorBrush> {
        // SAFETY: a brush of this target.
        unsafe { self.target.CreateSolidColorBrush(&color(c, a), None) }
    }

    fn fade(&self, from: Vector2, to: Vector2, stops: &[(f32, Rgb, f32)]) -> Result<ID2D1LinearGradientBrush> {
        let stops: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c, a)| D2D1_GRADIENT_STOP { position: *p, color: color(*c, *a) }).collect();
        // SAFETY: the stops are copied.
        unsafe {
            let all = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            self.target.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: from, endPoint: to }, None, &all)
        }
    }

    fn glow(&self, mid: Vector2, r: f32, c: Rgb, a: f32) -> Result<()> {
        let stops = [(0.0, a), (0.35, a * 0.45), (1.0, 0.0)].map(|(p, a)| D2D1_GRADIENT_STOP { position: p, color: color(c, a) });
        // SAFETY: as above.
        unsafe {
            let all = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let b = self.target.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: mid, radiusX: r, radiusY: r, ..Default::default() }, None, &all)?;
            self.target.FillEllipse(&D2D1_ELLIPSE { point: mid, radiusX: r, radiusY: r }, &b);
        }
        Ok(())
    }

    fn layout(&self, s: &str, f: &IDWriteTextFormat, wide: f32, high: f32) -> Result<IDWriteTextLayout> {
        let units: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: the letters are copied.
        unsafe {
            let l = self.write.CreateTextLayout(&units, f, wide, high)?;
            if arabic(s) {
                l.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
                l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            }
            Ok(l)
        }
    }

    pub fn wide(&self, s: &str, small: bool) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        let l = self.layout(s, if small { &self.small } else { &self.text }, 4000.0, 40.0);
        // SAFETY: writes one structure.
        l.and_then(|l| unsafe { l.GetMetrics(&mut m) }).map_or(0.0, |_| m.widthIncludingTrailingWhitespace)
    }

    fn wrapped(&self, s: &str, wide: f32) -> Result<(IDWriteTextLayout, f32)> {
        let l = self.layout(s, &self.text, wide, 2000.0)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: writes one structure.
        unsafe {
            l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            l.GetMetrics(&mut m)?;
        }
        Ok((l, m.height))
    }

    /// How wide and high the capsule wants to be. An answer is shown whole.
    pub fn wants(&self, l: &Look) -> (f32, f32) {
        let text = if l.mood == Mood::Typing { self.wide(&l.written, false).max(230.0) + 8.0 } else { self.wide(&l.text, false).max(self.wide(&l.small, true)) };
        let ask = if l.mood == Mood::Asking { BUTTON * 2.0 + 16.0 } else { 0.0 };
        if text < 1.0 {
            return (ROUND, HIGH);
        }
        let wide = ROUND + text + 26.0 + ask;
        let whole = matches!(l.mood, Mood::Done | Mood::Failed | Mood::Asking);
        if wide <= WIDEST && !(whole && l.text.contains('\n')) {
            return (wide, HIGH);
        }
        let high = if whole { self.wrapped(&l.text, WIDEST - ROUND - 22.0 - ask).map_or(HIGH, |w| w.1 + 40.0) } else { HIGH };
        (WIDEST, high.clamp(HIGH, HIGHEST))
    }

    fn draw(&self, c: &Canvas, scale: f32, what: impl FnOnce(&Painter) -> Result<()>) -> Result<()> {
        // SAFETY: the DC is bound for the time of the drawing only.
        unsafe {
            self.target.BindDC(c.dc, &RECT { left: 0, top: 0, right: c.w, bottom: c.h })?;
            self.target.BeginDraw();
            self.target.Clear(Some(&color(INK, 0.0)));
            self.target.SetTransform(&Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: 0.0, M32: 0.0 });
            self.target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let r = what(self);
            self.target.EndDraw(None, None)?;
            r
        }
    }

    /// The capsule. `wide`: as wide as it is now; `t`: seconds.
    pub fn bar(&self, c: &Canvas, scale: f32, l: &Look, (wide, high): (f32, f32), t: f32, now: u64) -> Result<()> {
        self.draw(c, scale, |p| {
            let ([one, two, three], speed) = light(l.mood);
            let since = now.saturating_sub(l.since) as f32 / 1000.0;
            let (x, y) = (GLOW, GLOW);
            let body = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + wide, bottom: y + high }, radiusX: HIGH / 2.0, radiusY: HIGH / 2.0 };
            // SAFETY: drawing between BeginDraw and EndDraw with objects of
            // this target.
            unsafe {
                // A soft shadow, and the light that falls out of it.
                for i in 0..12 {
                    let d = i as f32 * 1.9 + 1.0;
                    let s = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x - d, top: y - d + 3.0, right: x + wide + d, bottom: y + high + d + 3.0 }, radiusX: HIGH / 2.0 + d, radiusY: HIGH / 2.0 + d };
                    p.target.FillRoundedRectangle(&s, &p.solid((0.0, 0.01, 0.05), 0.036 * (1.0 - i as f32 / 13.0))?);
                }
                p.target.FillRoundedRectangle(&body, &p.fade(at(x, y), at(x, y + high), &[(0.0, mix(INK, SKY, 0.07), 0.97), (1.0, INK, 0.97)])?);
                // The horizon: a line of light along the lower edge.
                let run = (t * speed * 0.35).fract();
                let mut stops = Vec::new();
                for i in 0..=8 {
                    let q = i as f32 / 8.0;
                    let d = (q - run).abs().min(1.0 - (q - run).abs());
                    let a = (1.0 - d * 3.2).max(0.0).powi(2);
                    stops.push((q, mix(one, three, q), 0.10 + 0.85 * a));
                }
                p.target.DrawRoundedRectangle(&body, &p.solid(WHITE, 0.09)?, 1.0, None);
                p.target.DrawRoundedRectangle(&body, &p.fade(at(x, y), at(x + wide, y), &stops)?, 1.6, None);
                p.sky(at(x + HIGH / 2.0 + 1.0, y + HIGH / 2.0), 22.0, l, t, since, [one, two, three], speed)?;
                // Words
                let left = x + ROUND;
                let ask = if l.mood == Mood::Asking { BUTTON * 2.0 + 16.0 } else { 0.0 };
                let room = wide - ROUND - 22.0 - ask;
                if room > 12.0 {
                    let shown = ((since - 0.03) * 7.0).clamp(0.25, 1.0);
                    let two_lines = !l.small.is_empty() && l.mood != Mood::Typing;
                    if two_lines {
                        let s = p.layout(&l.small, &p.small, room, 16.0)?;
                        p.target.DrawTextLayout(at(left, y + 9.0), &s, &p.solid(mix(WHITE, SKY, 0.25), 0.62)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                    }
                    let top = if two_lines { y + 24.0 } else { y + 17.0 };
                    if l.mood == Mood::Typing {
                        p.typed(l, left, y + 17.0, room, t)?;
                    } else {
                        let s = if high > HIGH { p.wrapped(&l.text, room)?.0 } else { p.layout(&l.text, &p.text, room, 26.0)? };
                        let top = if high > HIGH && l.small.is_empty() { y + 18.0 } else { top + if high > HIGH { 4.0 } else { 0.0 } };
                        p.target.DrawTextLayout(at(left, top), &s, &p.solid(WHITE, 0.96 * shown)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                    }
                }
                if ask > 0.0 {
                    for (i, (word, c)) in [("Yes", MINT), ("No", CORAL)].into_iter().enumerate() {
                        let by = y + high / 2.0 - 16.0;
                        let bx = x + wide - ask - 4.0 + i as f32 * (BUTTON + 6.0);
                        let r = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: bx, top: by, right: bx + BUTTON, bottom: by + 32.0 }, radiusX: 16.0, radiusY: 16.0 };
                        p.target.FillRoundedRectangle(&r, &p.solid(c, 0.16)?);
                        p.target.DrawRoundedRectangle(&r, &p.solid(c, 0.75)?, 1.2, None);
                        let s = p.layout(word, &p.text, BUTTON, 32.0)?;
                        s.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                        p.target.DrawTextLayout(at(bx, by - 1.0), &s, &p.solid(mix(c, WHITE, 0.5), 1.0)?, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                }
            }
            Ok(())
        })
    }

    fn typed(&self, l: &Look, x: f32, y: f32, room: f32, t: f32) -> Result<()> {
        let hint = l.written.is_empty();
        // The end of what is written stays in sight.
        let mut s = l.written.clone();
        while self.wide(&s, false) > room - 6.0 {
            s = s.chars().skip(1).collect();
        }
        let shown = if hint { "What shall I do?".to_string() } else { s };
        let lay = self.layout(&shown, &self.text, room, 26.0)?;
        // SAFETY: called while drawing.
        unsafe {
            self.target.DrawTextLayout(at(x, y), &lay, &self.solid(WHITE, if hint { 0.38 } else { 0.96 })?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            if (t * 1.8).fract() < 0.55 {
                let w = if hint { 0.0 } else { self.wide(&shown, false) };
                let cx = if arabic(&shown) && !hint { x + room - w - 2.0 } else { x + w + 1.5 };
                self.target.DrawLine(at(cx, y + 3.0), at(cx, y + 23.0), &self.solid(MINT, 0.95)?, 1.8, None);
            }
        }
        Ok(())
    }

    /// The round piece of sky: curtains of light over a dark ground.
    #[allow(clippy::too_many_arguments)]
    fn sky(&self, mid: Vector2, r: f32, l: &Look, t: f32, since: f32, c: [Rgb; 3], speed: f32) -> Result<()> {
        // SAFETY: called while drawing, with objects of this target; the
        // layer that is pushed is popped.
        unsafe {
            let swell = match l.mood {
                Mood::Listening => l.voice,
                Mood::Thinking => 0.55 + 0.25 * (t * 3.1).sin(),
                Mood::Doing => 0.45,
                _ => 0.25,
            };
            self.glow(mid, r * (1.55 + swell * 0.35), c[0], 0.20 + 0.25 * swell)?;
            let disc = self.d2d.CreateEllipseGeometry(&D2D1_ELLIPSE { point: mid, radiusX: r, radiusY: r })?;
            let layer = D2D1_LAYER_PARAMETERS {
                contentBounds: D2D_RECT_F { left: mid.X - r, top: mid.Y - r, right: mid.X + r, bottom: mid.Y + r },
                geometricMask: std::mem::ManuallyDrop::new(Some(disc.cast()?)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                ..Default::default()
            };
            self.target.PushLayer(&layer, None);
            let _ = std::mem::ManuallyDrop::into_inner(layer.geometricMask);
            let top = mix(INK, c[1], 0.12);
            self.target.FillEllipse(&D2D1_ELLIPSE { point: mid, radiusX: r, radiusY: r }, &self.fade(at(mid.X, mid.Y - r), at(mid.X, mid.Y + r), &[(0.0, top, 1.0), (1.0, mix(INK, c[0], 0.30), 1.0)])?);
            // Stars that turn slowly around the pole, faster in thought.
            for i in 0..13u32 {
                let f = i as f32;
                let (a, d) = (f * 2.399 + t * speed * 0.10, (f * 0.618).fract().sqrt() * r * 0.93);
                let blink = 0.35 + 0.65 * ((t * 1.7 + f * 1.3).sin() * 0.5 + 0.5);
                let s = 0.45 + (f * 0.37).fract() * 0.55;
                self.target.FillEllipse(&D2D1_ELLIPSE { point: at(mid.X + a.cos() * d, mid.Y - r * 0.12 + a.sin() * d), radiusX: s, radiusY: s }, &self.solid(WHITE, 0.75 * blink)?);
            }
            // Three curtains, each a band whose upper and lower edge wave.
            for (i, hue) in c.iter().enumerate() {
                let f = i as f32;
                let phase = t * speed * (0.8 + f * 0.27) + f * 2.1;
                let base = mid.Y + r * (0.42 - f * 0.34);
                let tall = r * (0.42 + 0.75 * swell) * (1.0 - f * 0.14);
                let edge = |x: f32| (x * 3.1 + phase).sin() * r * (0.13 + 0.14 * swell) + (x * 5.3 - phase * 1.31).sin() * r * 0.07;
                let path = self.d2d.CreatePathGeometry()?;
                let g = path.Open()?;
                const N: i32 = 18;
                let px = |k: i32| k as f32 / N as f32 * 2.0 - 1.0;
                g.BeginFigure(at(mid.X - r, base + edge(-1.0)), D2D1_FIGURE_BEGIN_FILLED);
                for k in 1..=N {
                    g.AddLine(at(mid.X + px(k) * r, base + edge(px(k))));
                }
                for k in (0..=N).rev() {
                    let lift = 0.72 + 0.28 * (px(k) * 7.0 + phase * 1.7).sin();
                    g.AddLine(at(mid.X + px(k) * r, base + edge(px(k)) - tall * lift));
                }
                g.EndFigure(D2D1_FIGURE_END_CLOSED);
                g.Close()?;
                let b = self.fade(at(0.0, base + r * 0.15), at(0.0, base - tall), &[(0.0, mix(*hue, WHITE, 0.35), 0.80), (0.28, *hue, 0.50), (1.0, *hue, 0.0)])?;
                self.target.FillGeometry(&path, &b, None);
            }
            // Done: the sun comes up. Rising: it is still under the edge.
            if matches!(l.mood, Mood::Done | Mood::Rising) {
                let up = if l.mood == Mood::Done { snap((since / 0.55).min(1.0)) } else { 0.32 + 0.10 * (t * 1.6).sin() };
                let y = mid.Y + r * (1.25 - 1.15 * up);
                self.glow(at(mid.X, y), r * 1.05, mix(AMBER, WHITE, 0.3), 0.85)?;
                self.target.FillEllipse(&D2D1_ELLIPSE { point: at(mid.X, y), radiusX: r * 0.30, radiusY: r * 0.30 }, &self.solid(mix(AMBER, WHITE, 0.72), 1.0)?);
            }
            self.target.PopLayer();
            self.target.DrawEllipse(&D2D1_ELLIPSE { point: mid, radiusX: r, radiusY: r }, &self.solid(WHITE, 0.16)?, 1.0, None);
            // Thinking: two lights run around the edge after each other.
            if l.mood == Mood::Thinking {
                for (k, hue) in [(0.0, c[0]), (std::f32::consts::PI, c[1])] {
                    for j in 0..12 {
                        let a = t * 4.2 + k - j as f32 * 0.085;
                        let q = 1.0 - j as f32 / 12.0;
                        self.target.FillEllipse(&D2D1_ELLIPSE { point: at(mid.X + a.cos() * (r + 3.2), mid.Y + a.sin() * (r + 3.2)), radiusX: 1.7 * q, radiusY: 1.7 * q }, &self.solid(mix(hue, WHITE, 0.4 * q), q * q)?);
                    }
                }
            }
        }
        Ok(())
    }

    /// The light of the pointer. `trail`: where it was, newest first, from
    /// the middle of the picture.
    pub fn pointer(&self, c: &Canvas, scale: f32, trail: &[(f32, f32)], press: Option<f32>, t: f32) -> Result<()> {
        self.draw(c, scale, |p| {
            let mid = at(c.w as f32 / scale / 2.0, c.h as f32 / scale / 2.0);
            // SAFETY: drawing with objects of this target.
            unsafe {
                let n = trail.len().max(2) as f32;
                for (i, w) in trail.windows(2).enumerate() {
                    let q = 1.0 - i as f32 / n;
                    let (a, b) = (at(mid.X + w[0].0, mid.Y + w[0].1), at(mid.X + w[1].0, mid.Y + w[1].1));
                    let hue = mix(VIOLET, MINT, q);
                    p.target.DrawLine(a, b, &p.solid(hue, 0.20 * q)?, 13.0 * q, None);
                    p.target.DrawLine(a, b, &p.solid(mix(hue, WHITE, 0.35), 0.75 * q)?, 4.0 * q, None);
                }
                p.glow(mid, 30.0, SKY, 0.42)?;
                // A thin ring with a gap that goes round.
                for j in 0..40 {
                    let a = t * 2.4 + j as f32 * 0.135;
                    let q = j as f32 / 40.0;
                    p.target.FillEllipse(&D2D1_ELLIPSE { point: at(mid.X + a.cos() * 17.0, mid.Y + a.sin() * 17.0), radiusX: 1.1, radiusY: 1.1 }, &p.solid(mix(VIOLET, MINT, q), 0.15 + 0.8 * q)?);
                }
                // The pointer itself: a kite of glass, not the owner's arrow.
                // It dips a little when it presses.
                let k = 1.0 - press.filter(|s| *s < 0.22).map_or(0.0, |s| (s / 0.22 * std::f32::consts::PI).sin() * 0.18);
                let path = p.d2d.CreatePathGeometry()?;
                let g = path.Open()?;
                g.BeginFigure(mid, D2D1_FIGURE_BEGIN_FILLED);
                for (x, y) in [(23.0, 9.5), (12.0, 12.0), (9.5, 23.0)] {
                    g.AddLine(at(mid.X + x * k, mid.Y + y * k));
                }
                g.EndFigure(D2D1_FIGURE_END_CLOSED);
                g.Close()?;
                p.target.DrawGeometry(&path, &p.solid(INK, 0.45)?, 5.0, None);
                p.target.FillGeometry(&path, &p.fade(mid, at(mid.X + 18.0, mid.Y + 18.0), &[(0.0, WHITE, 1.0), (0.45, MINT, 1.0), (1.0, VIOLET, 1.0)])?, None);
                p.target.DrawGeometry(&path, &p.solid(WHITE, 0.95)?, 1.6, None);
                if let Some(s) = press.filter(|s| *s < 0.55) {
                    let q = s / 0.55;
                    for (d, c) in [(0.0, MINT), (0.16, SKY)] {
                        let q = ((q - d) / (1.0 - d)).clamp(0.0, 1.0);
                        let r = 6.0 + 48.0 * (1.0 - (1.0 - q).powi(3));
                        p.target.DrawEllipse(&D2D1_ELLIPSE { point: mid, radiusX: r, radiusY: r }, &p.solid(c, (1.0 - q) * 0.95)?, 3.2 * (1.0 - q) + 0.4, None);
                    }
                }
            }
            Ok(())
        })
    }

    /// The frame that closes around the thing. `s`: seconds since it was
    /// chosen; `wide`, `high`: of the thing; `room`: around it.
    pub fn frame(&self, c: &Canvas, scale: f32, wide: f32, high: f32, room: f32, s: f32, pressed: Option<f32>) -> Result<()> {
        self.draw(c, scale, |p| {
            let q = snap(s / 0.20);
            let open = (1.0 - q) * 20.0 + 3.0 - pressed.filter(|x| *x < 0.2).map_or(0.0, |x| (x / 0.2 * std::f32::consts::PI).sin() * 3.0);
            let a = (s / 0.10).clamp(0.0, 1.0);
            let (l, t, r, b) = (room - open, room - open, room + wide + open, room + high + open);
            let leg = (wide.min(high) * 0.42).clamp(7.0, 20.0);
            let hue = if pressed.is_some_and(|x| x < 0.35) { MINT } else { SKY };
            // SAFETY: drawing with objects of this target.
            unsafe {
                let body = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: l, top: t, right: r, bottom: b }, radiusX: 7.0, radiusY: 7.0 };
                p.target.FillRoundedRectangle(&body, &p.solid(hue, 0.10 * a)?);
                for (x, y, dx, dy) in [(l, t, 1.0, 1.0), (r, t, -1.0, 1.0), (l, b, 1.0, -1.0), (r, b, -1.0, -1.0)] {
                    let path = p.d2d.CreatePathGeometry()?;
                    let g = path.Open()?;
                    let k = 6.0;
                    g.BeginFigure(at(x, y + dy * leg), D2D1_FIGURE_BEGIN_HOLLOW);
                    g.AddLine(at(x, y + dy * k));
                    g.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: at(x, y), point2: at(x + dx * k, y) });
                    g.AddLine(at(x + dx * leg, y));
                    g.EndFigure(D2D1_FIGURE_END_OPEN);
                    g.Close()?;
                    p.target.DrawGeometry(&path, &p.solid(INK, 0.55 * a)?, 5.0, None);
                    p.target.DrawGeometry(&path, &p.solid(mix(hue, WHITE, 0.25), a)?, 2.4, None);
                }
            }
            Ok(())
        })
    }

    /// The round sky alone, for the tray and the program file.
    pub fn icon(&self, size: i32) -> Result<Canvas> {
        let c = Canvas::new(size, size)?;
        self.draw(&c, size as f32 / 56.0, |p| {
            let l = Look { mood: Mood::Rising, ..Default::default() };
            p.sky(at(28.0, 28.0), 26.0, &l, 7.3, 9.0, [VIOLET, SKY, MINT], 0.8)
        })?;
        Ok(c)
    }

    /// The card of the first start.
    pub fn card(&self, c: &Canvas, scale: f32, t: f32) -> Result<()> {
        self.draw(c, scale, |p| {
            let (wide, high) = (CARD.0, CARD.1);
            let body = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: GLOW, top: GLOW, right: GLOW + wide, bottom: GLOW + high }, radiusX: 28.0, radiusY: 28.0 };
            let l = Look { mood: Mood::Rising, ..Default::default() };
            // SAFETY: drawing with objects of this target.
            unsafe {
                p.target.FillRoundedRectangle(&body, &p.fade(at(0.0, GLOW), at(0.0, GLOW + high), &[(0.0, mix(INK, SKY, 0.08), 0.985), (1.0, INK, 0.985)])?);
                p.target.DrawRoundedRectangle(&body, &p.solid(WHITE, 0.14)?, 1.0, None);
                p.sky(at(GLOW + 52.0, GLOW + 54.0), 26.0, &l, t, 9.0, [VIOLET, SKY, ROSE], 0.8)?;
                let line = |s: &str, y: f32, small: bool, a: f32| -> Result<()> {
                    let lay = p.layout(s, if small { &p.small } else { &p.text }, wide - 56.0, 24.0)?;
                    p.target.DrawTextLayout(at(GLOW + 28.0, GLOW + y), &lay, &p.solid(WHITE, a)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                    Ok(())
                };
                let lay = p.layout("SkyRush 2 wants to help you", &p.text, wide - 130.0, 24.0)?;
                p.target.DrawTextLayout(at(GLOW + 96.0, GLOW + 42.0), &lay, &p.solid(WHITE, 1.0)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                line("It looks at the window in front, listens to the microphone,", 100.0, true, 0.82)?;
                line("and presses and types with a pointer of its own when you ask.", 118.0, true, 0.82)?;
                line("Everything stays on this computer. Esc or “stop” ends it at once.", 142.0, true, 0.82)?;
                for (i, (word, c)) in [("Allow", MINT), ("Not now", WHITE)].into_iter().enumerate() {
                    let (bl, bt, br, bb) = card_button(i);
                    let r = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: bl, top: bt, right: br, bottom: bb }, radiusX: 19.0, radiusY: 19.0 };
                    p.target.FillRoundedRectangle(&r, &p.solid(c, if i == 0 { 0.92 } else { 0.08 })?);
                    let s = p.layout(word, &p.text, br - bl, bb - bt)?;
                    s.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    p.target.DrawTextLayout(at(bl, bt - 1.0), &s, &p.solid(if i == 0 { INK } else { WHITE }, 1.0)?, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
            Ok(())
        })
    }
}

pub const CARD: (f32, f32) = (430.0, 232.0);

/// Left, top, right, bottom of "Allow" (0) and "Not now" (1).
pub fn card_button(i: usize) -> (f32, f32, f32, f32) {
    let x = GLOW + 28.0 + i as f32 * 194.0;
    (x, GLOW + 174.0, x + 180.0, GLOW + 212.0)
}

/// Where a layered window gets its place and its picture.
pub fn lay(h: windows::Win32::Foundation::HWND, c: &Canvas, x: i32, y: i32, alpha: f32) {
    use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
    // SAFETY: everything is copied before the call returns.
    let _ = unsafe { UpdateLayeredWindow(h, None, Some(&POINT { x, y }), Some(&c.size()), Some(c.dc), Some(&POINT::default()), Default::default(), Some(&blend), ULW_ALPHA) };
}
