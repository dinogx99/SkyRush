//! What the agent drew over the screen: which drawings are there now, how far
//! the pen has come, and how much of each still shows.

use skyrush_client_core::draw::{Draw, Mark, Shape};

use super::figures::{self, Point, Stroke};
use super::view::Rect;

/// A drawing without `keep` stays this long, longer with words to read.
const STAY_S: f64 = 14.0;
/// A picture (a figure, freehand lines) is there to be looked at.
const PICTURE_S: f64 = 60.0;
const PER_CHAR_S: f64 = 0.07;
const FADE_S: f64 = 0.5;
const MAX: usize = 60;
/// The pen's pace in pixels per second, and the least and most time a drawing
/// takes. With more waiting behind it the pen hurries.
const PACE: f64 = 2600.0;
const TAKES_S: (f64, f64) = (0.22, 1.4);
const BEHIND_S: f64 = 1.6;

struct Drawn {
    mark: Mark,
    strokes: Vec<Stroke>,
    /// When the pen begins and how long it needs.
    since: f64,
    takes: f64,
    until: f64,
}

impl Drawn {
    fn grown(&self, now: f64) -> f64 {
        ((now - self.since) / self.takes.max(0.01)).clamp(0.0, 1.0)
    }
}

/// One drawing as it looks now.
pub struct Shown<'a> {
    pub mark: &'a Mark,
    pub strokes: &'a [Stroke],
    /// How much of it shows, 0 to 1.
    pub shows: f32,
    /// How much of its lines is drawn, 0 to 1.
    pub grown: f64,
}

#[derive(Default)]
pub struct Sketch {
    drawn: Vec<Drawn>,
    changed: bool,
}

fn place(s: &Shape) -> Point {
    match s {
        Shape::Box { x, y, w, h } | Shape::Ellipse { x, y, w, h } | Shape::Figure { x, y, w, h } => {
            (x + w / 2.0, y + h / 2.0)
        }
        Shape::Line { to, .. } => *to,
        Shape::Path { points, .. } => points.first().copied().unwrap_or_default(),
        Shape::Step { at, .. } | Shape::Words { at } => *at,
    }
}

impl Sketch {
    /// `strokes`: the lines of the drawing on the screen (`figures::strokes`,
    /// or those of a symbol).
    pub fn on(&mut self, d: &Draw, strokes: Vec<Stroke>, now: f64) {
        self.changed = true;
        match d {
            Draw::Mark(mark) => {
                if mark.id.is_some() {
                    self.drawn.retain(|d| d.mark.id != mark.id);
                }
                if self.drawn.len() >= MAX {
                    self.drawn.remove(0);
                }
                // One pen: a drawing begins when the one before it is done.
                let since = self.drawn.iter().map(|d| d.since + d.takes).fold(now, f64::max);
                let takes = if strokes.is_empty() {
                    0.0
                } else {
                    let takes = (figures::length(&strokes) / PACE).clamp(TAKES_S.0, TAKES_S.1);
                    if since - now > BEHIND_S { takes * 0.4 } else { takes }
                };
                let picture = matches!(mark.shape, Shape::Figure { .. } | Shape::Path { .. });
                let stay = if picture { PICTURE_S } else { STAY_S } + PER_CHAR_S * mark.text.chars().count() as f64;
                self.drawn.push(Drawn {
                    until: if mark.keep { f64::INFINITY } else { since + takes + stay },
                    since,
                    takes,
                    strokes,
                    mark: mark.clone(),
                });
            }
            Draw::Erase(id) => self.drawn.retain(|d| d.mark.id.as_deref() != Some(id)),
            Draw::EraseIn { x, y, w, h } => self.drawn.retain(|d| {
                let (px, py) = place(&d.mark.shape);
                !((*x..*x + *w).contains(&px) && (*y..*y + *h).contains(&py))
            }),
            Draw::Clear => self.drawn.clear(),
            Draw::Answer(_) => {}
        }
    }

    pub fn clear(&mut self) {
        self.changed |= !self.drawn.is_empty();
        self.drawn.clear();
    }

    /// Wipe what was drawn before `then`: another task works on the screen now.
    pub fn clear_before(&mut self, then: f64) {
        let before = self.drawn.len();
        self.drawn.retain(|d| d.since >= then);
        self.changed |= before != self.drawn.len();
    }

    pub fn is_empty(&self) -> bool {
        self.drawn.is_empty()
    }

    /// Where the pen is while something is being drawn.
    pub fn pen(&self, now: f64) -> Option<Point> {
        let d = (self.drawn.iter()).find(|d| d.takes > 0.0 && now >= d.since && now < d.since + d.takes)?;
        figures::begun(&d.strokes, d.grown(now)).1
    }

