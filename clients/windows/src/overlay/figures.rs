//! Lines of what the agent draws: plain shapes by name, smooth freehand
//! paths, and how far the pen has come. Everything is points, so that it can
//! be drawn little by little.

use skyrush_client_core::draw::Shape;

pub type Point = (f64, f64);
pub type Stroke = Vec<Point>;

/// A plain shape by its name, in a square from 0 to 1. None: the name is no
/// plain shape (a symbol of the system's font, then).
pub fn plain(name: &str) -> Option<Vec<Stroke>> {
    let turn = |n: usize, from: f64, r: &dyn Fn(usize) -> f64| -> Stroke {
        (0..=n)
            .map(|i| {
                let a = from + std::f64::consts::TAU * i as f64 / n as f64;
                (0.5 + a.cos() * r(i), 0.5 + a.sin() * r(i))
            })
            .collect()
    };
    let up = -std::f64::consts::FRAC_PI_2;
    Some(match name.trim().to_lowercase().as_str() {
        "circle" => vec![turn(72, up, &|_| 0.5)],
        "square" | "rectangle" | "box" => vec![vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]],
        "triangle" => vec![vec![(0.5, 0.0), (1.0, 0.92), (0.0, 0.92), (0.5, 0.0)]],
        "diamond" => vec![turn(4, up, &|_| 0.5)],
        "pentagon" => vec![turn(5, up, &|_| 0.5)],
        "hexagon" => vec![turn(6, up, &|_| 0.5)],
        "star" => vec![turn(10, up, &|i| if i % 2 == 0 { 0.5 } else { 0.2 })],
        "line" => vec![vec![(0.0, 0.5), (1.0, 0.5)]],
        "arrow" => vec![
            vec![(0.0, 0.5), (1.0, 0.5)],
            vec![(0.72, 0.26), (1.0, 0.5), (0.72, 0.74)],
        ],
        "check" | "check mark" => vec![vec![(0.02, 0.55), (0.36, 0.9), (0.98, 0.14)]],
        "cross" | "x" => vec![vec![(0.1, 0.1), (0.9, 0.9)], vec![(0.9, 0.1), (0.1, 0.9)]],
        "plus" => vec![vec![(0.5, 0.05), (0.5, 0.95)], vec![(0.05, 0.5), (0.95, 0.5)]],
        "heart" => vec![
            (0..=80)
                .map(|i| {
                    let t = std::f64::consts::TAU * i as f64 / 80.0;
                    let x = 16.0 * t.sin().powi(3);
                    let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                    (0.5 + x / 34.0, 0.45 - y / 34.0)
                })
                .collect(),
        ],
        "spiral" => vec![
            (0..=160)
                .map(|i| {
                    let t = i as f64 / 160.0;
                    let a = t * 3.5 * std::f64::consts::TAU;
                    (0.5 + a.cos() * t * 0.5, 0.5 + a.sin() * t * 0.5)
                })
                .collect(),
        ],
        "wave" => vec![
            (0..=80)
                .map(|i| i as f64 / 80.0)
                .map(|t| (t, 0.5 - (t * 3.0 * std::f64::consts::TAU).sin() * 0.18))
                .collect(),
        ],
        _ => return None,
    })
}

/// A smooth line through these points (Catmull-Rom). Two points, or a path
/// that keeps its corners, stay as they are.
pub fn smooth(points: &[Point], straight: bool) -> Stroke {
    if straight || points.len() < 3 {
        return points.to_vec();
    }
    const PARTS: usize = 8;
    let closed = points.first() == points.last();
    let n = points.len();
    let at = |i: isize| -> Point {
        if closed {
            points[i.rem_euclid(n as isize - 1) as usize]
        } else {
            points[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let mut out = vec![points[0]];
    for i in 0..n as isize - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for k in 1..=PARTS {
            let t = k as f64 / PARTS as f64;
            let mix = |a: f64, b: f64, c: f64, d: f64| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            };
            out.push((mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1)));
        }
    }
    out
}

