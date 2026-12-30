//! The speech bubble: its colour is the opposite of what lies behind it, it
//! has a small X, and an arrow drawn by hand leads to the thing it speaks of.

use super::*;

/// Around the bubble: shadow and half of the X.
pub const EDGE: f32 = 26.0;
const PAD: (f32, f32) = (24.0, 18.0);
/// Middle of the X, seen from the upper right corner of the bubble.
const CLOSE: f32 = 4.0;

impl Painter {
    /// Short words are large, long ones small.
    fn spoken(&self, s: &str) -> Result<(IDWriteTextLayout, f32, f32)> {
        let (size, wide) = match s.chars().count() {
            0..=46 => (25.0, 420.0),
            47..=150 => (20.0, 440.0),
            _ => (16.5, 500.0),
        };
        let l = self.layout(s, &self.text, wide, 2000.0)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        let all = DWRITE_TEXT_RANGE { startPosition: 0, length: s.encode_utf16().count() as u32 };
        // SAFETY: a layout of this painter; writes one structure.
        unsafe {
            l.SetFontSize(size, all)?;
            l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            l.GetMetrics(&mut m)?;
            // As narrow as its widest line, so that Arabic begins at the right.
            let wide = m.widthIncludingTrailingWhitespace.ceil() + 1.0;
            l.SetMaxWidth(wide)?;
            Ok((l, wide, m.height))
        }
    }

    /// How large the bubble is for these words.
    pub fn speech(&self, s: &str) -> (f32, f32) {
        self.spoken(s).map_or((200.0, 60.0), |(_, w, h)| (w + 2.0 * PAD.0, (h + 2.0 * PAD.1).min(620.0)))
    }

