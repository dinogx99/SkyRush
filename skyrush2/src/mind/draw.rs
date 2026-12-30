//! The artist: draws on any sheet with a pen. The mind says which shapes the
//! thing is made of and the place each one fills, as small minds that see are
//! good at places and bad at lines; the lines themselves are made here.

use std::f64::consts::TAU;

use crate::words::{fold, tokens};
use crate::world::Rect;

pub const RULES: &str = r#"You are the drawing hand of Sky. You make a clear, simple drawing on an empty square sheet: 0 0 is its upper left, 1000 1000 its lower right. You build the thing from shapes. You write:

place "THING" X1 Y1 X2 Y2 — first, for every thing of the drawing, where it stands. Things beside each other have places beside each other that do not touch; together they fill the sheet
PEN SHAPE "WHAT IT IS" X1 Y1 X2 Y2 — the shape fills the place from its upper left X1 Y1 to its lower right X2 Y2
SHAPE is one of: oval, box, triangle (its point is above), smile (a mouth that laughs), arch (a bow that is high in the middle), star, heart, cloud, waves, rays (short lines all around)
PEN arrow "WHAT IT IS" X Y X Y — from the first place to the second
PEN path "WHAT IT IS" X Y X Y X Y … — a soft line through these places, for all other forms
PEN lines "WHAT IT IS" X Y X Y X Y … — straight from place to place
done — the last line

All shapes of a thing stay inside of its place. Its first shape is its outline and fills the whole place: the head of a face, the walls of a house, the body of an animal. Then the small parts, inside of the large ones they belong to. What is there twice gets two lines, the same height left and right. Every line once, 6 to 18 lines, then done.
How things are built: a face is one large oval that fills its place, with eyes, a nose and a mouth inside. A roof is a triangle as wide as the wall under it. A tree is a narrow box with a large cloud above it. A flower is a small oval with ovals around it and a path below. A person is an oval on top of lines. An animal is ovals that touch.

A sitting cat:
place "cat" 260 50 840 950
black oval "body" 320 480 680 940
black oval "head" 340 150 660 460
black triangle "left ear" 350 50 460 200
black triangle "right ear" 540 50 650 200
black oval "left eye" 420 260 460 310
black oval "right eye" 540 260 580 310
black triangle "nose" 480 335 520 365
black smile "mouth" 440 360 560 410
black lines "left whiskers" 430 350 260 320
black lines "right whiskers" 570 350 740 320
black path "tail" 670 860 800 820 830 680 780 580
done

A man beside a tent, under the sun:
place "tent" 60 380 560 900
place "man" 660 380 860 900
place "sun" 400 40 640 280
black triangle "tent" 60 380 560 900
black triangle "door of the tent" 240 620 380 900
black oval "head" 690 380 830 520
black oval "left eye" 725 430 740 445
black oval "right eye" 780 430 795 445
black smile "mouth" 730 465 790 495
black lines "body" 760 520 760 740
black lines "arms" 660 660 760 570 860 660
black lines "legs" 680 900 760 740 840 900
black oval "sun" 450 90 590 230
black rays "sunshine" 400 40 640 280
done"#;

const SHAPES: [&str; 10] = ["oval", "box", "triangle", "smile", "arch", "star", "heart", "cloud", "waves", "rays"];

/// Only pens that are there can be named.
pub fn grammar(pens: &[&str], words: bool) -> String {
    let quoted = |all: &[&str]| all.iter().map(|p| format!("\"{}\"", p.replace(['"', '\\', '\n'], ""))).collect::<Vec<_>>().join(" | ");
    let word = if words { " | \"word \" str \" \" n \" \" n \" \" n \" \" n" } else { "" };
    let pens = if pens.is_empty() { quoted(&["black"]) } else { quoted(pens) };
    format!(
        "root ::= (\"place \" str \" \" n \" \" n \" \" n \" \" n \"\\n\"){{1,5}} (part \"\\n\"){{4,20}} \"done\"\n\
         part ::= pen \" \" (shape \" \" str \" \" n \" \" n \" \" n \" \" n | (\"path \" | \"lines \") str (\" \" n \" \" n){{2,10}} | \"arrow \" str (\" \" n \" \" n){{2}}{word})\n\
         pen ::= {pens}\nshape ::= {}\n\
         n ::= [0-9] [0-9]? [0-9]? | \"1000\"\nstr ::= \"\\\"\" [^\"\\n]{{2,30}} \"\\\"\"\n",
        quoted(&SHAPES)
    )
}

