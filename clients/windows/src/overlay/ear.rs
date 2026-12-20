//! When the user started and stopped talking, from the loudness of the
//! microphone alone. The microphone stays open until the user closes it; only
//! the sentences are handed on, the silence between them is dropped at once.

use std::collections::VecDeque;

pub const RATE: u32 = 24_000;
/// Samples per step (30 ms).
pub const STEP: usize = RATE as usize * 30 / 1000;

/// This much speech in a row starts an utterance (a cough or a key is shorter).
const START_STEPS: u32 = 4;
/// This much silence after speech ends it: 0.42 s. A longer pause in the
/// middle of a request is joined again by the brain (server/converse.py).
const END_STEPS: u32 = 14;
/// Kept from before the first loud step, so no first letter is lost.
const BEFORE_STEPS: usize = 12;
/// Not one sound for this long: the microphone gives nothing at all. Headsets
/// that remove noise also send pure zeros while nobody talks, so one that has
/// worked since it was opened gets far longer.
const DEAD_STEPS: u32 = 267; // about 8 s
const DEAD_STEPS_ONCE_HEARD: u32 = 10_000; // 5 minutes
/// The longest sentence; music or a fan never ends by itself.
const MAX_STEPS: u32 = 1_000; // 30 s
/// Quieter than this is never speech, however quiet the room is.
const MIN_LOUDNESS: f64 = 90.0;
/// Speech is at least this many times louder than the room.
const OVER_ROOM: f64 = 2.6;
/// The quietest step of this many is the room, even when it got louder.
const ROOM_STEPS: usize = 60; // 1.8 s: every sentence has a gap in it

#[derive(Debug, Clone, PartialEq)]
pub enum Hearing {
    /// No one talks.
    Quiet,
    /// The user began to talk: what was heard so far.
    Begins(Vec<i16>),
    /// They go on.
    Talks,
    /// They finished.
    Ends,
}

#[derive(Debug, Clone)]
pub struct Ear {
    /// The room's own loudness, learned from the quiet steps.
    room: f64,
    recent: VecDeque<f64>,
    before: VecDeque<Vec<i16>>,
    steps: u32,
    loud: u32,
    quiet: u32,
    speaking: bool,
    /// Steps without any sound at all.
    silent: u32,
    heard: bool,
}

impl Default for Ear {
    fn default() -> Self {
        Ear {
            room: 60.0,
            recent: VecDeque::new(),
            before: VecDeque::new(),
            steps: 0,
            loud: 0,
            quiet: 0,
            speaking: false,
            silent: 0,
            heard: false,
        }
    }
}

/// Root mean square of the samples, without a constant offset.
pub fn loudness(pcm: &[i16]) -> f64 {
    if pcm.is_empty() {
        return 0.0;
    }
    let n = pcm.len() as f64;
    let mean = pcm.iter().map(|s| *s as f64).sum::<f64>() / n;
    (pcm.iter().map(|s| (*s as f64 - mean).powi(2)).sum::<f64>() / n).sqrt()
}

/// Loudness as a height for the drawing, 0 to 1 (about -60 to -15 dB).
pub fn level(loudness: f64) -> f32 {
    if loudness < 1.0 {
        return 0.0;
    }
    let db = 20.0 * (loudness / 32768.0).log10();
    ((db + 60.0) / 45.0).clamp(0.0, 1.0) as f32
}

