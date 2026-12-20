//! Paints what the agent draws over the screen (`overlay::sketch`).

use skyrush_client_core::draw::Shape;

use super::draw::{ACCENT, INK, NIGHT, ON_ACCENT, Painter, Rgba};
use crate::overlay::figures::{self, Stroke};
use crate::overlay::sketch::Shown;
use crate::overlay::view::Rect;

fn faded(c: Rgba, by: f32) -> Rgba {
    (c.0, c.1, c.2, c.3 * by)
}

/// `area`: the screen's part the canvas covers. Every line has a dark edge,
/// so it is seen on white as on black.
pub fn paint(p: &Painter, s: f32, area: Rect, marks: &[Shown]) {
    let at = |(x, y): (f64, f64)| ((x - area.x) as f32, (y - area.y) as f32);
    // The words come last: no line runs across them.
    let mut said: Vec<(&str, Rect, Rgba, f32)> = Vec::new();
    for m in marks {
        let (mark, shows) = (m.mark, m.shows);
        let own = mark.color.map(|[r, g, b, a]| {
            let part = |v: u8| v as f32 / 255.0;
            (part(r), part(g), part(b), part(a))
        });
        let ink = faded(own.unwrap_or(ACCENT), shows);
        let edge = (NIGHT.0, NIGHT.1, NIGHT.2, 0.5 * shows);
        let done = m.grown >= 1.0;
        let lines: Vec<Stroke> = if done {
            m.strokes.to_vec()
        } else {
            figures::begun(m.strokes, m.grown).0
        };
        let lines: Vec<Vec<(f32, f32)>> = lines.iter().map(|l| l.iter().map(|q| at(*q)).collect()).collect();
        let pen = mark.width.unwrap_or(5.0) as f32 * s;
        match &mark.shape {
            Shape::Path { wide: true, .. } => p.strokes(&lines, pen.max(18.0 * s), faded(ink, 0.45)),
            // A symbol: its lines are drawn first, then it gets its colours.
            Shape::Figure { x, y, w, h } if figures::plain(&mark.text).is_none() => {
                if !done {
                    p.strokes(&lines, pen + 2.5 * s, edge);
                    p.strokes(&lines, pen * 0.8, ink);
                } else {
                    let (x, y) = at((*x, *y));
                    p.symbol(&mark.text, (x, y, *w as f32, *h as f32), shows);
                }
                continue;
            }
            Shape::Step { n, at: place } => {
                let (x, y) = at(*place);
                let r = 18.0 * s;
                p.dot(x, y, r + 2.5 * s, edge);
                p.dot(x, y, r, ink);
                if let Ok(t) = p.text(&n.to_string(), 19.0 * s, 700, 60.0 * s, false) {
                    p.write(&t, x - t.w / 2.0, y - t.h / 2.0, t.w + 1.0, faded(ON_ACCENT, shows));
                }
            }
            Shape::Words { .. } => {}
            shape => {
                let inside = if mark.fill {
                    Some(faded(ink, 0.55))
                } else {
                    matches!(shape, Shape::Box { .. }).then(|| faded(ink, 0.10))
                };
                if let Some(c) = inside.filter(|_| done) {
                    p.fill(&lines, c);
                }
                p.strokes(&lines, pen + 3.0 * s, edge);
                p.strokes(&lines, pen, ink);
            }
        }
        let named = matches!(mark.shape, Shape::Figure { .. });
        if !done || named || mark.text.trim().is_empty() {
            continue;
        }
        // What the words are about; they stand beside it.
        let about = match &mark.shape {
            Shape::Words { at: q } => Rect {
                x: at(*q).0 as f64,
                y: at(*q).1 as f64,
                w: 0.0,
                h: 0.0,
            },
            Shape::Step { at: q, .. } => Rect {
                x: (at(*q).0 - 18.0 * s) as f64,
                y: (at(*q).1 - 18.0 * s) as f64,
                w: (36.0 * s) as f64,
                h: (36.0 * s) as f64,
            },
            // An arrow's words stand where it begins, not on what it points at.
            Shape::Line { from, .. } => Rect {
                x: at(*from).0 as f64,
                y: at(*from).1 as f64,
                w: 0.0,
                h: 0.0,
            },
            _ => around(&lines),
        };
        said.push((&mark.text, about, own.unwrap_or(ACCENT), shows));
    }
    let mut taken: Vec<Rect> = Vec::new();
    for (text, about, tone, shows) in said {
        words(p, s, area, text, about, &mut taken, tone, shows);
    }
}

fn around(lines: &[Vec<(f32, f32)>]) -> Rect {
    let all = || lines.iter().flatten();
    let low = |of: fn(&(f32, f32)) -> f32| all().map(of).fold(f32::INFINITY, f32::min);
    let high = |of: fn(&(f32, f32)) -> f32| all().map(of).fold(f32::NEG_INFINITY, f32::max);
    let (x, y) = (low(|p| p.0), low(|p| p.1));
    Rect {
        x: x as f64,
        y: y as f64,
        w: (high(|p| p.0) - x) as f64,
        h: (high(|p| p.1) - y) as f64,
    }
}

