//! What the owner chose: which mind, which languages, how it behaves. One
//! small file, read at the start and written when something is changed. Keys
//! are not in it: Windows keeps those.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use serde_json::{Value, json};

/// How a company wants to be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tongue {
    /// "/chat/completions", as most of them speak it.
    Chat,
    /// "/messages" of Anthropic.
    Messages,
}

pub struct Firm {
    pub id: &'static str,
    pub name: &'static str,
    pub base: &'static str,
    pub tongue: Tongue,
    /// To choose from, the quick one first; others can be typed.
    pub models: &'static [&'static str],
}

const fn firm(id: &'static str, name: &'static str, base: &'static str, models: &'static [&'static str]) -> Firm {
    Firm { id, name, base, tongue: Tongue::Chat, models }
}

/// A server of the owner's own, at an address they type.
pub const OWN: &str = "own";

pub const FIRMS: [Firm; 12] = [
    firm("openai", "OpenAI", "https://api.openai.com/v1", &["gpt-6-luna", "gpt-6.1-terra", "gpt-6.2-sol", "gpt-6.3-astra"]),
    Firm { id: "anthropic", name: "Anthropic", base: "https://api.anthropic.com/v1", tongue: Tongue::Messages, models: &["claude-haiku-5-5", "claude-sonnet-5-6", "claude-opus-5-6", "claude-fable-5-2"] },
    firm("gemini", "Google Gemini", "https://generativelanguage.googleapis.com/v1beta/openai", &["gemini-3.8-flash", "gemini-4-hydrogen", "gemini-4-neon", "gemini-4-carbon"]),
    firm("openrouter", "OpenRouter", "https://openrouter.ai/api/v1", &["openai/gpt-6-luna", "anthropic/claude-haiku-5.5", "deepseek/deepseek-v4.1-flash-1214", "z-ai/glm-5.3-flash"]),
    firm("deepseek", "DeepSeek", "https://api.deepseek.com", &["DeepSeek-V4.1-Flash-1214", "deepseek-v4-pro"]),
    firm("zai", "Z.ai (GLM)", "https://api.z.ai/api/paas/v4", &["glm-5.3-flash", "glm-5.3-flashx", "glm-5.4"]),
    firm("moonshot", "Moonshot (Kimi)", "https://api.moonshot.ai/v1", &["kimi-k3.1-pro-highspeed", "kimi-k3.1-pro", "kimi-k3"]),
    firm("qwen-cloud", "Qwen Cloud", "https://dashscope-intl.aliyuncs.com/compatible-mode/v1", &["qwen3.7-plus", "qwen3.8-omni-flash", "qwen4-max"]),
    firm("minimax", "MiniMax", "https://api.minimax.io/v1", &["MiniMax-M3.1-Flash", "MiniMax-M4-Highspeed", "MiniMax-M4"]),
    firm("xai", "xAI (Grok)", "https://api.x.ai/v1", &["grok-4.7"]),
    firm("mistral", "Mistral", "https://api.mistral.ai/v1", &["mistral-small-2603", "mistral-large-4-0"]),
    firm(OWN, "My own server", "http://127.0.0.1:1234/v1", &["default"]),
];

pub fn firm_of(id: &str) -> Option<&'static Firm> {
    FIRMS.iter().find(|f| f.id == id)
}