/// Pens for what is drawn over the screen.
pub const COLOURS: [(u32, &[&str]); 11] = [
    (0x2F7BFF, &["blue", "أزرق", "ازرق", "زرقاء", "bleu"]),
    (0xF03A3A, &["red", "أحمر", "احمر", "حمراء", "rouge"]),
    (0x22B455, &["green", "أخضر", "اخضر", "خضراء", "vert"]),
    (0xFFD023, &["yellow", "أصفر", "اصفر", "صفراء", "jaune"]),
    (0xFF8A1F, &["orange", "برتقالي", "ليموني"]),
    (0x9A4DFF, &["purple", "violet", "بنفسجي"]),
    (0xFF5FA8, &["pink", "وردي", "rose"]),
    (0x8A5A34, &["brown", "بني", "قهوي"]),
    (0xFFFFFF, &["white", "أبيض", "ابيض", "بيضاء", "blanc"]),
    (0x8C93A0, &["gray", "grey", "رمادي"]),
    (0x15181E, &["black", "أسود", "اسود", "سوداء", "noir"]),
];

/// The colour somebody spoke of.
pub fn colour(said: &str) -> Option<u32> {
    let t = tokens(&fold(said));
    COLOURS.iter().find(|c| c.1.iter().any(|n| t.iter().any(|w| *w == fold(n) || w.strip_prefix("ال").is_some_and(|w| w == fold(n))))).map(|c| c.0)
}

/// One plain shape needs no mind: which one, and how much of the place it
/// fills, wide and high.
pub fn simple(said: &str) -> Option<(&'static str, f64, f64)> {
    const KNOWN: [(&str, f64, &[&str]); 9] = [
        ("oval", 1.0, &["circle", "دائره", "دويره", "ring", "cercle", "circulo", "kreis"]),
        ("oval", 1.6, &["oval", "ellipse", "بيضاوي"]),
        ("box", 1.0, &["square", "مربع", "carre"]),
        ("box", 1.6, &["rectangle", "box", "مستطيل"]),
        ("triangle", 1.0, &["triangle", "مثلث"]),
        ("star", 1.0, &["star", "نجمه", "etoile"]),
        ("heart", 1.0, &["heart", "قلب", "coeur"]),
        ("cloud", 1.5, &["cloud", "سحابه", "غيمه"]),
        ("line", 6.0, &["line", "خط"]),
    ];
    // Words that change nothing about which shape it is.
    const AROUND: [&str; 54] = [
        "please", "can", "could", "you", "sky", "now", "draw", "sketch", "me", "us", "for", "a", "an", "the", "one", "on", "in", "over", "and", "my", "this", "here", "screen", "colour", "color", "middle", "center", "of", "simple", "with", "it", "to", "just",
        "ارسم", "رسم", "لي", "ليا", "على", "علي", "في", "فوق", "الشاشه", "شاشه", "شي", "واحد", "واحده", "هنا", "من", "فضلك", "لون", "باللون", "وسط", "كبير", "صغير",
    ];
    let t = tokens(&fold(said));
    let large = t.iter().any(|w| ["big", "large", "huge", "كبير", "كبيره"].contains(&w.as_str()));
    let small = t.iter().any(|w| ["small", "little", "tiny", "صغير", "صغيره"].contains(&w.as_str()));
    let mut left = t.iter().map(|w| w.strip_prefix("ال").filter(|r| r.chars().count() > 2).unwrap_or(w)).filter(|w| !AROUND.contains(w) && !AROUND.contains(&format!("ال{w}").as_str()) && colour(w).is_none() && !["big", "large", "huge", "small", "little", "tiny", "كبيره", "صغيره"].contains(w));
    let (Some(w), None) = (left.next(), left.next()) else { return None };
    let (shape, wide, _) = KNOWN.iter().find(|k| k.2.contains(&w))?;
    let size = if large { 1.0 } else if small { 0.35 } else { 0.7 };
    Some((shape, size, size / wide))
}

/// A plain shape in the middle of the sheet of 1000 by 1000.
pub fn plain(s: (&str, f64, f64)) -> Vec<Vec<(f64, f64)>> {
    let (a, b) = (500.0 * s.1, 500.0 * s.2);
    if s.0 == "line" {
        return vec![vec![(500.0 - a, 500.0), (500.0 + a, 500.0)]];
    }
    shape(s.0).into_iter().map(|l| l.into_iter().map(|p| (500.0 + a * p.0, 500.0 + b * p.1)).collect()).collect()
}

