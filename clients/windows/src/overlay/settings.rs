//! What the user chose in the settings window, kept in
//! `~/.skyrush/skyrush.json`. Keys are never in this file: Windows keeps
//! them (`win::vault`), and the brain gets the one it needs when it starts.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const FILE: &str = "skyrush.json";

/// Who plans the steps. The first is this computer, and the default.
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub key_env: &'static str,
    /// Its newest models that see the screen. The first is the default: the
    /// quick one, which is enough for the steps on a screen.
    pub models: &'static [&'static str],
    /// How it turns speech into text; empty when it does not.
    pub speech: &'static str,
    /// Where the user gets a key.
    pub key_page: &'static str,
}

const fn hosted(
    id: &'static str,
    name: &'static str,
    key_env: &'static str,
    models: &'static [&'static str],
    speech: &'static str,
    key_page: &'static str,
) -> Provider {
    Provider {
        id,
        name,
        key_env,
        models,
        speech,
        key_page,
    }
}

pub const PROVIDERS: [Provider; 12] = [
    hosted("local", "", "", &[], "", ""),
    hosted(
        "openai",
        "OpenAI",
        "OPENAI_API_KEY",
        &["gpt-6-luna", "gpt-6.1-terra", "gpt-6.2-sol", "gpt-6.3-astra"],
        "openai:gpt-transcribe",
        "https://platform.openai.com/api-keys",
    ),
    hosted(
        "gemini",
        "Google",
        "GEMINI_API_KEY",
        &[
            "gemini-3.8-flash",
            "gemini-4-hydrogen",
            "gemini-4-neon",
            "gemini-4-carbon",
        ],
        "gemini:gemini-3.5-flash-lite",
        "https://aistudio.google.com/apikey",
    ),
    hosted(
        "anthropic",
        "Anthropic",
        "ANTHROPIC_API_KEY",
        &[
            "claude-haiku-5-5",
            "claude-sonnet-5-5",
            "claude-opus-5-5",
            "claude-fable-5-2",
        ],
        "",
        "https://console.anthropic.com/settings/keys",
    ),
    hosted(
        "deepseek",
        "DeepSeek",
        "DEEPSEEK_API_KEY",
        &["DeepSeek-V4.1-Flash-1214", "deepseek-v4-pro"],
        "deepseek:asr",
        "https://platform.deepseek.com/api_keys",
    ),
    hosted(
        "zai",
        "GLM (Z.ai)",
        "ZAI_API_KEY",
        &["glm-5.3-flash", "glm-5.3-flashx", "glm-5.4"],
        "",
        "https://z.ai/manage-apikey/apikey-list",
    ),
    hosted(
        "qwen-cloud",
        "Qwen",
        "DASHSCOPE_API_KEY",
        &["qwen3.7-plus", "qwen3.8-omni-flash", "qwen4-max"],
        "",
        "https://modelstudio.console.alibabacloud.com/model/settings/api-key",
    ),
    hosted(
        "moonshot",
        "Kimi",
        "MOONSHOT_API_KEY",
        &["kimi-k3.1-pro-highspeed", "kimi-k3.1-pro", "kimi-k3"],
        "",
        "https://platform.kimi.ai/console/api-keys",
    ),
    hosted(
        "minimax",
        "MiniMax",
        "MINIMAX_API_KEY",
        &["MiniMax-M3.1-Flash", "MiniMax-M4-Highspeed", "MiniMax-M4"],
        "",
        "https://platform.minimax.io/user-center/basic-information/interface-key",
    ),
    hosted("xai", "Grok", "XAI_API_KEY", &["grok-4.7"], "", "https://console.x.ai"),
    hosted(
        "mistral",
        "Mistral",
        "MISTRAL_API_KEY",
        &["mistral-small-2603", "mistral-large-4-0"],
        "",
        "https://console.mistral.ai/api-keys",
    ),
    hosted(
        "openrouter",
        "OpenRouter",
        "OPENROUTER_API_KEY",
        &[
            "openai/gpt-6-luna",
            "anthropic/claude-haiku-5.5",
            "deepseek/deepseek-v4.1-flash-1214",
            "z-ai/glm-5.3-flash",
        ],
        "",
        "https://openrouter.ai/settings/keys",
    ),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// An id of [`PROVIDERS`].
    pub provider: String,
    /// The model the user named for a provider.
    pub models: BTreeMap<String, String>,
    /// Listen as soon as the program starts.
    pub mic_at_start: bool,
    /// Ask before sending, deleting or closing.
    pub ask_first: bool,
    /// The language of the user's speech is found out by itself. Off: it is
    /// Arabic or English, as `arabic` says.
    pub any_language: bool,
    /// The interface begins in Arabic.
    pub arabic: bool,
    /// The chosen company also turns the speech into text.
    pub speech_there: bool,
    /// The model thinks longer before it answers.
    pub think_long: bool,
    /// The bar's middle and top, as shares of the screen.
    pub bar: Option<(f64, f64)>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            provider: PROVIDERS[0].id.into(),
            models: BTreeMap::new(),
            mic_at_start: true,
            ask_first: false,
            any_language: true,
            arabic: false,
            speech_there: false,
            think_long: false,
            bar: None,
        }
    }
}

