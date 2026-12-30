//! What the screen looks like as a ground to write or draw on: where it is
//! empty, and whether it is light or dark there. Read from the pixels in a
//! few milliseconds, no model has to guess it.

use crate::world::Rect;

/// Pixels on one side of a cell.
const CELL: i32 = 16;

pub struct Ground {
    at: Rect,
    wide: i32,
    high: i32,
    /// How light every cell is, 0 to 255, and how much is going on in it.
    light: Vec<u8>,
    stir: Vec<u8>,
}

impl Ground {
    /// `px`: blue, green, red, nothing; its rows from the top.
    pub fn new(at: Rect, px: &[u8]) -> Ground {
        let (wide, high) = (at.w / CELL, at.h / CELL);
        let mut g = Ground { at, wide, high, light: Vec::new(), stir: Vec::new() };
        for cy in 0..high {
            for cx in 0..wide {
                let (mut sum, mut low, mut top) = (0u32, 255u8, 0u8);
                for y in (0..CELL).step_by(2) {
                    for x in (0..CELL).step_by(2) {
                        let i = (((cy * CELL + y) * at.w + cx * CELL + x) * 4) as usize;
                        let l = ((px[i] as u32 * 29 + px[i + 1] as u32 * 150 + px[i + 2] as u32 * 77) >> 8) as u8;
                        (sum, low, top) = (sum + l as u32, low.min(l), top.max(l));
                    }
                }
                g.light.push((sum * 4 / (CELL * CELL) as u32) as u8);
                g.stir.push(top - low);
            }
        }
        g
    }

    fn cells(&self, r: &Rect) -> impl Iterator<Item = usize> {
        let (x0, y0) = (((r.x - self.at.x) / CELL).clamp(0, self.wide), ((r.y - self.at.y) / CELL).clamp(0, self.high));
        let (x1, y1) = (((r.x + r.w - self.at.x + CELL - 1) / CELL).clamp(0, self.wide), ((r.y + r.h - self.at.y + CELL - 1) / CELL).clamp(0, self.high));
        let wide = self.wide;
        (y0..y1).flat_map(move |y| (x0..x1).map(move |x| (y * wide + x) as usize))
    }

    /// 0: black, 255: white.
    pub fn light(&self, r: &Rect) -> u8 {
        let (n, s) = self.cells(r).fold((0u32, 0u32), |(n, s), i| (n + 1, s + self.light[i] as u32));
        s.checked_div(n).unwrap_or(255) as u8
    }

    /// The share of it where something stands, 0 to 1.
    pub fn stir(&self, r: &Rect) -> f32 {
        let (n, s) = self.cells(r).fold((0u32, 0u32), |(n, s), i| (n + 1, s + (self.stir[i] > 24) as u32));
        if n == 0 { 1.0 } else { s as f32 / n as f32 }
    }

    /// The largest empty rectangle of one colour: the sheet to draw on.
    pub fn sheet(&self) -> Option<Rect> {
        // The colour most of the empty cells have, white before others.
        let calm = |i: usize| self.stir[i] < 10;
        let mut count = [0u32; 256];
        (0..self.light.len()).filter(|i| calm(*i)).for_each(|i| count[self.light[i] as usize] += if self.light[i] > 250 { 3 } else { 1 });
        let colour = (0..256).max_by_key(|i| count[*i])? as i32;
        let mut tall = vec![0i32; self.wide as usize];
        let mut best = (0, Rect::default());
        for y in 0..self.high {
            for x in 0..self.wide as usize {
                let i = (y * self.wide) as usize + x;
                tall[x] = if calm(i) && (self.light[i] as i32 - colour).abs() < 3 { tall[x] + 1 } else { 0 };
            }
            for x in 0..self.wide as usize {
                let mut low = tall[x];
                for (k, t) in tall[x..].iter().enumerate() {
                    low = low.min(*t);
                    if low == 0 {
                        break;
                    }
                    let (w, h) = (k as i32 + 1, low);
                    // A square is worth more than a long strip.
                    let worth = w * h * w.min(h);
                    if worth > best.0 {
                        best = (worth, Rect::new(self.at.x + x as i32 * CELL, self.at.y + (y - h + 1) * CELL, w * CELL, h * CELL));
                    }
                }
            }
        }
        (best.1.w >= 120 && best.1.h >= 120).then_some(best.1)
    }

    /// Where something of this size is best shown: on empty ground, near
    /// `by`, and over none of the places in `keep`.
    pub fn place(&self, size: (i32, i32), by: (i32, i32), keep: &[Rect]) -> Rect {
        let edge = 20;
        let (x1, y1) = ((self.at.w - size.0 - edge).max(edge), (self.at.h - size.1 - edge).max(edge));
        let mut best = (f32::MAX, Rect::new(self.at.x + edge, self.at.y + edge, size.0, size.1));
        let far = (self.at.w + self.at.h) as f32;
        for y in (edge..=y1).step_by(24) {
            for x in (edge..=x1).step_by(32) {
                let r = Rect::new(self.at.x + x, self.at.y + y, size.0, size.1);
                let over = keep.iter().any(|k| r.x < k.x + k.w + 12 && k.x < r.x + r.w + 12 && r.y < k.y + k.h + 12 && k.y < r.y + r.h + 12);
                let m = r.middle();
                let away = ((m.0 - by.0).abs() + (m.1 - by.1).abs()) as f32 / far;
                let cost = self.stir(&r) * 1.6 + away + if over { 5.0 } else { 0.0 };
                if cost < best.0 {
                    best = (cost, r);
                }
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_the_light_and_an_empty_place() {
        // Dark above with stripes, a white sheet below on the right.
        let (w, h) = (640, 480);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if y >= 160 && x >= 160 { 255 } else if y < 80 && x % 8 < 4 { 200 } else { 30 };
                px[(y * w + x) * 4..][..3].fill(v);
            }
        }
        let g = Ground::new(Rect::new(100, 0, w as i32, h as i32), &px);
        assert_eq!(g.sheet(), Some(Rect::new(260, 160, 480, 320)));
        assert!(g.light(&Rect::new(300, 200, 100, 100)) == 255 && g.light(&Rect::new(100, 100, 50, 40)) < 60);
        let keep = Rect::new(260, 160, 480, 320);
        let r = g.place((128, 100), (110, 20), &[keep]);
        assert!(g.stir(&r) < 0.1 && r.x + r.w <= 260, "{r:?}");
    }
}