/// "Write hello on the screen": the words, when they go over the screen and
/// into no field.
pub fn words(said: &str) -> Option<String> {
    let s = said.trim().trim_end_matches(['.', '!']);
    let low = s.to_lowercase();
    if low.len() != s.len() {
        return None;
    }
    let from = ["write ", "اكتب ", "كتب "].iter().filter_map(|w| low.find(w).filter(|i| *i < 24).map(|i| i + w.len())).min()?;
    let to = [" on the screen", " on my screen", " over the screen", " على الشاشة", " فوق الشاشة", " في الشاشة", " فالشاشة"].iter().filter_map(|w| low[from..].find(w)).min()? + from;
    // "Write 'good morning' in red on the screen": what stands in quotes.
    let whole = s[from..to].trim();
    for (a, b) in [('\'', '\''), ('"', '"'), ('«', '»'), ('“', '”'), ('‘', '’')] {
        if let Some(rest) = whole.split_once(a).filter(|x| x.0.is_empty() || x.0.ends_with(' ')).map(|x| x.1)
            && let Some((inner, _)) = rest.rsplit_once(b)
        {
            return (!inner.trim().is_empty() && inner.chars().count() <= 60).then(|| inner.trim().into());
        }
    }
    let mut t = whole;
    for w in [" in ", " باللون ", " ب"] {
        if let Some((a, c)) = t.rsplit_once(w)
            && c.split_whitespace().count() == 1
            && colour(c).is_some()
        {
            t = a.trim();
        }
    }
    for w in ["لي ", "ليا ", "كلمة ", "جملة ", "the word ", "the words ", "me "] {
        t = t.strip_prefix(w).unwrap_or(t);
    }
    let t = t.trim_matches(['"', '\'', '«', '»', ' ', ':', ',']);
    (!t.is_empty() && t.chars().count() <= 60).then(|| t.to_string())
}

/// A scheme: the mind only says what stands in the boxes, one behind the
/// other; where they stand and the arrows between them are made here.
pub const SCHEME: &str = r#"You plan a small scheme for the owner. Write its parts in their order, one a line, each as few words as possible (1 to 3), in the language of the owner:
box "WORDS"
Two to seven boxes, none twice; each leads to the next one. After them "round" when the last leads back to the first one, else "done".
How a letter gets to me:
box "Write it"
box "Post office"
box "Mail van"
box "My door"
done"#;
pub const BOXES: &str = "root ::= (\"box \\\"\" [^\"\\n]{2,24} \"\\\"\\n\"){2,7} (\"round\" | \"done\")\n";

pub fn schemes(said: &str) -> bool {
    crate::words::has(&fold(said), &["scheme", "schema", "diagram", "flowchart", "flow chart", "flow", "process", "steps", "mind map", "مخطط", "مخططا", "تخطيطي", "خطوات", "مراحل", "سكيما"])
}

/// Where the boxes of a scheme stand, and the arrows: from, to. Up to four
/// in a row; the second row goes back.
pub fn stands(n: usize, on: &Rect, round: bool) -> (Vec<Rect>, Vec<[(i32, i32); 2]>) {
    let row = if n <= 4 { n } else { n.div_ceil(2) };
    let rows = n.div_ceil(row);
    let (cw, ch) = (on.w / row as i32, on.h / rows as i32);
    let (w, h) = (cw * 70 / 100, (ch * 60 / 100).min(cw * 45 / 100));
    let boxes: Vec<Rect> = (0..n).map(|i| {
        let (r, c) = (i / row, i % row);
        let c = if r % 2 == 1 { row - 1 - c } else { c };
        Rect::new(on.x + c as i32 * cw + (cw - w) / 2, on.y + r as i32 * ch + (ch - h) / 2, w, h)
    }).collect();
    let gap = on.w / 120;
    let arrow = |a: &Rect, b: &Rect| {
        let (m, k) = (a.middle(), b.middle());
        if a.y == b.y {
            if a.x < b.x { [(a.x + a.w + gap, m.1), (b.x - gap, k.1)] } else { [(a.x - gap, m.1), (b.x + b.w + gap, k.1)] }
        } else if a.y < b.y {
            [(m.0, a.y + a.h + gap), (k.0, b.y - gap)]
        } else {
            [(m.0, a.y - gap), (k.0, b.y + b.h + gap)]
        }
    };
    let mut arrows: Vec<_> = boxes.windows(2).map(|b| arrow(&b[0], &b[1])).collect();
    if round && rows == 2 {
        arrows.push(arrow(&boxes[n - 1], &boxes[0]));
    }
    (boxes, arrows)
}