/// Where words of `size` stand beside `about` inside the screen: under it,
/// over it, right or left of it, whichever is free first.
fn beside(about: Rect, size: (f64, f64), area: (f64, f64), gap: f64, taken: &[Rect]) -> Rect {
    let (w, h) = size;
    let inside = |x: f64, y: f64| Rect {
        x: x.min(area.0 - w - gap).max(gap),
        y: y.min(area.1 - h - gap).max(gap),
        w,
        h,
    };
    let middle = about.y + (about.h - h) / 2.0;
    let places = [
        (about.x, about.y + about.h + gap),
        (about.x, about.y - h - gap),
        (about.x + about.w + gap, middle),
        (about.x - w - gap, middle),
    ];
    let meets = |a: Rect, b: Rect| a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
    let free = |r: &Rect| !meets(*r, about) && !taken.iter().any(|t| meets(*r, *t));
    let all = places.map(|(x, y)| inside(x, y));
    all.into_iter().find(free).unwrap_or(all[0])
}

/// Large words on a dark panel with an edge in the drawing's colour.
#[allow(clippy::too_many_arguments)] // what, where, beside what, and how it looks
fn words(p: &Painter, s: f32, area: Rect, text: &str, about: Rect, taken: &mut Vec<Rect>, tone: Rgba, shows: f32) {
    let size = if text.chars().count() <= 90 { 21.0 } else { 17.5 };
    let Ok(t) = p.text(text, size * s, 600, 460.0 * s, false) else {
        return;
    };
    let (w, h) = (t.w + 28.0 * s, t.h + 16.0 * s);
    let r = beside(about, (w as f64, h as f64), (area.w, area.h), 10.0 * s as f64, taken);
    taken.push(r);
    let (x, y) = (r.x as f32, r.y as f32);
    p.panel(x, y, w, h, 12.0 * s, (NIGHT.0, NIGHT.1, NIGHT.2, 0.95 * shows));
    p.outline(
        x,
        y,
        w,
        h,
        12.0 * s,
        1.8 * s,
        faded((tone.0, tone.1, tone.2, 0.9), shows),
    );
    p.write(&t, x + 14.0 * s, y + 8.0 * s, t.w + 1.0, faded(INK, shows));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// A drawing as the agent writes it, painted half way and whole. With
    /// SKYRUSH_LOOK=FOLDER the pictures are kept (raw BGRA, 900 x 600).
    #[test]
    fn a_whole_drawing_is_painted() {
        use crate::overlay::sketch::Sketch;
        use skyrush_client_core::draw::Draw;
        use skyrush_client_core::lines::{self, Line};

        let p = Painter::new(1.0).unwrap();
        let canvas = super::super::draw::Canvas::new(900, 600).unwrap();
        let area = at(0.0, 0.0, 900.0, 600.0);
        let mut sketch = Sketch::default();
        for line in [
            r#"figure 30 30 260 260 "👍""#,
            r#"figure 320 60 180 180 "heart" color=red fill"#,
            r#"box 560 60 280 120 "The cheapest one: 579 €""#,
            r#"arrow 560 330 700 190 "Click here first" color=yellow"#,
            r#"step 1 60 360 "Open the settings""#,
            "stroke 60 480 120 420 180 520 240 430 300 520 color=green width=7",
            r#"circle 420 430 70 "Look at this""#,
            r#"figure 620 360 200 200 "🐱""#,
        ] {
            let Ok(Line::Draw(d)) = lines::parse(line) else {
                panic!("{line}")
            };
            let Draw::Mark(m) = &d else { panic!("{line}") };
            let strokes = match &m.shape {
                Shape::Figure { x, y, w, h } if figures::plain(&m.text).is_none() => {
                    p.symbol_lines(&m.text, at(*x, *y, *w, *h))
                }
                shape => figures::strokes(shape, &m.text, m.straight, 1.0),
            };
            sketch.on(&d, strokes, 0.0);
        }
        let keep = std::env::var_os("SKYRUSH_LOOK");
        for (name, now) in [("half", 0.45), ("whole", 9.0)] {
            let marks = sketch.paint(now).unwrap();
            p.paint(&canvas, |p| paint(p, 1.0, area, &marks)).unwrap();
            let pixels = canvas.pixels();
            assert!(pixels.chunks(4).filter(|c| c[3] > 0).count() > 2_000, "{name}");
            if let Some(folder) = &keep {
                std::fs::write(std::path::Path::new(folder).join(format!("{name}.bgra")), &pixels).unwrap();
            }
        }
    }

    #[test]
    fn words_stand_beside_what_they_name() {
        let screen = (1000.0, 600.0);
        let low = beside(at(100.0, 100.0, 50.0, 50.0), (200.0, 40.0), screen, 10.0, &[]);
        assert_eq!((low.x, low.y), (100.0, 160.0));
        let over = beside(at(100.0, 520.0, 50.0, 60.0), (200.0, 40.0), screen, 10.0, &[]);
        assert_eq!((over.x, over.y), (100.0, 470.0), "no room under it");
        let beside_it = beside(at(0.0, 0.0, 400.0, 600.0), (200.0, 40.0), screen, 10.0, &[]);
        assert_eq!(beside_it.x, 410.0, "it fills the height");
        let next = beside(at(100.0, 100.0, 50.0, 50.0), (200.0, 40.0), screen, 10.0, &[low]);
        assert!(next.y < 100.0, "other words are there already");
    }
}