impl Settings {
    pub fn chosen(&self) -> usize {
        PROVIDERS.iter().position(|p| p.id == self.provider).unwrap_or(0)
    }

    pub fn model(&self, provider: usize) -> &str {
        let p = &PROVIDERS[provider];
        self.models
            .get(p.id)
            .map_or(p.models.first().copied().unwrap_or(""), |m| m.as_str())
    }

    /// What the brain finds in its environment: set these, remove those. Only
    /// the chosen provider's key reaches it, and none for this computer, so a
    /// key that lies around never sends the screen anywhere.
    pub fn brain_env(&self, key: Option<String>) -> (Vec<(&'static str, String)>, Vec<&'static str>) {
        let at = self.chosen();
        let p = &PROVIDERS[at];
        let mut set = Vec::new();
        if at > 0 {
            set.push(("SKYRUSH_PROVIDER", format!("{}:{}", p.id, self.model(at))));
            if let Some(key) = key {
                set.push((p.key_env, key));
                if self.speech_there && !p.speech.is_empty() {
                    set.push(("SKYRUSH_STT", p.speech.into()));
                }
            }
            let effort = if self.think_long { "high" } else { "low" };
            set.push(("SKYRUSH_REASONING_EFFORT", effort.into()));
        }
        if !self.any_language {
            let language = if self.arabic { "ar" } else { "en" };
            set.push(("SKYRUSH_STT_LANGUAGE", language.into()));
        }
        let remove = PROVIDERS.iter().skip(1).map(|o| o.key_env).filter(|k| *k != p.key_env);
        (set, remove.collect())
    }
}

pub fn path() -> Option<PathBuf> {
    Some(skyrush_client_core::consent::default_path()?.with_file_name(FILE))
}

/// The defaults when the file is missing or damaged.
pub fn load(path: &Option<PathBuf>) -> Settings {
    path.as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(path: &Option<PathBuf>, settings: &Settings) -> Result<(), String> {
    let path = path.as_ref().ok_or("no home folder")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_is_the_default_and_gets_no_key() {
        let s = Settings::default();
        let (set, remove) = s.brain_env(Some("secret".into()));
        assert!(set.is_empty());
        assert_eq!(remove.len(), PROVIDERS.len() - 1);
    }

    #[test]
    fn a_provider_gets_its_own_key_only() {
        let mut s = Settings {
            provider: "openai".into(),
            any_language: false,
            arabic: true,
            ..Default::default()
        };
        let (set, remove) = s.brain_env(Some("k".into()));
        assert!(set.contains(&("SKYRUSH_PROVIDER", "openai:gpt-6-luna".into())));
        assert!(set.contains(&("OPENAI_API_KEY", "k".into())));
        assert!(set.contains(&("SKYRUSH_STT_LANGUAGE", "ar".into())));
        assert!(
            set.iter().all(|(name, _)| *name != "SKYRUSH_STT"),
            "the voice stays here"
        );
        s.speech_there = true;
        s.think_long = true;
        let (more, _) = s.brain_env(Some("k".into()));
        assert!(more.contains(&("SKYRUSH_STT", "openai:gpt-transcribe".into())));
        assert!(more.contains(&("SKYRUSH_REASONING_EFFORT", "high".into())));
        let (none, _) = s.brain_env(None);
        assert!(
            none.iter().all(|(name, _)| *name != "SKYRUSH_STT"),
            "no key, no speech there"
        );
        assert!(remove.contains(&"OPENROUTER_API_KEY") && !remove.contains(&"OPENAI_API_KEY"));
        s.models.insert("openai".into(), "other".into());
        assert_eq!(s.model(s.chosen()), "other");
    }

    #[test]
    fn every_company_has_models_a_key_and_its_page() {
        for p in PROVIDERS.iter().skip(1) {
            assert!(!p.models.is_empty() && p.key_env.ends_with("_API_KEY"), "{}", p.id);
            assert!(p.key_page.starts_with("https://"), "{}", p.id);
        }
        let set = Settings::default();
        assert_eq!(set.model(0), "");
        assert!(set.brain_env(None).0.is_empty(), "any language, on this computer");
    }

    #[test]
    fn the_file_comes_back_and_a_damaged_one_is_the_default() {
        let file = std::env::temp_dir().join(format!("skyrush-settings-{}.json", std::process::id()));
        let path = Some(file.clone());
        assert_eq!(load(&path), Settings::default());
        let s = Settings {
            bar: Some((0.25, 0.0)),
            ask_first: true,
            ..Default::default()
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
        std::fs::write(&file, r#"{"provider": "nobody"}"#).unwrap();
        assert_eq!(load(&path).chosen(), 0);
        std::fs::write(&file, "{").unwrap();
        assert_eq!(load(&path), Settings::default());
        std::fs::remove_file(&file).unwrap();
    }
}
