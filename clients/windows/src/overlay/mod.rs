//! The overlay: the agent on the user's screen.
//!
//! A small bar at the top of the screen, always there: it listens all the
//! time (the user closes the microphone with one click), takes typed requests
//! and shows what is going on. Under it a box where the agent writes: what it
//! heard, what it does, its answers and its questions. It has a pointer of its
//! own, drawn over the desktop, and it never talks back aloud.
//!
//! Everything here decides and is OS-neutral; `win::overlay` draws the
//! windows, listens to the microphone and runs the session.
//!
//! - [`words`]: every text, in Arabic and English, and each step in words
//! - [`view`]: what the box shows, when it goes away and where it sits
//! - [`ear`]: when the user started and stopped talking
//! - [`names`]: which installed app an `open "Name"` means
//! - [`sketch`]: what is drawn on the screen now, and when it fades
//! - [`figures`]: the lines of shapes, and how far the pen has come
//! - [`place`]: an empty part of the screen for words
//! - [`allowed`]: what the user agreed to, remembered between runs
//! - [`settings`]: what the user chose in the settings window

pub mod allowed;
pub mod ear;
pub mod figures;
pub mod names;
pub mod place;
pub mod settings;
pub mod sketch;
pub mod view;
pub mod words;

use skyrush_client_core::draw::Draw;

/// What the session and the microphone tell the window.
#[derive(Debug, Clone, PartialEq)]
pub enum ToUi {
    /// The brain is connected; nothing is running.
    Ready,
    /// The brain starts again, with other settings.
    Starting,
    /// The agent cannot work, and why.
    Broken(String),
    /// Microphone level, 0 to 1, while it listens.
    Level(f32),
    /// The user began (true) or finished (false) a sentence.
    Talking(bool),
    /// The microphone gives sound, or nothing at all.
    Mic(bool),
    /// What was heard is no request: shown for a moment, nothing is done.
    Overheard(String),
    /// The user said to stop listening.
    Mute,
    /// The request the brain took up.
    Task(String),
    /// The brain is planning.
    Thinking,
    /// The agent wrote to the user.
    Say(String),
    /// A step is about to run, in words.
    Step(String),
    /// The agent's pointer travels there within the given milliseconds.
    Glide { x: f64, y: f64, ms: u32 },
    /// The agent clicks where its pointer is.
    Press,
    /// It draws over the screen.
    Draw(Draw),
    /// Is this all right? The answer goes back with `id`.
    Ask { id: String, text: String, seconds: f64 },
    /// The question is no longer open.
    AskGone,
    /// The task is over. `ok`: it was done. `text`: what it says about it.
    Done { ok: bool, text: String },
    /// Something failed; nothing is running.
    Problem(String),
    /// The user stopped it.
    Stopped(Why),
    /// Before the first run, or when someone new would see the screen.
    Consent { recipients: Vec<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Esc twice.
    Escape,
    /// The stop button, or the spoken word.
    Asked,
}

/// What the window and the microphone tell the session.
#[derive(Debug, Clone, PartialEq)]
pub enum ToWorker {
    /// A piece of what the user says, while they say it.
    Speech(Vec<u8>),
    SpeechEnd,
    Text(String),
    Answer {
        id: String,
        yes: bool,
    },
    Consent(bool),
    /// Start the brain again: the settings changed, or it could not work.
    Restart,
    Stop,
    Quit,
}