/// The three lines of an arrow, in pixels.
pub fn arrow(a: (i32, i32), b: (i32, i32)) -> [Vec<(i32, i32)>; 2] {
    let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    let (long, turn) = ((dx.hypot(dy) * 0.4).min(22.0), dy.atan2(dx));
    let wing = |t: f64| (b.0 - (long * (turn + t).cos()) as i32, b.1 - (long * (turn + t).sin()) as i32);
    [vec![a, b], vec![wing(0.5), b, wing(-0.5)]]
}

/// "A circle around the Send button": what it goes around.
pub fn around(said: &str) -> Option<&str> {
    let low = said.to_lowercase();
    [" around ", " round the ", " حول ", " على "].iter().find_map(|w| {
        let i = low.find(w).filter(|_| low.len() == said.len())?;
        let rest = said[i + w.len()..].trim().trim_end_matches(['.', '!', '?', '؟']);
        let gone = ["screen", "الشاشة", "شاشة"].iter().any(|s| fold(rest).ends_with(&fold(s)));
        (!rest.is_empty() && !gone).then_some(rest)
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Part { pen: String, name: String, lines: Vec<Vec<(f64, f64)>> },
    Word { pen: String, words: String, at: [(f64, f64); 2] },
    /// Where a thing will stand.
    Place,
    Done,
}

/// A soft line through all places.
fn soft(p: &[(f64, f64)]) -> Vec<(f64, f64)> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let at = |i: isize| p[i.clamp(0, p.len() as isize - 1) as usize];
    let mut out = vec![p[0]];
    for i in 0..p.len() as isize - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for k in 1..=8 {
            let t = k as f64 / 8.0;
            let f = |a: f64, b: f64, c: f64, d: f64| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
            out.push((f(a.0, b.0, c.0, d.0), f(a.1, b.1, c.1, d.1)));
        }
    }
    out
}

/// The lines of a shape in a place from -1 -1 to 1 1.
fn shape(name: &str) -> Vec<Vec<(f64, f64)>> {
    let round = |n: usize, f: &dyn Fn(f64) -> (f64, f64)| vec![(0..=n).map(|i| f((i % n) as f64 / n as f64 * TAU)).collect::<Vec<_>>()];
    let bow = |from: f64, to: f64, up: f64| vec![(0..=16).map(|i| i as f64 / 8.0 - 1.0).map(|x| (x, from + (to - from) * (1.0 - x * x).max(0.0).powf(up))).collect::<Vec<_>>()];
    match name {
        "box" => vec![vec![(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)]],
        "triangle" => vec![vec![(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (0.0, -1.0)]],
        "smile" => bow(-1.0, 1.0, 1.0),
        "arch" => bow(1.0, -1.0, 0.6),
        "star" => vec![(0..=10).map(|i| ((i % 10) as f64 / 10.0 * TAU, if i % 2 == 0 { 1.0 } else { 0.42 })).map(|(a, r)| (r * a.sin(), -r * a.cos())).collect()],
        "heart" => round(40, &|t| (t.sin().powi(3), -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos() + 2.5) / 14.5)),
        "cloud" => round(60, &|t| {
            let r = 0.8 + 0.2 * (3.0 * t).sin().abs();
            (r * t.cos(), r * t.sin())
        }),
        "waves" => vec![(0..=48).map(|i| i as f64 / 24.0 - 1.0).map(|x| (x, (x * 2.0 * TAU).sin())).collect()],
        "rays" => (0..12).map(|i| (i as f64 / 12.0 * TAU).sin_cos()).map(|(s, c)| vec![(0.68 * c, 0.68 * s), (c, s)]).collect(),
        _ => round(40, &|t| (t.cos(), t.sin())),
    }
}

