//! What the panel asks of the computer, and the shapes it is answered in.
//!
//! A quick request is answered at once. One that takes a while, such as looking at the screen or
//! working on a goal, is only started: its answer comes back later as a [`Message`], and so does
//! everything that happens on the way. The panel is told each message in turn, so the panel itself
//! never waits, and a test can tell it exactly what happened in exactly that order.

use std::sync::Arc;

pub use opendive_core::{Display, Ending, Mode, Point, Size, Spot, Step};
pub use opendive_model::claude::State as ClaudeState;
pub use opendive_model::codex::{Offered, State as CodexState};
pub use opendive_model::ollama::State as OllamaState;
pub use opendive_model::{Provider, Spent};

/// Said when something failed and gave no reason.
pub const NO_REASON: &str = "Something went wrong. The log in Settings may have details.";

/// The sentence to show for a failure: its own, or a plain one when it brought none.
pub fn message_of(error: &str) -> String {
    let error = error.trim();
    if error.is_empty() { NO_REASON.to_owned() } else { error.to_owned() }
}

/// A picture of the screen: commands point at pixels of `frame`.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub frame: Size,
    pub display: Display,
    /// The picture, as a JPEG.
    pub preview: Arc<[u8]>,
    pub took_ms: u64,
}

/// The setup saved in the app. The key itself never comes back: only how it ends, or nothing for
/// a short one or none. `model` is empty for the usual one, and `address` for all but a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub provider: Provider,
    pub model: String,
    pub key_end: String,
    pub address: String,
}

/// A setup to save. An empty key keeps the one saved for that provider and address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub provider: Provider,
    pub key: String,
    pub model: String,
    pub address: String,
}

/// The shortcut that shows the panel from any program, such as "Ctrl+Shift+Space".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summon {
    pub keys: String,
    /// Another program holds it, so it does nothing.
    pub taken: bool,
    /// It is the one the app comes with.
    pub usual: bool,
}

/// What the panel is shown with, from the shortcut or the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// The cursor goes in the box.
    Box,
    Settings,
}

/// What happens while something that was sent is worked on.
#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    /// The screen is being looked at and the model asked. Turns count from 1. `esc`: the Esc key
    /// will stop the run, as another program may hold it.
    Asking { turn: usize, esc: bool },
    /// A command, carried out or in dry-run only shown.
    Step(Step),
    /// A line the model wrote that could not be carried out.
    Problem { line: String, message: String },
    /// The person has taken the mouse. Nothing is done until they have let go of it.
    Waiting,
    /// The next step is risky. It is left until it is approved by this number, or something else
    /// is said, which is a no.
    Approval { id: u64, question: String },
    /// An answer was paid for: what it cost, and everything spent so far.
    Spent { spent: Spent, total: Spent },
    /// Someone asked the run to stop, with the button or the Esc key. It ends before its next command.
    Stopping,
    /// The open microphone heard something said, which is being written down.
    Writing,
    /// What was said, written down. Empty when no words were in it.
    Heard(String),
    /// What was said could not be written down, with why.
    Unheard(String),
    /// How loud the open microphone was, from 0 to 1, for each twentieth of a second since it was
    /// last told.
    Level(Vec<f32>),
    /// The open microphone gave no sound at all, so it was closed. The system keeps it from the
    /// app, or it is muted.
    NoSound,
    /// How much of the voice file has come, from 0 to 100.
    Fetching(usize),
}

/// What comes back to the panel later: the answer to something that takes a while, or something
/// that happened on the way.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Progress(Progress),
    /// The shortcut or the tray showed the panel.
    Opened(Opening),
    /// The answer to [`Desktop::look`].
    Looked(Result<Shot, String>),
    /// The answer to [`Desktop::send`]: how a goal ended, or nothing for a single command.
    Sent(Result<Option<Ending>, String>),
    /// The answer to [`Desktop::ask_update`]: the version after this one, when there is one.
    Newer(Option<String>),
    /// The answer to [`Desktop::ask_codex`].
    Codex(CodexState),
    /// The answer to [`Desktop::ask_claude`].
    Claude(ClaudeState),
    /// The answer to [`Desktop::ask_ollama`].
    Ollama(OllamaState),
    /// The answer to [`Desktop::get_voice`]: whether the voice file came, false when it was cancelled.
    Voice(Result<bool, String>),
    /// The answer to [`Desktop::listen`]: whether the microphone is open, false when the voice file
    /// must be downloaded first.
    Listened(Result<bool, String>),
}

/// The panel's side of the app. The real one works on this computer; tests use
/// [`crate::fakes::FakeDesktop`].
pub trait Desktop {
    fn mode(&self) -> Mode;
    fn set_mode(&self, mode: Mode) -> Result<(), String>;
    /// The name of the model that goals are sent to, or why none is set up.
    fn model(&self) -> Result<String, String>;
    /// The setup saved in the app, or nothing when none was.
    fn settings(&self) -> Option<Saved>;
    /// Saves a setup, or says why it was not saved.
    fn save_settings(&self, change: Change) -> Result<(), String>;
    /// Deletes the saved setup, key and all.
    fn forget_settings(&self) -> Result<(), String>;
    /// Asks the Codex on this computer who is signed in. Answered with [`Message::Codex`].
    fn ask_codex(&self);
    /// Asks the Claude Code on this computer who is signed in. Answered with [`Message::Claude`].
    fn ask_claude(&self);
    /// Asks the Ollama on this computer which of its models read pictures. Answered with
    /// [`Message::Ollama`].
    fn ask_ollama(&self);
    fn shortcut(&self) -> Result<Summon, String>;
    /// Changes the shortcut at once, to keys such as "ctrl+shift+Space" or, with nothing, the usual
    /// ones. When they cannot be used, says why, and the old ones still work.
    fn set_shortcut(&self, keys: Option<&str>) -> Result<Summon, String>;
    /// Everything spent through the app on this computer.
    fn spent(&self) -> Spent;
    /// Asks whether a newer version is out. Answered with [`Message::Newer`].
    fn ask_update(&self);
    /// Opens the website in the browser, where the newest installer is.
    fn get_update(&self) -> Result<(), String>;
    /// Takes a picture of the screen. Answered with [`Message::Looked`].
    fn look(&self);
    /// Sends what was written: a command, or a goal in plain words for the model. What happens on
    /// the way comes as [`Message::Progress`], and the end as [`Message::Sent`].
    fn send(&self, line: &str);
    /// Says more to the goal being worked on. False when no goal is: the words went nowhere.
    fn steer(&self, line: &str) -> bool;
    /// Says yes to the one risky step that was asked about with this number.
    fn approve(&self, id: u64);
    /// Ends the goal being worked on, before its next command.
    fn stop(&self);
    /// Opens the microphone, which listens until [`Desktop::stop_listening`]. Answered with
    /// [`Message::Listened`]: false, and it stays closed, when the voice file must be downloaded
    /// first. Reading the speech model off the disk takes a moment, so the window does not wait.
    fn listen(&self);
    /// Downloads the voice file. How far it is comes as progress, and the end as [`Message::Voice`].
    fn get_voice(&self);
    fn cancel_voice(&self);
    fn stop_listening(&self);
    /// Opens the folder the log is in.
    fn open_logs(&self) -> Result<(), String>;
    fn minimize(&self);
    fn close(&self);
}
