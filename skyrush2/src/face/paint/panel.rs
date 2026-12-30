//! How the settings look: a larger piece of the same night sky.

use super::*;
use crate::face::panel::{END, HEAD, Kind, Line, MID, PUSH, Panel, Row, WIDE};

impl Painter {
    /// The picture of the settings; `writes`: the field with the cursor.
    pub fn panel(&self, c: &Canvas, scale: f32, lines: &[Line], writes: Option<Row>, over: Option<f32>, t: f32) -> Result<()> {
        self.draw(c, scale, |p| {
            let high = Panel::high(lines);
            let (x, y) = (GLOW, GLOW);
            let rect = |l: f32, t: f32, r: f32, b: f32, round: f32| D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x + l, top: y + t, right: x + r, bottom: y + b }, radiusX: round, radiusY: round };
            let body = rect(0.0, 0.0, WIDE, high, 28.0);
            let look = Look { mood: Mood::Rising, ..Default::default() };
            // SAFETY: drawing with objects of this target.
            unsafe {
                for i in 0..12 {
                    let d = i as f32 * 1.9 + 1.0;
                    p.target.FillRoundedRectangle(&rect(-d, 3.0 - d, WIDE + d, high + d + 3.0, 28.0 + d), &p.solid((0.0, 0.01, 0.05), 0.036 * (1.0 - i as f32 / 13.0))?);
                }
                p.target.FillRoundedRectangle(&body, &p.fade(at(0.0, y), at(0.0, y + high), &[(0.0, mix(INK, SKY, 0.09), 0.985), (1.0, INK, 0.985)])?);
                p.target.DrawRoundedRectangle(&body, &p.solid(WHITE, 0.12)?, 1.0, None);
                p.sky(at(x + 46.0, y + 40.0), 20.0, &look, t, 9.0, [VIOLET, SKY, MINT], 0.8)?;
                let write = |s: &str, small: bool, (l, top, wide, h): (f32, f32, f32, f32), mid: bool, hue: Rgb, a: f32| -> Result<()> {
                    let lay = p.layout(s, if small { &p.small } else { &p.text }, wide, h)?;
                    if mid {
                        lay.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    }
                    p.target.DrawTextLayout(at(x + l, y + top), &lay, &p.solid(hue, a)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                    Ok(())
                };
                write("Settings", false, (82.0, 28.0, 300.0, 24.0), false, WHITE, 1.0)?;
                // The X
                let (cx, cy) = (x + WIDE - 34.0, y + 34.0);
                for d in [1.0, -1.0] {
                    p.target.DrawLine(at(cx - 5.5, cy - 5.5 * d), at(cx + 5.5, cy + 5.5 * d), &p.solid(WHITE, 0.75)?, 1.7, None);
                }
                let mut top = HEAD;
                for l in lines {
                    let h = l.high();
                    let (a, b) = (top + 5.0, top + h - 5.0);
                    if over.is_some_and(|o| (top..top + h).contains(&o)) && !matches!(l.kind, Kind::Note(..)) {
                        p.target.FillRoundedRectangle(&rect(14.0, top + 1.0, WIDE - 14.0, top + h - 1.0, 14.0), &p.solid(WHITE, 0.035)?);
                    }
                    write(l.label, false, (28.0, top, if matches!(l.kind, Kind::Switch(_)) { 400.0 } else { MID - 36.0 }, h), false, WHITE, 0.86)?;
                    match &l.kind {
                        Kind::Pick(s) => {
                            p.target.FillRoundedRectangle(&rect(MID, a, END, b, 17.0), &p.solid(WHITE, 0.07)?);
                            write("‹", false, (MID, top - 1.0, 40.0, h), true, SKY, 0.95)?;
                            write("›", false, (END - 40.0, top - 1.0, 40.0, h), true, SKY, 0.95)?;
                            write(s, false, (MID + 40.0, top - 1.0, END - MID - 80.0, h), true, WHITE, 0.97)?;
                        }
                        Kind::Two(one, two, second) => {
                            let m = (MID + END) / 2.0;
                            p.target.FillRoundedRectangle(&rect(MID, a, END, b, 17.0), &p.solid(WHITE, 0.07)?);
                            let (from, to) = if *second { (m, END) } else { (MID, m) };
                            p.target.FillRoundedRectangle(&rect(from + 2.0, a + 2.0, to - 2.0, b - 2.0, 15.0), &p.fade(at(x + from, 0.0), at(x + to, 0.0), &[(0.0, MINT, 0.92), (1.0, SKY, 0.92)])?);
                            for (s, l, on) in [(one, MID, !second), (two, m, *second)] {
                                write(s, false, (l, top - 1.0, m - MID, h), true, if on { INK } else { WHITE }, if on { 1.0 } else { 0.7 })?;
                            }
                        }
                        Kind::Switch(on) => {
                            let (l, r) = (END - 46.0, END);
                            let (a, b) = (top + h / 2.0 - 12.0, top + h / 2.0 + 12.0);
                            p.target.FillRoundedRectangle(&rect(l, a, r, b, 12.0), &p.solid(if *on { MINT } else { WHITE }, if *on { 0.85 } else { 0.14 })?);
                            let k = if *on { r - 12.0 } else { l + 12.0 };
                            p.target.FillEllipse(&D2D1_ELLIPSE { point: at(x + k, y + top + h / 2.0), radiusX: 8.5, radiusY: 8.5 }, &p.solid(if *on { INK } else { WHITE }, 0.95)?);
                        }
                        Kind::Write { text, hint, button } => {
                            let on = writes == Some(l.row);
                            let end = if button.is_empty() { END } else { END - PUSH - 8.0 };
                            p.target.FillRoundedRectangle(&rect(MID, a, end, b, 17.0), &p.solid(WHITE, 0.07)?);
                            if on {
                                p.target.DrawRoundedRectangle(&rect(MID, a, end, b, 17.0), &p.solid(MINT, 0.8)?, 1.3, None);
                            }
                            let room = end - MID - 28.0;
                            let mut s = text.clone();
                            while p.wide(&s, false) > room - 4.0 {
                                s = s.chars().skip(1).collect();
                            }
                            if s.is_empty() {
                                write(hint, false, (MID + 14.0, top - 1.0, room, h), false, WHITE, 0.36)?;
                            } else {
                                write(&s, false, (MID + 14.0, top - 1.0, room, h), false, WHITE, 0.97)?;
                            }
                            if on && (t * 1.8).fract() < 0.55 {
                                let cx = x + MID + 15.5 + p.wide(&s, false);
                                p.target.DrawLine(at(cx, y + a + 7.0), at(cx, y + b - 7.0), &p.solid(MINT, 0.95)?, 1.8, None);
                            }
                            if !button.is_empty() {
                                p.target.FillRoundedRectangle(&rect(END - PUSH, a, END, b, 17.0), &p.solid(SKY, 0.18)?);
                                p.target.DrawRoundedRectangle(&rect(END - PUSH, a, END, b, 17.0), &p.solid(SKY, 0.7)?, 1.2, None);
                                write(button, false, (END - PUSH, top - 1.0, PUSH, h), true, mix(SKY, WHITE, 0.55), 1.0)?;
                            }
                        }
                        Kind::Note(s, warns) => {
                            let lay = p.layout(s, &p.small, WIDE - 56.0, h)?;
                            lay.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                            p.target.DrawTextLayout(at(x + 28.0, y + top), &lay, &p.solid(if *warns { mix(AMBER, WHITE, 0.25) } else { mix(MINT, WHITE, 0.3) }, 0.92)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                        }
                    }
                    top += h;
                }
            }
            Ok(())
        })
    }
}