    /// What the drawings cover, for words that must not lie on them.
    pub fn covers(&self) -> Vec<Rect> {
        let of = |d: &Drawn| {
            let all = d.strokes.iter().flatten();
            let (mut a, mut b) = (place(&d.mark.shape), place(&d.mark.shape));
            for p in all {
                a = (a.0.min(p.0), a.1.min(p.1));
                b = (b.0.max(p.0), b.1.max(p.1));
            }
            Rect {
                x: a.0 - 20.0,
                y: a.1 - 20.0,
                w: b.0 - a.0 + 40.0,
                h: b.1 - a.1 + 40.0,
            }
        };
        self.drawn.iter().map(of).collect()
    }

    /// The drawings to paint; None when what is on the screen is still right.
    pub fn paint(&mut self, now: f64) -> Option<Vec<Shown<'_>>> {
        let before = self.drawn.len();
        self.drawn.retain(|d| now < d.until);
        let moving = self.moving(now);
        let changed = std::mem::take(&mut self.changed) || before != self.drawn.len();
        // Once more after the last move, so that nothing stays half shown.
        self.changed = moving;
        (changed || moving).then(|| {
            let shows = |d: &Drawn| {
                let into = if d.takes > 0.0 { 1.0 } else { (now - d.since) / 0.18 };
                into.min((d.until - now) / FADE_S).clamp(0.0, 1.0) as f32
            };
            (self.drawn.iter())
                .filter(|d| now >= d.since)
                .map(|d| Shown {
                    mark: &d.mark,
                    strokes: &d.strokes,
                    shows: shows(d),
                    grown: d.grown(now),
                })
                .collect()
        })
    }

    /// Something is drawn, appears or fades now.
    pub fn moving(&self, now: f64) -> bool {
        (self.drawn.iter()).any(|d| now < d.since + d.takes + 0.25 || d.until - now < FADE_S)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(id: Option<&str>, keep: bool) -> Draw {
        Draw::Mark(Mark {
            shape: Shape::Box {
                x: 10.0,
                y: 10.0,
                w: 20.0,
                h: 20.0,
            },
            text: String::new(),
            id: id.map(String::from),
            color: None,
            width: None,
            keep,
            fill: false,
            straight: false,
        })
    }

    fn line(long: f64) -> Vec<Stroke> {
        vec![vec![(0.0, 0.0), (long, 0.0)]]
    }

    #[test]
    fn drawings_fade_unless_they_are_kept() {
        let mut s = Sketch::default();
        s.on(&mark(None, false), vec![], 0.0);
        s.on(&mark(Some("a"), true), vec![], 0.0);
        assert_eq!(s.paint(1.0).map(|p| p.len()), Some(2));
        assert!(s.paint(2.0).is_none(), "nothing changed");
        assert!(
            s.paint(STAY_S - 0.25)
                .is_some_and(|p| p[0].shows < 0.6 && p[1].shows == 1.0)
        );
        assert_eq!(s.paint(STAY_S + 0.1).map(|p| p.len()), Some(1));
        s.on(&mark(Some("a"), true), vec![], 19.0);
        assert_eq!(s.paint(20.0).map(|p| p.len()), Some(1), "the same id replaces");
        s.on(&Draw::Erase("a".into()), vec![], 21.0);
        assert!(s.is_empty());
    }

    #[test]
    fn a_region_or_everything_is_wiped() {
        let mut s = Sketch::default();
        let all = |x| Draw::EraseIn {
            x,
            y: 0.0,
            w: 50.0,
            h: 50.0,
        };
        s.on(&mark(None, true), vec![], 0.0);
        s.on(&all(100.0), vec![], 0.0);
        assert!(!s.is_empty());
        s.on(&all(0.0), vec![], 0.0);
        assert!(s.is_empty());
        s.on(&mark(None, true), vec![], 0.0);
        s.clear_before(0.0);
        assert!(!s.is_empty(), "drawn for this task");
        s.clear_before(1.0);
        assert!(s.is_empty());
    }

    #[test]
    fn one_pen_draws_one_thing_after_the_other() {
        let mut s = Sketch::default();
        s.on(&mark(None, false), line(1300.0), 0.0); // half a second
        s.on(&mark(None, false), line(1300.0), 0.0);
        assert_eq!(s.pen(0.25), Some((650.0, 0.0)));
        assert_eq!(s.paint(0.25).map(|p| p.len()), Some(1), "the second waits");
        assert!(
            s.paint(0.75)
                .is_some_and(|p| p.len() == 2 && p[0].grown == 1.0 && p[1].grown < 0.6)
        );
        assert_eq!(s.pen(1.2), None, "done");
        assert!(s.covers()[0].w >= 1300.0);
    }
}
