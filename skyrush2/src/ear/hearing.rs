//! Writes down what was said: Cohere Transcribe on the processor, in an
//! engine of its own, so that it hears while the mind thinks on the card.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::Value;

use super::voice::RATE;
use crate::mind::engine::{self, Kept};
use crate::mind::http::{self, Ask};
use crate::settings;
use crate::words::{fold, has};

pub struct Hearing {
    port: u16,
    key: String,
    kept: Mutex<Kept>,
}

/// The model's two files: beside the program, or where the first SkyRush
/// put them.
pub fn files() -> Option<(PathBuf, PathBuf)> {
    let name = "cohere-transcribe-2.0-nano-q8";
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("models").join(name)));
    let old = engine::home().join(".skyrush-app/models").join(name);
    [beside, Some(old)].into_iter().flatten().map(|d| (d.join("model.gguf"), d.join("mmproj.gguf"))).find(|(a, b)| a.is_file() && b.is_file())
}

fn wav(pcm: &[i16]) -> Vec<u8> {
    let n = pcm.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + n as usize);
    w.extend(b"RIFF");
    w.extend((36 + n).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1, 0, 1, 0]);
    w.extend((RATE as u32).to_le_bytes());
    w.extend((RATE as u32 * 2).to_le_bytes());
    w.extend([2, 0, 16, 0]);
    w.extend(b"data");
    w.extend(n.to_le_bytes());
    w.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
    w
}

/// Written for a noise, never said by anybody.
fn noise(text: &str) -> bool {
    let f = fold(text);
    ["thank you", "thanks for watching", "thank you for watching", "you", "bye", "شكرا", "شكرا لكم", "شكرا للمشاهده", "the end", "music"].contains(&f.as_str())
        || f.starts_with("اشتركوا في")
        || f.starts_with("ترجمه ")
        || f.starts_with("subtitles by")
}

/// Whoever speaks English and Arabic: what comes out as another language was
/// one of the two, heard wrong.
fn foreign(text: &str) -> bool {
    let other = text.chars().any(|c| c.is_alphabetic() && !c.is_ascii() && !('\u{0600}'..='\u{06ff}').contains(&c) && !"éèïüöñ’".contains(c));
    let f = fold(text);
    other || has(&f, &["je", "est", "les", "une", "pour", "vous", "que", "los", "una", "por", "het", "een", "und", "ist", "das", "nicht", "bir", "che", "non", "sono"])
}

impl Hearing {
    pub fn start() -> Result<Hearing, String> {
        let exe = engine::program().ok_or("the engine is missing")?;
        let (model, sound) = files().ok_or("the hearing model is missing")?;
        let (port, key) = (engine::free_port(), engine::new_key());
        // Few threads that go first: with eight that waited for their turn a
        // "stop" took 11 s while other programs used the whole processor.
        let threads = 4;
        let mut c = Command::new(exe);
        c.arg("--model").arg(model).arg("--mmproj").arg(sound);
        c.args(["--host", "127.0.0.1", "--no-webui", "--offline", "-ngl", "0", "--no-mmproj-offload", "-np", "1", "-c", "2048", "--cache-ram", "0"]);
        c.args(["--port", &port.to_string(), "-t", &threads.to_string(), "--prio", "2", "--poll", "0"]);
        c.env("LLAMA_API_KEY", &key).env("CUDA_VISIBLE_DEVICES", "-1");
        Ok(Hearing { port, key, kept: Mutex::new(Kept::start(c)?) })
    }

    pub fn ready(&self) -> Result<(), String> {
        engine::up(self.port, &self.key, &self.kept, Duration::from_secs(60))
    }

    fn once(&self, sound: &[u8], language: &str) -> Result<String, String> {
        const LINE: &str = "sky2-5f1c9a7e03";
        let mut body = Vec::with_capacity(sound.len() + 600);
        for (name, value) in [("language", language), ("response_format", "json"), ("temperature", "0")] {
            body.extend(format!("--{LINE}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
        }
        body.extend(format!("--{LINE}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\n").bytes());
        body.extend(sound);
        body.extend(format!("\r\n--{LINE}--\r\n").bytes());
        let kind = format!("multipart/form-data; boundary={LINE}");
        let t = http::whole(&Ask { port: self.port, key: &self.key, path: "/v1/audio/transcriptions", kind: &kind, body: &body }, &AtomicBool::new(false))?;
        let v: Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
        Ok(v["text"].as_str().unwrap_or("").trim().to_string())
    }

    /// The words of a turn; empty when it was a noise.
    pub fn words(&self, pcm: &[i16]) -> Result<String, String> {
        let sound = wav(pcm);
        let hears = settings::now().hears;
        // The owner chose one language, or allowed every one.
        let one = if hears == "all" { "" } else { hears.as_str() };
        let mut t = self.once(&sound, one)?;
        if hears.is_empty() && foreign(&t) {
            let (en, ar) = (self.once(&sound, "en")?, self.once(&sound, "ar")?);
            t = if !foreign(&en) { en } else { ar };
        }
        Ok(if noise(&t) { String::new() } else { t })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_and_foreign_words() {
        assert!(noise("Thank you.") && noise("شكرا") && !noise("thank you, now open it"));
        assert!(foreign("je veux ouvrir") && foreign("открой") && !foreign("open the file") && !foreign("افتح الملف"));
        assert_eq!(wav(&[1, 2]).len(), 48);
    }
}
