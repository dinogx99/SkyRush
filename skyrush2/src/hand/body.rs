//! What moves the pointer and the keys.

use std::sync::atomic::AtomicBool;

/// The owner's own hands came between.
pub const YIELDS: &str = "the owner writes";
pub const STOPPED: &str = "stopped";

/// A press that is not the plain one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tap {
    Right,
    Twice,
}

pub trait Body: Send {
    fn tap(&mut self, at: (i32, i32), _how: Tap) -> Result<(), String> {
        self.click(at)
    }
    /// Does what lies there listen without the real mouse?
    fn hears(&self, _at: (i32, i32)) -> bool {
        true
    }
    /// Take what lies at one place and let it go at another, with the mouse
    /// of the owner: only after they said yes to it.
    fn borrow(&mut self, _from: (i32, i32), _to: (i32, i32), _show: &mut dyn FnMut((i32, i32)), _stop: &AtomicBool) -> Result<(), String> {
        Err("there is no mouse here".into())
    }
    /// Bring the pointer to a place. `follow` hears where it is on the way
    /// and tells by how much the thing has moved. Gives the place at the end.
    fn glide(&mut self, to: (i32, i32), follow: &mut dyn FnMut((i32, i32)) -> Option<(i32, i32)>, stop: &AtomicBool) -> Result<(i32, i32), String>;
    /// Does what lies there listen to a press at a place? If not, it is asked
    /// by its name.
    fn takes(&self, _at: (i32, i32)) -> bool {
        true
    }
    fn click(&mut self, at: (i32, i32)) -> Result<(), String>;
    /// Along these places with the button held down.
    fn drag(&mut self, along: &[(i32, i32)], show: &mut dyn FnMut((i32, i32)), stop: &AtomicBool) -> Result<(), String>;
    /// "ctrl+shift+t", "enter".
    fn keys(&mut self, chord: &str) -> Result<(), String>;
    fn text(&mut self, text: &str, stop: &AtomicBool) -> Result<(), String>;
    /// In pixels; up is more than 0.
    fn wheel(&mut self, at: (i32, i32), by: i32) -> Result<(), String>;
}

/// The places between the corners of a line, a few pixels apart.
pub fn along(line: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = line.first().copied().into_iter().collect();
    for p in line.windows(2) {
        let (dx, dy) = ((p[1].0 - p[0].0) as f64, (p[1].1 - p[0].1) as f64);
        let n = (dx.hypot(dy) / 9.0).ceil().max(1.0) as i32;
        out.extend((1..=n).map(|i| (p[0].0 + (dx * i as f64 / n as f64).round() as i32, p[0].1 + (dy * i as f64 / n as f64).round() as i32)));
    }
    out
}

/// The way of a hand from `a` to `b`: it starts and ends slowly and bends a
/// little to one side. One place for every 8 ms.
pub fn way(a: (i32, i32), b: (i32, i32)) -> Vec<(f64, f64)> {
    let (ax, ay, bx, by) = (a.0 as f64, a.1 as f64, b.0 as f64, b.1 as f64);
    let (dx, dy) = (bx - ax, by - ay);
    let far = dx.hypot(dy);
    if far < 1.0 {
        return vec![(bx, by)];
    }
    // A short way takes 90 ms, one over the whole screen under 400.
    let ms = (90.0 + 62.0 * (far / 40.0 + 1.0).log2()).min(390.0);
    let n = (ms / 8.0).ceil() as usize;
    let bend = (far * 0.07).min(46.0) * if dx * dy >= 0.0 { 1.0 } else { -1.0 };
    let (nx, ny) = (-dy / far, dx / far);
    (1..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let s = t * t * t * (10.0 - 15.0 * t + 6.0 * t * t);
            let side = bend * (std::f64::consts::PI * s).sin();
            (ax + dx * s + nx * side, ay + dy * s + ny * side)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_ends_on_the_thing_and_does_not_jump() {
        let w = way((0, 0), (1900, 1000));
        let last = w.last().unwrap();
        assert!((last.0 - 1900.0).abs() < 0.01 && (last.1 - 1000.0).abs() < 0.01);
        assert!(w.len() * 8 <= 400 && way((5, 5), (25, 5)).len() * 8 >= 90);
        assert!(w.windows(2).all(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1) < 130.0));
        assert_eq!(way((3, 3), (3, 3)), [(3.0, 3.0)]);
        let l = along(&[(0, 0), (90, 0), (90, 45)]);
        assert!(l.contains(&(90, 0)) && l.last() == Some(&(90, 45)) && l.len() == 16);
    }
}