/// Code and name of what can be heard: the languages the hearing model knows.
pub const HEARS: [(&str, &str); 16] = [
    ("", "English + العربية"),
    ("en", "English"),
    ("ar", "العربية"),
    ("fr", "Français"),
    ("es", "Español"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
    ("pt", "Português"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("el", "Ελληνικά"),
    ("zh", "中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("vi", "Tiếng Việt"),
    ("all", "Any of them"),
];

/// The language Sky answers in; "": the one it was spoken to.
pub const SPEAKS: [(&str, &str); 7] = [("", "As I speak"), ("en", "English"), ("ar", "العربية"), ("fr", "Français"), ("es", "Español"), ("de", "Deutsch"), ("it", "Italiano")];

/// How long it goes on listening once it was called.
pub const STAYS: [(&str, &str); 4] = [("30", "30 seconds"), ("60", "1 minute"), ("300", "5 minutes"), ("10", "10 seconds")];

/// The models on this computer.
pub const LOCALS: [(&str, &str); 3] = [("", "The best that fits"), ("8b", "Cleverer (8B)"), ("4b", "Smaller (4B)")];

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Id of the company whose model thinks; empty: this computer.
    pub company: String,
    /// The company that was chosen last, for when it is wanted again.
    pub last: String,
    pub models: BTreeMap<String, String>,
    pub address: String,
    pub local: String,
    pub hears: String,
    pub speaks: String,
    /// Id and name of the microphone; empty: the one Windows uses.
    pub microphone: (String, String),
    /// So many seconds it goes on listening after its name or a task.
    pub stays: String,
    /// Gone from the screen when there is nothing to do.
    pub hides: bool,
    pub diary: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { company: String::new(), last: "openai".into(), models: BTreeMap::new(), address: String::new(), local: String::new(), hears: String::new(), speaks: String::new(), microphone: Default::default(), stays: "30".into(), hides: true, diary: true }
    }
}

impl Settings {
    pub fn model(&self, firm: &Firm) -> String {
        self.models.get(firm.id).filter(|m| !m.is_empty()).cloned().unwrap_or_else(|| firm.models[0].into())
    }

    /// Where the words go, when a company thinks.
    pub fn base(&self, firm: &Firm) -> String {
        if firm.id == OWN && !self.address.is_empty() { self.address.clone() } else { firm.base.into() }
    }

    /// Is another mind needed than for these?
    pub fn thinks_like(&self, o: &Settings) -> bool {
        let of = |s: &Settings| firm_of(&s.company).map(|f| (f.id, s.model(f), s.base(f)));
        of(self) == of(o) && (of(self).is_some() || self.local == o.local)
    }

    pub fn write(&self) -> Value {
        json!({
            "company": self.company, "last": self.last, "models": self.models, "address": self.address, "local": self.local, "hears": self.hears, "speaks": self.speaks,
            "microphone": [self.microphone.0, self.microphone.1], "stays": self.stays, "hides": self.hides, "diary": self.diary,
        })
    }

    /// What is missing or makes no sense is as it is at first.
    pub fn read(v: &Value) -> Settings {
        let d = Settings::default();
        let text = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
        let one = |k: &str, all: &[(&str, &str)]| Some(text(k)).filter(|t| all.iter().any(|a| a.0 == t)).unwrap_or_default();
        let yes = |k: &str, d: bool| v[k].as_bool().unwrap_or(d);
        let firm = |k: &str| Some(text(k)).filter(|t| firm_of(t).is_some());
        Settings {
            company: firm("company").unwrap_or_default(),
            last: firm("last").unwrap_or(d.last),
            models: v["models"].as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.trim().to_string()))).collect()).unwrap_or_default(),
            address: text("address"),
            local: one("local", &LOCALS),
            hears: one("hears", &HEARS),
            speaks: one("speaks", &SPEAKS),
            microphone: (v["microphone"][0].as_str().unwrap_or("").into(), v["microphone"][1].as_str().unwrap_or("").into()),
            stays: v["stays"].as_str().filter(|x| STAYS.iter().any(|a| a.0 == *x)).unwrap_or(&d.stays).into(),
            hides: yes("hides", d.hides),
            diary: yes("diary", d.diary),
        }
    }

    pub fn load(file: &Path) -> Settings {
        std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).map_or_else(Settings::default, |v| Settings::read(&v))
    }

    pub fn save(&self, file: &Path) -> Result<(), String> {
        let new = file.with_extension("new");
        std::fs::write(&new, format!("{:#}\n", self.write())).and_then(|_| std::fs::rename(&new, file)).map_err(|e| e.to_string())
    }
}

static NOW: LazyLock<Mutex<Settings>> = LazyLock::new(Default::default);

/// The settings as they are at this moment, for every part of the program.
pub fn now() -> Settings {
    NOW.lock().unwrap().clone()
}

pub fn set(s: Settings) {
    *NOW.lock().unwrap() = s;
}

/// Is the owner answered in Arabic, after these words of theirs?
pub fn in_arabic(said: &str) -> bool {
    match now().speaks.as_str() {
        "" => crate::words::arabic(said),
        l => l == "ar",
    }
}

/// English name of the language of the answers, when the owner chose one.
pub fn tongue() -> Option<&'static str> {
    Some(match now().speaks.as_str() {
        "en" => "English",
        "ar" => "Arabic",
        "fr" => "French",
        "es" => "Spanish",
        "de" => "German",
        "it" => "Italian",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_again_and_nonsense_is_left_out() {
        let mut s = Settings { company: "xai".into(), hears: "fr".into(), stays: "60".into(), hides: false, ..Default::default() };
        s.models.insert("xai".into(), "grok-9".into());
        s.microphone = ("{1}".into(), "Desk".into());
        assert_eq!(Settings::read(&s.write()), s);
        assert_eq!(s.model(firm_of("xai").unwrap()), "grok-9");
        assert_eq!(Settings::read(&json!({ "company": "nobody", "hears": 7, "local": "900b", "hides": "no" })), Settings::default());
    }

    #[test]
    fn a_new_mind_only_when_the_mind_changes() {
        let a = Settings::default();
        assert!(a.thinks_like(&Settings { hears: "fr".into(), last: "xai".into(), ..a.clone() }));
        assert!(!a.thinks_like(&Settings { local: "4b".into(), ..a.clone() }));
        let b = Settings { company: "openai".into(), ..a.clone() };
        assert!(!a.thinks_like(&b) && b.thinks_like(&Settings { local: "4b".into(), ..b.clone() }));
    }

    #[test]
    fn a_company_is_only_asked_over_a_closed_line() {
        for f in &FIRMS {
            assert!(f.id == OWN || f.base.starts_with("https://"), "{}", f.id);
            assert!(!f.models.is_empty() && !f.base.ends_with('/'));
        }
    }
}
