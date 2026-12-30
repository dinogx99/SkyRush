//! Where is it? The list of a window tells names; a logo, a face or a red car
//! has none. So the picture is asked: first for the place, then, close by,
//! whether that is really the thing. A small mind that may say "nowhere" to
//! the first question says it far too often, and one that is not asked the
//! second points at anything.

use super::Page;
use crate::world::Rect;

/// Pixels of a picture in which a place is looked for: with fewer it does
/// not see small things, with more the card is full.
pub const FINE: u32 = 1_100_000;

/// Pages without rules: only the picture and one question.
pub fn place(what: &str, picture: Vec<u8>) -> Page {
    Page {
        rules: String::new(),
        text: format!("Locate {} in this screenshot. Answer with its bounding box as JSON, from 0 to 1000: {{\"bbox_2d\": [x1, y1, x2, y2]}}", bare(what)),
        picture: Some(picture),
        grammar: "root ::= \"{\\\"bbox_2d\\\": [\" n \", \" n \", \" n \", \" n \"]}\"\nn ::= [0-9] [0-9]? [0-9]? | \"1000\"\n".into(),
        most: 40,
    }
}

pub fn there(what: &str, picture: Vec<u8>) -> Page {
    Page {
        rules: String::new(),
        text: format!("This is a small part of a screenshot. Is {} in it? Answer yes or no.", bare(what)),
        picture: Some(picture),
        grammar: "root ::= \"yes\" | \"no\"\n".into(),
        most: 4,
    }
}

fn bare(what: &str) -> String {
    what.replace(['"', '\n'], " ").trim().trim_end_matches(['.', '?', '؟', '!']).to_string()
}

/// The place in the picture, on the screen.
pub fn read(line: &str, on: &Rect) -> Option<Rect> {
    let n: Vec<i32> = line.split_once('[')?.1.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    let [a, b, c, d] = n[..] else { return None };
    let (x, y) = (|v: i32| on.x + on.w * v.min(1000) / 1000, |v: i32| on.y + on.h * v.min(1000) / 1000);
    let r = Rect::new(x(a), y(b), x(c) - x(a), y(d) - y(b));
    (r.w > 1 && r.h > 1).then_some(r)
}

/// What is looked at a second time: the thing and a little around it.
pub fn close(r: &Rect, on: &Rect) -> Rect {
    let (w, h) = ((r.w * 13 / 10).max(60), (r.h * 13 / 10).max(36));
    let (x, y) = r.middle();
    Rect::new(x - w / 2, y - h / 2, w, h).meet(on)
}

/// How much two places are the same one, 0 to 1.
pub fn same(a: &Rect, b: &Rect) -> f32 {
    let size = |r: &Rect| r.w.max(0) as f32 * r.h.max(0) as f32;
    let both = size(&a.meet(b));
    both / (size(a) + size(b) - both).max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_of_the_picture_is_a_place_on_the_screen() {
        let on = Rect::new(100, 50, 2000, 1000);
        assert_eq!(read("{\"bbox_2d\": [500, 100, 600, 200]}", &on), Some(Rect::new(1100, 150, 200, 100)));
        assert_eq!(read("{\"bbox_2d\": [500, 100, 500, 100]}", &on), None);
        assert_eq!(read("nowhere", &on), None);
        assert_eq!(close(&Rect::new(100, 50, 10, 10), &on), Rect::new(100, 50, 35, 23));
        assert!(same(&on, &on) > 0.99 && same(&on, &Rect::new(0, 0, 20, 20)) == 0.0);
        assert!(place("the \"red\" car?", Vec::new()).text.starts_with("Locate the  red  car in"));
    }
}