    /// `age`: seconds since it came; `dark`: a black bubble with white words.
    pub fn bubble(&self, c: &Canvas, scale: f32, s: &str, (wide, high): (f32, f32), dark: bool, age: f32, over: bool) -> Result<()> {
        let (words, ..) = self.spoken(s)?;
        self.draw(c, scale, |p| {
            let (paper, ink) = if dark { ((0.045, 0.05, 0.065), WHITE) } else { (WHITE, (0.03, 0.035, 0.05)) };
            let round = 24.0f32.min(high / 2.0);
            let body = |d: f32, down: f32| D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: EDGE - d, top: EDGE - d + down, right: EDGE + wide + d, bottom: EDGE + high + d + down }, radiusX: round + d, radiusY: round + d };
            // SAFETY: drawing with objects of this target.
            unsafe {
                for i in 0..10 {
                    p.target.FillRoundedRectangle(&body(i as f32 * 1.9 + 1.0, 4.0), &p.solid((0.0, 0.0, 0.02), 0.032 * (1.0 - i as f32 / 11.0))?);
                }
                p.target.FillRoundedRectangle(&body(0.0, 0.0), &p.solid(paper, 0.985)?);
                p.target.DrawRoundedRectangle(&body(0.0, 0.0), &p.solid(ink, 0.10)?, 1.0, None);
                // The words come as if they were being said.
                let shown = ((age - 0.05) * 5.0).clamp(0.0, 1.0);
                p.target.DrawTextLayout(at(EDGE + PAD.0, EDGE + PAD.1 + (1.0 - shown) * 5.0), &words, &p.solid(ink, shown)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                let (x, y) = cross(wide);
                let r = if over { 12.5 } else { 11.0 };
                p.target.FillEllipse(&D2D1_ELLIPSE { point: at(x, y), radiusX: r, radiusY: r }, &p.solid(if over { CORAL } else { (0.46, 0.48, 0.53) }, 1.0)?);
                let (d, b) = (3.8, p.solid(WHITE, 1.0)?);
                p.target.DrawLine(at(x - d, y - d), at(x + d, y + d), &b, 1.9, None);
                p.target.DrawLine(at(x + d, y - d), at(x - d, y + d), &b, 1.9, None);
            }
            Ok(())
        })
    }

    /// The arrow from the bubble to a thing and a ring around the thing, as
    /// drawn by hand. All in the canvas' own places; `s`: seconds.
    /// Lines over the screen, with a pale edge so that they are seen on every
    /// ground. The places are those of the screen; `off` is where the canvas is.
    pub fn ink(&self, c: &Canvas, scale: f32, off: (i32, i32), i: &crate::face::Ink) -> Result<()> {
        let lines = &i.lines;
        self.draw(c, scale, |p| {
            let hue = |c: u32| (((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0);
            for r in &i.lights {
                let (l, t) = ((r.x - off.0) as f32 / scale, (r.y - off.1) as f32 / scale);
                let r = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: l, top: t, right: l + r.w as f32 / scale, bottom: t + r.h as f32 / scale }, radiusX: 5.0, radiusY: 5.0 };
                // SAFETY: drawing with objects of this target.
                unsafe { p.target.FillRoundedRectangle(&r, &p.solid((1.0, 0.86, 0.1), 0.42)?) };
            }
            for (c, r, s, n) in &i.words {
                // As large as its place allows.
                let (w, h) = (r.w as f32 / scale, r.h as f32 / scale);
                let base = self.wide(s, false).max(1.0);
                let size = (16.0 * w / base).min(h * 0.72).clamp(11.0, 150.0);
                // SAFETY: as above; the letters are copied.
                unsafe {
                    let f = p.write.CreateTextFormat(windows::core::w!("Segoe UI Variable Display"), None, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, windows::core::w!("en-us"))?;
                    f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                    let long = base * size / 16.0 * 1.04;
                    let lay = p.layout(&s.chars().take(*n).collect::<String>(), &f, long, h)?;
                    let (x, y) = ((r.x - off.0) as f32 / scale + (w - long) / 2.0, (r.y - off.1) as f32 / scale);
                    let own = hue(*c);
                    let edge = p.solid(if own.0 * 0.3 + own.1 * 0.6 + own.2 * 0.1 > 0.75 { (0.0, 0.0, 0.0) } else { WHITE }, 0.5)?;
                    let e = (size / 26.0).clamp(1.0, 3.0);
                    for (dx, dy) in [(-e, 0.0), (e, 0.0), (0.0, -e), (0.0, e), (-e, -e), (e, e), (-e, e), (e, -e)] {
                        p.target.DrawTextLayout(at(x + dx, y + dy), &lay, &edge, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                    p.target.DrawTextLayout(at(x, y), &lay, &p.solid(own, 1.0)?, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
            // SAFETY: drawing with objects of this target.
            unsafe {
                let style = p.d2d.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() }, None)?;
                for edge in [true, false] {
                    for (colour, l) in lines.iter().filter(|l| l.1.len() > 1) {
                        let own = hue(*colour);
                        let pale = own.0 * 0.3 + own.1 * 0.6 + own.2 * 0.1 > 0.75;
                        let b = if edge { p.solid(if pale { (0.0, 0.0, 0.0) } else { WHITE }, 0.6)? } else { p.solid(own, 1.0)? };
                        let to = |q: &(i32, i32)| at((q.0 - off.0) as f32 / scale, (q.1 - off.1) as f32 / scale);
                        let rest: Vec<Vector2> = l[1..].iter().map(to).collect();
                        let g = p.d2d.CreatePathGeometry()?;
                        let k = g.Open()?;
                        k.BeginFigure(to(&l[0]), D2D1_FIGURE_BEGIN_HOLLOW);
                        k.AddLines(&rest);
                        k.EndFigure(D2D1_FIGURE_END_OPEN);
                        k.Close()?;
                        p.target.DrawGeometry(&g, &b, if edge { 8.5 } else { 5.0 }, &style);
                    }
                }
            }
            Ok(())
        })
    }

    pub fn arrow(&self, c: &Canvas, scale: f32, from: (f32, f32), to: (f32, f32, f32, f32), s: f32) -> Result<()> {
        self.draw(c, scale, |p| {
            let (mx, my) = (to.0 + to.2 / 2.0, to.1 + to.3 / 2.0);
            let (rx, ry) = (to.2 / 2.0 + 9.0, to.3 / 2.0 + 8.0);
            // The ring, not quite closed and a little askew.
            let grow = (s / 0.38).clamp(0.0, 1.0);
            let begin = (from.1 - my).atan2(from.0 - mx) + 0.35;
            let ring: Vec<Vector2> = (0..=44).map(|i| i as f32 / 44.0).filter(|q| *q <= grow).map(|q| {
                let (a, off) = (begin + q * 6.62, 1.0 + 0.035 * (q * 5.0).sin() + q * 0.03);
                // A wide thing gets a ring with flat sides.
                let (si, co) = a.sin_cos();
                let flat = |v: f32| v.signum() * v.abs().powf(if rx > ry * 2.0 || ry > rx * 2.0 { 0.55 } else { 0.85 });
                at(mx + rx * off * flat(co), my + ry * off * flat(si))
            }).collect();
            // The arrow ends where the ring is.
            let (dx, dy) = (from.0 - mx, from.1 - my);
            let k = (rx + 12.0).min(if dx.abs() < 0.01 { f32::MAX } else { (rx + 12.0) / dx.abs() * dx.hypot(dy) }).min(if dy.abs() < 0.01 { f32::MAX } else { (ry + 12.0) / dy.abs() * dx.hypot(dy) });
            let long = dx.hypot(dy).max(1.0);
            let end = (mx + dx / long * k, my + dy / long * k);
            let bend = (long * 0.16).min(70.0);
            let mid = ((from.0 + end.0) / 2.0 - dy / long * bend, (from.1 + end.1) / 2.0 + dx / long * bend);
            let go = ((s - 0.12) / 0.42).clamp(0.0, 1.0);
            let go = go * go * (3.0 - 2.0 * go);
            let place = |q: f32| {
                let r = 1.0 - q;
                (r * r * from.0 + 2.0 * r * q * mid.0 + q * q * end.0, r * r * from.1 + 2.0 * r * q * mid.1 + q * q * end.1)
            };
            let way: Vec<Vector2> = (0..=28).map(|i| place(i as f32 / 28.0 * go)).map(|p| at(p.0, p.1)).collect();
            let (tip, back) = (place(go), place((go - 0.06).max(0.0)));
            let a = (tip.1 - back.1).atan2(tip.0 - back.0);
            // SAFETY: drawing with objects of this target.
            unsafe {
                let style = p.d2d.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() }, None)?;
                // White under the blue: it is seen on every ground.
                for (c, thick, alpha) in [(WHITE, 7.0, 0.75), ((0.13, 0.45, 1.0), 3.6, 1.0)] {
                    let b = p.solid(c, alpha)?;
                    let line = |l: &[Vector2]| -> Result<()> {
                        if l.len() < 2 {
                            return Ok(());
                        }
                        let g = p.d2d.CreatePathGeometry()?;
                        let k = g.Open()?;
                        k.BeginFigure(l[0], D2D1_FIGURE_BEGIN_HOLLOW);
                        k.AddLines(&l[1..]);
                        k.EndFigure(D2D1_FIGURE_END_OPEN);
                        k.Close()?;
                        p.target.DrawGeometry(&g, &b, thick, &style);
                        Ok(())
                    };
                    line(&ring)?;
                    if long > k + 14.0 {
                        line(&way)?;
                        if go > 0.3 {
                            let wing = |d: f32| at(tip.0 - 15.0 * (a + d).cos(), tip.1 - 15.0 * (a + d).sin());
                            line(&[wing(0.5), at(tip.0, tip.1), wing(-0.5)])?;
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

fn cross(wide: f32) -> (f32, f32) {
    (EDGE + wide - CLOSE, EDGE + CLOSE)
}

/// Is this place in the canvas on the X?
pub fn on_cross(x: f32, y: f32, wide: f32) -> bool {
    let (cx, cy) = cross(wide);
    (x - cx).hypot(y - cy) < 18.0
}
