//! The draw lines of the brain (docs/draw.md): shapes and words over the
//! screen. Nothing here posts input. Lines on `#N` never arrive: for a client
//! that shares the whole computer the brain turns them into places.

use crate::plan::Mapping;

pub type Color = [u8; 4];

/// The frame's pixels while parsed, the screen's once `placed`.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Box {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Ellipse {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Line {
        from: (f64, f64),
        to: (f64, f64),
        arrow: bool,
    },
    /// Freehand, through these points. `wide`: a highlighter.
    Path {
        points: Vec<(f64, f64)>,
        wide: bool,
    },
    Step {
        n: u32,
        at: (f64, f64),
    },
    /// Words at a place, on a panel of their own.
    Words {
        at: (f64, f64),
    },
    /// A picture by its name (`Mark::text`): a plain shape or a symbol. A
    /// width of 0: wherever there is room for it.
    Figure {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub text: String,
    pub id: Option<String>,
    pub color: Option<Color>,
    pub width: Option<f64>,
    /// Stays until it is erased; the others fade after a while.
    pub keep: bool,
    /// Its inside is painted too.
    pub fill: bool,
    /// Corners stay corners: a freehand path is smoothed otherwise.
    pub straight: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Draw {
    Mark(Mark),
    /// An answer with no place: shown like any other reply.
    Answer(String),
    Erase(String),
    EraseIn {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Clear,
}

pub const VERBS: [&str; 17] = [
    "figure",
    "box",
    "highlight",
    "circle",
    "ellipse",
    "line",
    "arrow",
    "stroke",
    "step",
    "label",
    "card",
    "text",
    "pen",
    "marker",
    "erase",
    "answer",
    "clear",
];

/// The colour names of the grammar (src/skyrush/draw.py COLORS).
const COLORS: [(&str, [u8; 3]); 15] = [
    ("red", [0xFF, 0x3B, 0x30]),
    ("orange", [0xFF, 0x78, 0x2E]),
    ("yellow", [0xFF, 0xCC, 0x00]),
    ("green", [0x34, 0xC7, 0x59]),
    ("mint", [0x00, 0xC7, 0xBE]),
    ("teal", [0x30, 0xB0, 0xC7]),
    ("cyan", [0x32, 0xAD, 0xE6]),
    ("blue", [0x00, 0x7A, 0xFF]),
    ("indigo", [0x58, 0x56, 0xD6]),
    ("purple", [0xAF, 0x52, 0xDE]),
    ("pink", [0xFF, 0x2D, 0x55]),
    ("brown", [0xA2, 0x84, 0x5E]),
    ("gray", [0x8E, 0x8E, 0x93]),
    ("white", [0xFF, 0xFF, 0xFF]),
    ("black", [0x00, 0x00, 0x00]),
];
const MAX_NUMBERS: usize = 130;
const MAX_WORDS: usize = 4_000;

fn color(name: &str) -> Option<Color> {
    let name = name.to_ascii_lowercase();
    if let Some((_, [r, g, b])) = COLORS.iter().find(|(n, _)| *n == name) {
        return Some([*r, *g, *b, 0xFF]);
    }
    let hex = name.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let at = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([at(0)?, at(2)?, at(4)?, if hex.len() == 8 { at(6)? } else { 0xFF }])
}

/// Numbers, then the quoted words, then the options, as `format_line` in
/// src/skyrush/draw.py writes them.
pub(crate) fn parse(verb: &str, rest: &str, unquote: impl Fn(&str) -> Result<String, String>) -> Result<Draw, String> {
    if verb == "clear" {
        return Ok(Draw::Clear);
    }
    let start = rest.find('"').unwrap_or(rest.len());
    let (before, quoted) = rest.split_at(start);
    let mut text = String::new();
    let mut after = "";
    if !quoted.is_empty() {
        let mut escaped = false;
        let end = quoted[1..]
            .char_indices()
            .find(|(_, c)| {
                let end = !escaped && *c == '"';
                escaped = !escaped && *c == '\\';
                end
            })
            .map(|(i, _)| i + 2)
            .ok_or("unterminated string")?;
        text = unquote(&quoted[..end])?;
        after = &quoted[end..];
    }
    if text.chars().count() > MAX_WORDS {
        return Err("text too long".into());
    }
    let mut n: Vec<f64> = Vec::new();
    let (mut id, mut ink, mut width, mut keep) = (None, None, None, false);
    let (mut fill, mut straight) = (false, false);
    for t in before.split_whitespace().chain(after.split_whitespace()) {
        if let Ok(v) = t.parse::<f64>() {
            if !v.is_finite() || n.len() >= MAX_NUMBERS {
                return Err("bad number".into());
            }
            n.push(v);
        } else if let Some(name) = t.strip_prefix('@') {
            id = Some(name.to_string());
        } else if t == "keep" {
            keep = true;
        } else if t == "fill" {
            fill = true;
        } else if t == "straight" {
            straight = true;
        } else if let Some(c) = t.strip_prefix("color=") {
            ink = Some(color(c).ok_or("unknown color")?);
        } else if let Some(w) = t.strip_prefix("width=") {
            width = Some(w.parse::<f64>().map_err(|_| "bad width")?.clamp(1.0, 24.0));
        } else if t.starts_with('#') {
            return Err("drawing on #N needs a place".into());
        } else if !t.starts_with("icon=") && !t.starts_with("speed=") {
            return Err(format!("unknown {verb} option {t}"));
        }
    }
    let need = |count: usize| {
        if n.len() == count {
            Ok(())
        } else {
            Err(format!("{verb} needs {count} numbers"))
        }
    };
    let words = |text: &str| {
        if text.trim().is_empty() {
            Err(format!("{verb} needs text"))
        } else {
            Ok(())
        }
    };
    let shape = match verb {
        "box" | "highlight" | "ellipse" => {
            need(4)?;
            let (x, y, w, h) = (n[0], n[1], n[2], n[3]);
            if verb == "ellipse" {
                Shape::Ellipse { x, y, w, h }
            } else {
                Shape::Box { x, y, w, h }
            }
        }
        "circle" => {
            need(3)?;
            let r = n[2];
            Shape::Ellipse {
                x: n[0] - r,
                y: n[1] - r,
                w: 2.0 * r,
                h: 2.0 * r,
            }
        }
        "line" | "arrow" => {
            need(4)?;
            Shape::Line {
                from: (n[0], n[1]),
                to: (n[2], n[3]),
                arrow: verb == "arrow",
            }
        }
        "stroke" | "pen" | "marker" => {
            if n.len() < 4 || n.len() % 2 != 0 {
                return Err(format!("{verb} needs points"));
            }
            let mut points: Vec<(f64, f64)> = n.chunks(2).map(|p| (p[0], p[1])).collect();
            if verb != "stroke" {
                for i in 1..points.len() {
                    points[i] = (points[i - 1].0 + points[i].0, points[i - 1].1 + points[i].1);
                }
            }
            Shape::Path {
                points,
                wide: verb == "marker",
            }
        }
        "step" => {
            need(3)?;
            Shape::Step {
                n: n[0].clamp(1.0, 99.0) as u32,
                at: (n[1], n[2]),
            }
        }
        "label" | "card" | "text" => {
            need(2)?;
            words(&text)?;
            Shape::Words { at: (n[0], n[1]) }
        }
        "answer" => {
            words(&text)?;
            if n.is_empty() {
                return Ok(Draw::Answer(text));
            }
            need(2)?;
            Shape::Words { at: (n[0], n[1]) }
        }
        "figure" => {
            words(&text)?;
            if !n.is_empty() {
                need(4)?;
            }
            let side = |i: usize| n.get(i).copied().unwrap_or(0.0);
            Shape::Figure {
                x: side(0),
                y: side(1),
                w: side(2).max(0.0),
                h: side(3).max(0.0),
            }
        }
        "erase" => {
            if let Some(id) = id {
                return Ok(Draw::Erase(id));
            }
            need(4)?;
            return Ok(Draw::EraseIn {
                x: n[0],
                y: n[1],
                w: n[2],
                h: n[3],
            });
        }
        _ => return Err(format!("unknown verb {verb}")),
    };
    Ok(Draw::Mark(Mark {
        shape,
        text,
        id,
        color: ink,
        width,
        keep,
        fill,
        straight,
    }))
}

impl Draw {
    /// From the frame's pixels to the screen's.
    pub fn placed(&self, m: &Mapping) -> Draw {
        let (sx, sy) = (m.region[2] / m.frame[0] as f64, m.region[3] / m.frame[1] as f64);
        let at = |(x, y): (f64, f64)| (m.region[0] + x * sx, m.region[1] + y * sy);
        let area = |x: f64, y: f64, w: f64, h: f64| {
            let (x, y) = at((x, y));
            (x, y, w * sx, h * sy)
        };
        match self {
            Draw::Mark(mark) => {
                let shape = match &mark.shape {
                    Shape::Box { x, y, w, h } => {
                        let (x, y, w, h) = area(*x, *y, *w, *h);
                        Shape::Box { x, y, w, h }
                    }
                    Shape::Ellipse { x, y, w, h } => {
                        let (x, y, w, h) = area(*x, *y, *w, *h);
                        Shape::Ellipse { x, y, w, h }
                    }
                    Shape::Line { from, to, arrow } => Shape::Line {
                        from: at(*from),
                        to: at(*to),
                        arrow: *arrow,
                    },
                    Shape::Path { points, wide } => Shape::Path {
                        points: points.iter().map(|p| at(*p)).collect(),
                        wide: *wide,
                    },
                    Shape::Step { n, at: p } => Shape::Step { n: *n, at: at(*p) },
                    Shape::Words { at: p } => Shape::Words { at: at(*p) },
                    Shape::Figure { w, .. } if *w <= 0.0 => mark.shape.clone(),
                    Shape::Figure { x, y, w, h } => {
                        let (x, y, w, h) = area(*x, *y, *w, *h);
                        Shape::Figure { x, y, w, h }
                    }
                };
                Draw::Mark(Mark { shape, ..mark.clone() })
            }
            Draw::EraseIn { x, y, w, h } => {
                let (x, y, w, h) = area(*x, *y, *w, *h);
                Draw::EraseIn { x, y, w, h }
            }
            other => other.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::{self, Line};

    fn draw(line: &str) -> Draw {
        match lines::parse(line) {
            Ok(Line::Draw(d)) => d,
            other => panic!("{line}: {other:?}"),
        }
    }

    #[test]
    fn the_brains_lines_become_shapes() {
        let Draw::Mark(m) = draw(r#"box 10 20 30 40 "Press \"Send\" here" @a color=red width=4 keep"#) else {
            panic!()
        };
        assert_eq!(
            m.shape,
            Shape::Box {
                x: 10.0,
                y: 20.0,
                w: 30.0,
                h: 40.0
            }
        );
        assert_eq!(
            (m.text.as_str(), m.id.as_deref(), m.keep),
            ("Press \"Send\" here", Some("a"), true)
        );
        assert_eq!((m.color, m.width), (Some([0xFF, 0x3B, 0x30, 0xFF]), Some(4.0)));
        let Draw::Mark(m) = draw("stroke 1 1 9 1 5 9 1 1 color=yellow straight fill") else {
            panic!()
        };
        assert!(m.fill && m.straight && !m.keep);
        let Draw::Mark(m) = draw("pen 10 10 5 0 0 5") else {
            panic!()
        };
        assert_eq!(
            m.shape,
            Shape::Path {
                points: vec![(10.0, 10.0), (15.0, 10.0), (15.0, 15.0)],
                wide: false
            }
        );
        let Draw::Mark(m) = draw("figure \"👍\" keep") else {
            panic!()
        };
        assert_eq!((m.text.as_str(), m.keep), ("👍", true));
        assert!(matches!(m.shape, Shape::Figure { w, .. } if w == 0.0), "anywhere");
        assert_eq!(draw("erase @a"), Draw::Erase("a".into()));
        assert_eq!(draw("clear"), Draw::Clear);
        assert_eq!(draw(r#"answer "two\nlines""#), Draw::Answer("two\nlines".into()));
        for bad in [
            "box 1 2 3",
            "box #3 \"x\"",
            "label 1 2",
            "arrow 1 2 3 4 loud",
            "box 1 2 3 4 \"open",
            "circle 1 2 nan",
            "figure 1 2 \"star\"",
            "figure 1 2 3 4",
        ] {
            assert!(lines::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn places_follow_the_screens_size() {
        let m = Mapping {
            region: [100.0, 0.0, 2000.0, 1000.0],
            frame: [1000, 500],
        };
        let Draw::Mark(mark) = draw("arrow 10 10 20 30").placed(&m) else {
            panic!()
        };
        assert_eq!(
            mark.shape,
            Shape::Line {
                from: (120.0, 20.0),
                to: (140.0, 60.0),
                arrow: true
            }
        );
    }
}
