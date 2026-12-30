//! Finds the voice in the sound: louder than the room, for long enough.

pub const RATE: usize = 16_000;
/// 30 ms.
pub const STEP: usize = 480;

/// Steps before the first loud one that belong to it: soft first letters.
const LEAD: usize = 10;
/// Loud steps in a row that begin a turn.
const OPENS: usize = 3;
/// Quiet steps that end it. Short words ("stop") are given over sooner.
const CLOSES: usize = 17;
const CLOSES_SHORT: usize = 10;
const SHORT: usize = 27;
/// So many quiet steps may be the end already.
const PAUSE: usize = 7;
/// No more than this lies between that pause and the end of a turn.
pub const AFTER: usize = STEP * (CLOSES - PAUSE + 1);
/// Above the room, in dB.
const OVER: f32 = 12.0;
const LEAST: f32 = -45.0;
/// Nobody speaks 20 s without a breath: then it is a machine.
const MOST: usize = RATE * 20;
/// The voice in a turn lasts at least this many steps, or it was a knock.
const VOICED: usize = 6;

#[derive(Debug, PartialEq)]
pub enum Turn {
    Begun,
    Over(Vec<i16>),
    Noise,
}

pub struct Voice {
    floor: f32,
    before: Vec<i16>,
    turn: Vec<i16>,
    open: bool,
    loud: usize,
    quiet: usize,
    voiced: usize,
}

impl Default for Voice {
    fn default() -> Voice {
        Voice { floor: -55.0, before: Vec::new(), turn: Vec::new(), open: false, loud: 0, quiet: 0, voiced: 0 }
    }
}

fn db(step: &[i16]) -> f32 {
    let mean = step.iter().map(|s| (*s as f32 / 32768.0).powi(2)).sum::<f32>() / step.len().max(1) as f32;
    10.0 * (mean + 1e-10).log10()
}

/// 0 to 1, for the eye: silence is 0, a voice near the microphone 0.6 to 1.
pub fn level(step: &[i16]) -> f32 {
    ((db(step) + 58.0) / 42.0).clamp(0.0, 1.0)
}

impl Voice {
    pub fn push(&mut self, step: &[i16]) -> Option<Turn> {
        let d = db(step);
        let loud = d > (self.floor + OVER).max(LEAST);
        // The room is learned: down at once, up slowly, and in a turn hardly.
        let pull = if d < self.floor { 0.3 } else if self.open { 0.002 } else { 0.02 };
        self.floor += (d.clamp(-80.0, -20.0) - self.floor) * pull;
        if !self.open {
            self.before.extend_from_slice(step);
            let most = STEP * (LEAD + OPENS);
            if self.before.len() > most {
                self.before.drain(..self.before.len() - most);
            }
            self.loud = if loud { self.loud + 1 } else { 0 };
            if self.loud < OPENS {
                return None;
            }
            self.open = true;
            self.turn = std::mem::take(&mut self.before);
            (self.quiet, self.voiced, self.loud) = (0, OPENS, 0);
            return Some(Turn::Begun);
        }
        self.turn.extend_from_slice(step);
        if loud {
            self.voiced += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        let closes = if self.voiced < SHORT { CLOSES_SHORT } else { CLOSES };
        if self.quiet >= closes || self.turn.len() >= MOST { self.end() } else { None }
    }

    /// In the first pause: all that was said so far. It may be the end, and
    /// is written down before that is certain.
    pub fn pause(&self) -> Option<&[i16]> {
        (self.open && self.quiet == PAUSE && self.voiced >= VOICED).then_some(&self.turn[..])
    }

    pub fn end(&mut self) -> Option<Turn> {
        if !self.open {
            return None;
        }
        self.open = false;
        let turn = std::mem::take(&mut self.turn);
        Some(if self.voiced < VOICED { Turn::Noise } else { Turn::Over(turn) })
    }
}
