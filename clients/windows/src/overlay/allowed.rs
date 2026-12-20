//! What the user agreed to, once, remembered in
//! `~/.skyrush/overlay-consent.json`: that the agent sees the screen and does
//! everything on this computer without asking each time, and each hosted
//! service that receives the screen. Nothing is captured or posted
//! before the yes, and a service that was not there before is asked about
//! again.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const FILE: &str = "overlay-consent.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allowed {
    /// See the screen, use the mouse and the keyboard.
    pub control: bool,
    /// Click, send, delete, install, open and close without a question each
    /// time (capability `full.access`).
    #[serde(default)]
    pub full: bool,
    /// Hosted services that may receive the screen and the requests.
    #[serde(default)]
    pub recipients: BTreeSet<String>,
}

impl Allowed {
    /// The user must be asked before a session with these recipients.
    pub fn must_ask(&self, recipients: &[String]) -> bool {
        !self.full || self.must_ask_to_look(recipients)
    }

    /// The same for practice, which looks at the screen and does nothing.
    pub fn must_ask_to_look(&self, recipients: &[String]) -> bool {
        !self.control || recipients.iter().any(|r| !self.recipients.contains(r))
    }

    pub fn add(&mut self, recipients: &[String]) {
        self.control = true;
        self.full = true;
        self.recipients.extend(recipients.iter().cloned());
    }
}

/// The file next to the terminal client's own consent.
pub fn path() -> Option<PathBuf> {
    Some(skyrush_client_core::consent::default_path()?.with_file_name(FILE))
}

/// What was agreed to; nothing when the file is missing or damaged.
pub fn load(path: &Option<PathBuf>) -> Allowed {
    path.as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Keep it. A failure only means the question comes again next time.
pub fn save(path: &Option<PathBuf>, allowed: &Allowed) {
    let Some(path) = path else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(allowed) {
        let _ = std::fs::write(path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_asks_first_and_again_for_someone_new() {
        let file = std::env::temp_dir().join(format!("skyrush-allowed-{}.json", std::process::id()));
        let path = Some(file.clone());
        let mut a = load(&path);
        assert!(a.must_ask(&[]), "never before the first yes");
        a.add(&[]);
        save(&path, &a);
        let a = load(&path);
        assert!(!a.must_ask(&[]));
        assert!(a.must_ask(&["OpenRouter".into()]));
        std::fs::write(&file, r#"{"control": true, "recipients": []}"#).unwrap();
        assert!(load(&path).must_ask(&[]), "an older yes was not to everything");
        assert!(!load(&path).must_ask_to_look(&[]));
        std::fs::write(&file, "not json").unwrap();
        assert!(load(&path).must_ask(&[]), "a damaged file is no yes");
        std::fs::remove_file(&file).unwrap();
        assert!(load(&None).must_ask(&[]));
    }
}
