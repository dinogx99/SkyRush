//! Where the speech bubble stands and how long. It is laid on an empty place
//! near the thing it speaks of and takes the colour that is seen best there.

use std::sync::Arc;

use windows::Win32::Foundation::HWND;
use windows::core::Result;

use super::paint::bubble::{EDGE, on_cross};
use super::paint::{Canvas, Painter, lay};
use crate::eye::ground::Ground;
use crate::world::Rect;

/// Words to the owner, and the things they are about.
pub struct Bubble {
    pub text: String,
    pub about: Vec<Rect>,
    /// What the screen looks like behind it.
    pub ground: Ground,
    pub scale: f32,
    pub born: u64,
    pub until: u64,
}

/// So long somebody needs to read this.
pub fn reading(s: &str) -> u64 {
    2600 + s.chars().count() as u64 * 62
}

pub struct Speech {
    pub h: HWND,
    pub line: HWND,
    pub shown: bool,
    pub lined: bool,
    now: Option<(Arc<Bubble>, Rect, bool, Canvas)>,
    /// The arrow, and the last moment at which it was drawn.
    arrow: Option<(Canvas, i32, i32)>,
    over: bool,
}

impl Speech {
    pub fn new(h: HWND, line: HWND) -> Speech {
        Speech { h, line, shown: false, lined: false, now: None, arrow: None, over: false }
    }

    /// Was the X pressed? The place is one in the window.
    pub fn closes(&self, x: f32, y: f32) -> bool {
        self.now.as_ref().is_some_and(|(b, at, ..)| on_cross(x / b.scale, y / b.scale, at.w as f32 / b.scale))
    }

    /// Where the bubble stands; for trials.
    pub fn at(&self) -> Option<(Rect, bool, (i32, i32))> {
        Some((self.now.as_ref()?.1, self.now.as_ref()?.2, self.arrow.as_ref().map_or((0, 0), |a| (a.1, a.2))))
    }

    /// Draws what is to be seen now. Gives whether the bubble and the arrow
    /// are there.
    pub fn draw(&mut self, p: &Painter, bubble: Option<&Arc<Bubble>>, now: u64, mouse: (i32, i32), free: Rect, seen: &dyn Fn(&str, &Canvas)) -> Result<(bool, bool)> {
        let Some(b) = bubble.filter(|b| b.until > now) else {
            (self.now, self.arrow) = (None, None);
            return Ok((false, false));
        };
        let s = b.scale;
        let age = now.saturating_sub(b.born) as f32 / 1000.0;
        let fresh = self.now.as_ref().is_none_or(|n| !Arc::ptr_eq(&n.0, b));
        if fresh {
            let want = p.speech(&b.text);
            let size = ((want.0 * s) as i32, (want.1 * s) as i32);
            let by = b.about.first().map_or((free.x + free.w / 2, free.y + free.h * 2 / 5), Rect::middle);
            // The capsule has its place below.
            // Around the thing there is room for the arrow.
            let r = (56.0 * s) as i32;
            let mut keep: Vec<Rect> = b.about.iter().map(|a| Rect::new(a.x - r, a.y - r, a.w + 2 * r, a.h + 2 * r)).collect();
            keep.push(Rect::new(free.x + free.w / 2 - (290.0 * s) as i32, free.y + free.h - (96.0 * s) as i32, (580.0 * s) as i32, (96.0 * s) as i32));
            let at = b.ground.place(size, by, &keep);
            // Light behind it: black. Dark behind it: white.
            let dark = b.ground.light(&at) > 118;
            let c = Canvas::new(((want.0 + 2.0 * EDGE) * s).ceil() as i32, ((want.1 + 2.0 * EDGE) * s).ceil() as i32)?;
            (self.now, self.arrow) = (Some((b.clone(), at, dark, c)), None);
        }
        let (_, at, dark, c) = self.now.as_ref().unwrap();
        let edge = (EDGE * s) as i32;
        let (wide, high) = (at.w as f32 / s, at.h as f32 / s);
        let over = on_cross((mouse.0 - at.x + edge) as f32 / s, (mouse.1 - at.y + edge) as f32 / s, wide);
        // A picture that stands still is not drawn again.
        if fresh || age < 0.7 || over != self.over || b.until - now < 400 {
            self.over = over;
            p.bubble(c, s, &b.text, (wide, high), *dark, age, over)?;
            let come = (age * 6.0).min(1.0).min((b.until - now) as f32 / 260.0);
            lay(self.h, c, at.x - edge, at.y - edge + ((1.0 - (age * 6.0).min(1.0)) * 14.0 * s) as i32, come);
            seen("bubble", c);
        }
        let Some(to) = b.about.first().filter(|t| t.w < free.w * 3 / 4 && t.h < free.h * 3 / 5) else { return Ok((true, false)) };
        // From the side of the bubble that is nearest to the thing.
        let (tx, ty) = to.middle();
        let from = (tx.clamp(at.x + (30.0 * s) as i32, at.x + at.w - (30.0 * s) as i32), if ty > at.y + at.h { at.y + at.h } else if ty < at.y { at.y } else { ty });
        let from = if ty >= at.y && ty <= at.y + at.h { (if tx < at.x { at.x } else { at.x + at.w }, ty) } else { from };
        let room = (90.0 * s) as i32;
        let (x0, y0) = (to.x.min(from.0) - room, to.y.min(from.1) - room);
        let (x1, y1) = ((to.x + to.w).max(from.0) + room, (to.y + to.h).max(from.1) + room);
        if self.arrow.is_none() {
            self.arrow = Some((Canvas::new(x1 - x0, y1 - y0)?, x0, y0));
        }
        if age < 1.0 || b.until - now < 400 {
            let (a, ..) = self.arrow.as_ref().unwrap();
            let own = |x: i32, y: i32| ((x - x0) as f32 / s, (y - y0) as f32 / s);
            let (l, t) = own(to.x, to.y);
            p.arrow(a, s, own(from.0, from.1), (l, t, to.w as f32 / s, to.h as f32 / s), (age - 0.1).max(0.0))?;
            lay(self.line, a, x0, y0, ((b.until - now) as f32 / 260.0).min(1.0));
            seen("arrow", a);
        }
        Ok((true, true))
    }
}