impl Ear {
    /// Hear one step of [`STEP`] samples.
    pub fn hear(&mut self, pcm: &[i16]) -> Hearing {
        let loudness = loudness(pcm);
        let peak = pcm.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0);
        self.silent = if peak <= 1 { self.silent + 1 } else { 0 };
        self.heard |= peak > 1;
        let speech = loudness > (self.room * OVER_ROOM).max(MIN_LOUDNESS);
        if speech {
            self.loud += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
            if self.quiet > 3 {
                self.loud = 0;
            }
            // Learn the room quickly when it is quieter, slowly when louder.
            let rate = if loudness < self.room { 0.3 } else { 0.05 };
            self.room += (loudness - self.room) * rate;
        }
        self.recent.push_back(loudness);
        if self.recent.len() > ROOM_STEPS {
            self.recent.pop_front();
            // A fan went on: nothing was quieter for a while, so that is the room now.
            let floor = self.recent.iter().copied().fold(f64::INFINITY, f64::min);
            if floor > self.room {
                self.room += (floor - self.room) * 0.2;
            }
        }
        if !self.speaking {
            self.before.push_back(pcm.to_vec());
            if self.loud < START_STEPS {
                if self.before.len() > BEFORE_STEPS {
                    self.before.pop_front();
                }
                return Hearing::Quiet;
            }
            self.speaking = true;
            self.steps = 0;
            return Hearing::Begins(self.before.drain(..).flatten().collect());
        }
        self.steps += 1;
        if self.quiet >= END_STEPS || self.steps >= MAX_STEPS {
            self.speaking = false;
            self.loud = 0;
            return Hearing::Ends;
        }
        Hearing::Talks
    }

    pub fn speaking(&self) -> bool {
        self.speaking
    }

    /// Not one sample above zero for a while: the microphone is muted, or
    /// Windows does not let apps use it.
    pub fn dead(&self) -> bool {
        let patience = if self.heard { DEAD_STEPS_ONCE_HEARD } else { DEAD_STEPS };
        self.silent >= patience
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The PCM16 samples of a fixture, resampled to 24 kHz (nearest sample).
    fn wav(name: &str) -> Vec<i16> {
        let path = format!("{}/../../tests/fixtures/voice/{name}.wav", env!("CARGO_MANIFEST_DIR"));
        let bytes = std::fs::read(path).unwrap();
        let rate = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        let data = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
        let samples: Vec<i16> = bytes[data..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        (0..samples.len() as u64 * RATE as u64 / rate as u64)
            .map(|i| samples[(i * rate as u64 / RATE as u64) as usize])
            .collect()
    }

    struct Room(u32);
    impl Room {
        fn noise(&mut self, loud: i16) -> i16 {
            self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((self.0 >> 16) as i32 % (2 * loud as i32 + 1) - loud as i32) as i16
        }
    }

    /// When each sentence began and ended (s), hearing `pcm`.
    fn sentences(ear: &mut Ear, pcm: &[i16]) -> Vec<(f64, f64)> {
        let (mut out, mut from) = (Vec::new(), 0.0);
        for (i, step) in pcm.chunks_exact(STEP).enumerate() {
            let t = (i + 1) as f64 * 0.03;
            match ear.hear(step) {
                Hearing::Begins(before) => from = t - before.len() as f64 / RATE as f64,
                Hearing::Ends => out.push((from, t)),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn sentence_after_sentence_is_heard_with_its_first_word_and_ends_soon() {
        let mut room = Room(7);
        for noise in [10, 60] {
            let mut pcm: Vec<i16> = (0..RATE / 2).map(|_| room.noise(noise)).collect();
            let mut spoken = Vec::new();
            for name in ["en_open_type", "fr_open_type", "ar_open_type", "en_open_type"] {
                let speech = wav(name);
                let from = pcm.len() as f64 / RATE as f64;
                spoken.push((from, from + speech.len() as f64 / RATE as f64));
                pcm.extend(speech.iter().map(|s| s.saturating_add(room.noise(noise))));
                pcm.extend((0..RATE * 2).map(|_| room.noise(noise)));
            }
            let heard = sentences(&mut Ear::default(), &pcm);
            for (from, to) in spoken {
                let parts: Vec<_> = heard.iter().filter(|h| h.1 > from && h.0 < to).collect();
                assert!(!parts.is_empty(), "noise {noise}: nothing heard from {from}");
                assert!(
                    parts[0].0 < from + 0.45,
                    "noise {noise}: begins at {} not {from}",
                    parts[0].0
                );
                let end = parts.last().unwrap().1;
                assert!(
                    end > to - 1.0 && end < to + 0.8,
                    "noise {noise}: ends at {end} not {to}"
                );
            }
        }
    }

    #[test]
    fn a_quiet_room_and_a_knock_are_no_sentence() {
        let mut room = Room(3);
        let mut pcm: Vec<i16> = (0..RATE * 8).map(|_| room.noise(20)).collect();
        for (i, s) in pcm[RATE as usize * 4..][..RATE as usize / 25].iter_mut().enumerate() {
            *s = if i % 2 == 0 { 9000 } else { -9000 };
        }
        assert_eq!(sentences(&mut Ear::default(), &pcm), []);
    }

    #[test]
    fn a_fan_that_goes_on_becomes_the_room() {
        let mut room = Room(5);
        let mut pcm: Vec<i16> = (0..RATE * 2).map(|_| room.noise(10)).collect();
        pcm.extend((0..RATE * 20).map(|_| room.noise(900)));
        let mut ear = Ear::default();
        let heard = sentences(&mut ear, &pcm);
        assert!(heard.len() <= 1 && heard.iter().all(|h| h.1 < 12.0), "{heard:?}");
        assert!(!ear.speaking());
    }

    #[test]
    fn a_muted_microphone_is_told_apart_from_a_quiet_room() {
        let mut ear = Ear::default();
        let told = (1..)
            .find(|_| ear.hear(&[0; STEP]) == Hearing::Quiet && ear.dead())
            .unwrap();
        assert!(told * 30 < 9_000, "told after {told} steps");
        ear.hear(&[3, -4, 2, 0]);
        assert!(!ear.dead());
        // It works: a headset that sends zeros between sentences is no news.
        for _ in 0..2_000 {
            ear.hear(&[0; STEP]);
        }
        assert!(!ear.dead());
    }

    #[test]
    fn the_drawn_level_spans_quiet_to_loud() {
        assert_eq!(level(0.0), 0.0);
        assert!(level(40.0) < level(1000.0) && level(30_000.0) == 1.0);
        assert!(loudness(&[500; 100]) < 1e-6, "a constant offset is silence");
    }
}