pub fn read(line: &str) -> Option<Mark> {
    if line.trim() == "done" {
        return Some(Mark::Done);
    }
    let mut bits = line.splitn(3, '"');
    let (head, name, rest) = (bits.next()?.trim(), bits.next()?, bits.next()?);
    if head == "place" {
        return Some(Mark::Place);
    }
    let (pen, kind) = head.rsplit_once(' ')?;
    let n: Vec<f64> = rest.split_whitespace().map(|v| v.parse().ok().filter(|v| (0.0..=1000.0).contains(v))).collect::<Option<_>>()?;
    let places = || n.chunks_exact(2).map(|p| (p[0], p[1])).collect::<Vec<_>>();
    if kind == "word" {
        return (n.len() == 4).then(|| Mark::Word { pen: pen.into(), words: name.into(), at: [(n[0], n[1]), (n[2], n[3])] });
    }
    let lines = match kind {
        "arrow" if n.len() == 4 => {
            let (a, b) = ((n[0], n[1]), (n[2], n[3]));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let (long, turn) = ((dx.hypot(dy) * 0.3).min(45.0), dy.atan2(dx));
            let wing = |t: f64| (b.0 - long * (turn + t).cos(), b.1 - long * (turn + t).sin());
            vec![vec![a, b], vec![wing(0.45), b, wing(-0.45)]]
        }
        "path" | "lines" if n.len() >= 4 => vec![if kind == "path" { soft(&places()) } else { places() }],
        k if SHAPES.contains(&k) && n.len() == 4 => {
            let (x, y) = ((n[0] + n[2]) / 2.0, (n[1] + n[3]) / 2.0);
            let (a, b) = (((n[2] - n[0]).abs() / 2.0).max(4.0), ((n[3] - n[1]).abs() / 2.0).max(4.0));
            shape(k).into_iter().map(|l| l.into_iter().map(|p| (x + a * p.0, y + b * p.1)).collect()).collect()
        }
        _ => return None,
    };
    Some(Mark::Part { pen: pen.into(), name: name.into(), lines })
}

/// The square in the middle of the sheet, in pixels of the screen, so that a
/// circle stays one.
pub fn square(s: &Rect) -> Rect {
    let side = s.w.min(s.h) * 94 / 100;
    Rect::new(s.x + (s.w - side) / 2, s.y + (s.h - side) / 2, side, side)
}

pub fn pixels(line: &[(f64, f64)], on: &Rect) -> Vec<(i32, i32)> {
    line.iter().map(|(x, y)| (on.x + (x.clamp(0.0, 1000.0) * on.w as f64 / 1000.0) as i32, on.y + (y.clamp(0.0, 1000.0) * on.h as f64 / 1000.0) as i32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_can_be_drawn_and_a_circle_stays_one() {
        for e in ["A sitting cat:\n", "under the sun:\n"] {
            let example = RULES.split(e).nth(1).unwrap().split("\n\n").next().unwrap();
            assert!(example.lines().count() > 6 && example.lines().all(|l| read(l).is_some()), "{example}");
        }
        for (s, w) in [("write good morning on the screen in red", "good morning"), ("Write 'good morning' in red on the screen", "good morning"), ("write hello in red on the screen", "hello"), ("اكتب كلمة مرحبا على الشاشة", "مرحبا"), ("write \"it's me\" on the screen", "it's me")] {
            assert_eq!(words(s).as_deref(), Some(w), "{s}");
        }
        assert_eq!((words("write an email to Karim"), words("press the red button on the screen")), (None, None));
        for (s, w) in [("please draw circle on the screen", Some("oval")), ("draw a big red star", Some("star")), ("ارسم دائرة على الشاشة", Some("oval")), ("draw a house", None), ("draw a circle in a box", None)] {
            assert_eq!(simple(s).map(|x| x.0), w, "{s}");
        }
        for n in 2..=7 {
            let on = Rect::new(0, 0, 1200, 500);
            let (b, a) = stands(n, &on, true);
            assert!(b.len() == n && a.len() >= n - 1 && b.iter().enumerate().all(|(i, r)| on.with(r) == on && b[..i].iter().all(|o| o.x + o.w <= r.x || r.x + r.w <= o.x || o.y + o.h <= r.y || r.y + r.h <= o.y)), "{n}");
        }
        assert_eq!((read("red oval \"a\" 1 2 3"), read("red oval \"a\" 1 2 3 1001")), (None, None));
        let on = square(&Rect::new(0, 100, 2000, 900));
        assert_eq!(on.w, on.h);
        for s in SHAPES {
            let Some(Mark::Part { pen, lines, .. }) = read(&format!("Dark red {s} \"it\" 100 100 900 900")) else { panic!("{s}") };
            assert!(pen == "Dark red" && lines.iter().flat_map(|l| pixels(l, &on)).all(|p| on.holds(p.0, p.1)), "{s}");
            let far = |f: fn(&(f64, f64)) -> f64| lines.iter().flatten().map(f).fold((f64::MAX, f64::MIN), |m, v| (m.0.min(v), m.1.max(v)));
            let (x, y) = (far(|p| p.0), far(|p| p.1));
            assert!(x.0 >= 95.0 && x.1 <= 905.0 && y.0 >= 95.0 && y.1 <= 905.0, "{s} leaves its place: {x:?} {y:?}");
        }
    }
}