/// The lines of a shape on the screen. `text` is the name of a figure. Empty:
/// it has no line (words, a badge), or the figure is a symbol of the font.
pub fn strokes(shape: &Shape, text: &str, straight: bool, scale: f64) -> Vec<Stroke> {
    let within = |x: f64, y: f64, w: f64, h: f64, of: Vec<Stroke>| -> Vec<Stroke> {
        of.into_iter()
            .map(|s| s.into_iter().map(|p| (x + p.0 * w, y + p.1 * h)).collect())
            .collect()
    };
    match shape {
        Shape::Box { x, y, w, h } => {
            let o = 4.0 * scale;
            let square = plain("square").unwrap_or_default();
            within(x - o, y - o, w + 2.0 * o, h + 2.0 * o, square)
        }
        Shape::Ellipse { x, y, w, h } => {
            let circle = plain("circle").unwrap_or_default();
            within(*x, *y, *w, *h, circle)
        }
        Shape::Figure { x, y, w, h } => plain(text).map_or(Vec::new(), |of| within(*x, *y, *w, *h, of)),
        Shape::Line { from, to, arrow } => {
            let mut all = vec![vec![*from, *to]];
            if *arrow {
                let back = (from.1 - to.1).atan2(from.0 - to.0);
                let long = ((from.0 - to.0).hypot(from.1 - to.1) * 0.3).clamp(10.0 * scale, 28.0 * scale);
                let wing = |d: f64| (to.0 + (back + d).cos() * long, to.1 + (back + d).sin() * long);
                all.push(vec![wing(0.5), *to, wing(-0.5)]);
            }
            all
        }
        Shape::Path { points, .. } => vec![smooth(points, straight)],
        Shape::Step { .. } | Shape::Words { .. } => Vec::new(),
    }
}

pub fn length(strokes: &[Stroke]) -> f64 {
    let of = |s: &Stroke| {
        s.windows(2)
            .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
            .sum::<f64>()
    };
    strokes.iter().map(of).sum()
}

/// The first `share` (0 to 1) of the lines, and where the pen is then.
pub fn begun(strokes: &[Stroke], share: f64) -> (Vec<Stroke>, Option<Point>) {
    let mut left = length(strokes) * share.clamp(0.0, 1.0);
    let mut out: Vec<Stroke> = Vec::new();
    let mut pen = None;
    for stroke in strokes {
        let Some(first) = stroke.first() else { continue };
        let mut part = vec![*first];
        for p in stroke.windows(2) {
            let long = (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1);
            if long > left {
                let t = if long > 0.0 { left / long } else { 0.0 };
                part.push((p[0].0 + (p[1].0 - p[0].0) * t, p[0].1 + (p[1].1 - p[0].1) * t));
                pen = part.last().copied();
                out.push(part);
                return (out, pen);
            }
            left -= long;
            part.push(p[1]);
        }
        pen = part.last().copied();
        out.push(part);
    }
    (out, pen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plain_shape_stays_in_its_square() {
        for name in [
            "circle", "Square", "triangle", "diamond", "pentagon", "hexagon", "star", "line", "arrow", "check",
            "cross", "plus", "heart", "spiral", "wave",
        ] {
            let of = plain(name).unwrap_or_else(|| panic!("{name}"));
            for (x, y) in of.iter().flatten() {
                assert!(
                    (-0.01..=1.01).contains(x) && (-0.01..=1.01).contains(y),
                    "{name} {x} {y}"
                );
            }
        }
        assert!(plain("👍").is_none(), "a symbol of the font");
    }

    #[test]
    fn the_pen_draws_little_by_little() {
        let square = plain("square").unwrap();
        assert_eq!(length(&square), 4.0);
        let (part, pen) = begun(&square, 0.375);
        assert_eq!(pen, Some((1.0, 0.5)));
        assert_eq!(part, vec![vec![(0.0, 0.0), (1.0, 0.0), (1.0, 0.5)]]);
        assert_eq!(begun(&square, 1.0).0, square);
        assert_eq!(begun(&[], 0.5), (vec![], None));
    }

    #[test]
    fn a_freehand_path_is_round_and_meets_its_points() {
        let points = [(0.0, 0.0), (10.0, 10.0), (20.0, 0.0)];
        let line = smooth(&points, false);
        assert!(line.len() > 10 && line.contains(&(10.0, 10.0)));
        assert_eq!(line.last(), Some(&(20.0, 0.0)));
        assert_eq!(smooth(&points, true), points.to_vec(), "corners when asked");
    }

    #[test]
    fn an_arrow_has_a_head_and_words_have_no_line() {
        let arrow = Shape::Line {
            from: (0.0, 0.0),
            to: (100.0, 0.0),
            arrow: true,
        };
        let all = strokes(&arrow, "", false, 1.0);
        assert_eq!((all.len(), all[1][1]), (2, (100.0, 0.0)));
        assert!(strokes(&Shape::Words { at: (1.0, 1.0) }, "hi", false, 1.0).is_empty());
    }
}
