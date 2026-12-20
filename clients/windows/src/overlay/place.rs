//! Where words fit on the screen: an empty part near what they are about,
//! never over the pointer, the drawings or the bar.

use super::view::Rect;

/// The screen, small: how bright each point is (0 to 255), row by row.
pub struct Look {
    pub cols: usize,
    pub rows: usize,
    pub light: Vec<u8>,
}

/// The points of a [`Look`] of the whole screen.
pub const COLS: usize = 192;
pub const ROWS: usize = 108;

/// Sums over the upper left of every point, so that any area is four reads.
struct Sums {
    cols: usize,
    of: Vec<f64>,
}

impl Sums {
    fn new(cols: usize, rows: usize, at: impl Fn(usize, usize) -> f64) -> Sums {
        let wide = cols + 1;
        let mut of = vec![0.0; wide * (rows + 1)];
        for y in 0..rows {
            let mut row = 0.0;
            for x in 0..cols {
                row += at(x, y);
                of[(y + 1) * wide + x + 1] = of[y * wide + x + 1] + row;
            }
        }
        Sums { cols, of }
    }

    fn mean(&self, x: usize, y: usize, w: usize, h: usize) -> f64 {
        let at = |x: usize, y: usize| self.of[y * (self.cols + 1) + x];
        (at(x + w, y + h) + at(x, y) - at(x + w, y) - at(x, y + h)) / (w * h).max(1) as f64
    }
}

/// The share of the smaller area that both cover.
fn overlap(a: Rect, b: Rect) -> f64 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    if w <= 0.0 || h <= 0.0 {
        0.0
    } else {
        w * h / (a.w * a.h).min(b.w * b.h).max(1.0)
    }
}

/// The upper left corner for words of `size` inside `work`, and whether the
/// screen is bright there. `near`: what they are about. `avoid`: must stay
/// free.
pub fn fit(look: &Look, work: Rect, size: (f64, f64), near: (f64, f64), avoid: &[Rect]) -> ((f64, f64), bool) {
    let (cols, rows) = (look.cols, look.rows);
    let light = |x: usize, y: usize| look.light[y * cols + x] as f64;
    // Letters, pictures and edges change from one point to the next; an empty
    // part does not.
    let busy = Sums::new(cols, rows, |x, y| {
        let right = if x + 1 < cols {
            (light(x + 1, y) - light(x, y)).abs()
        } else {
            0.0
        };
        let down = if y + 1 < rows {
            (light(x, y + 1) - light(x, y)).abs()
        } else {
            0.0
        };
        (right + down).min(60.0) / 60.0
    });
    let bright = Sums::new(cols, rows, |x, y| light(x, y) / 255.0);
    let (cw, ch) = (work.w / cols as f64, work.h / rows as f64);
    let w = ((size.0 / cw).ceil() as usize).clamp(1, cols);
    let h = ((size.1 / ch).ceil() as usize).clamp(1, rows);
    let far = work.w.hypot(work.h);
    let mut best = (f64::INFINITY, (0, 0));
    for y in (0..=rows - h).step_by(2) {
        for x in (0..=cols - w).step_by(3) {
            let at = Rect {
                x: work.x + x as f64 * cw,
                y: work.y + y as f64 * ch,
                w: size.0,
                h: size.1,
            };
            let (dx, dy) = (at.x + at.w / 2.0 - near.0, at.y + at.h / 2.0 - near.1);
            let covered: f64 = avoid.iter().map(|r| overlap(at, *r)).sum();
            let edge = if x == 0 || y == 0 || x == cols - w || y == rows - h {
                0.06
            } else {
                0.0
            };
            let cost = 2.2 * busy.mean(x, y, w, h) + 1.1 * dx.hypot(dy) / far + 6.0 * covered + edge;
            if cost < best.0 {
                best = (cost, (x, y));
            }
        }
    }
    let (x, y) = best.1;
    let corner = (
        (work.x + x as f64 * cw).min(work.x + work.w - size.0).max(work.x),
        (work.y + y as f64 * ch).min(work.y + work.h - size.1).max(work.y),
    );
    (corner, bright.mean(x, y, w, h) > 0.45)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1920.0,
        h: 1080.0,
    };

    /// Text everywhere but in one white area (shares of the screen).
    fn page(free: (f64, f64, f64, f64)) -> Look {
        let inside = |x: usize, y: usize| {
            let (u, v) = (x as f64 / COLS as f64, y as f64 / ROWS as f64);
            (free.0..free.0 + free.2).contains(&u) && (free.1..free.1 + free.3).contains(&v)
        };
        let light = (0..COLS * ROWS)
            .map(|i| (i % COLS, i / COLS))
            .map(|(x, y)| {
                if inside(x, y) {
                    255
                } else {
                    ((x * 7 + y * 13) % 5 * 50) as u8
                }
            })
            .collect();
        Look {
            cols: COLS,
            rows: ROWS,
            light,
        }
    }

    #[test]
    fn words_go_where_the_page_is_empty() {
        let look = page((0.6, 0.1, 0.4, 0.4));
        let ((x, y), bright) = fit(&look, WORK, (500.0, 120.0), (960.0, 540.0), &[]);
        assert!((1140.0..1430.0).contains(&x) && (100.0..440.0).contains(&y), "{x} {y}");
        assert!(bright, "dark words stand on it");
    }

    #[test]
    fn on_an_empty_screen_they_stand_near_what_they_are_about() {
        let look = page((0.0, 0.0, 1.0, 1.0));
        let ((x, y), _) = fit(&look, WORK, (400.0, 100.0), (500.0, 700.0), &[]);
        assert!((x + 200.0 - 500.0).abs() < 60.0 && (y + 50.0 - 700.0).abs() < 60.0);
        let drawn = Rect {
            x: 350.0,
            y: 550.0,
            w: 300.0,
            h: 300.0,
        };
        let ((x, y), _) = fit(&look, WORK, (400.0, 100.0), (500.0, 700.0), &[drawn]);
        let there = Rect {
            x,
            y,
            w: 400.0,
            h: 100.0,
        };
        assert_eq!(overlap(there, drawn), 0.0, "beside the drawing, not on it");
    }

    #[test]
    fn words_larger_than_the_screen_still_get_a_place() {
        let look = page((0.0, 0.0, 0.0, 0.0));
        let ((x, y), _) = fit(&look, WORK, (4000.0, 3000.0), (0.0, 0.0), &[]);
        assert_eq!((x, y), (0.0, 0.0));
    }
}
