//! A stand-in for the computer, for tests: what it holds, and every request made to it.
//!
//! It answers a command the way the real one would, for the few commands tests write: `click X Y`,
//! `move X Y`, `type "text"` and `done "summary"`. Anything else it is sent is a goal, which stays
//! open until the test ends it with [`FakeDesktop::finish`] or [`FakeDesktop::fail`]. What it would
//! answer later is queued, and [`FakeDesktop::next_message`] gives it out in order.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Arc;

use opendive_core::{Ending, Mode, Place, Point, Spot, Step, Written};

use crate::desktop::{
    Change, ClaudeState, CodexState, Desktop, Display, Message, OllamaState, Opening, Progress, Provider, Saved, Shot, Size, Spent, Summon,
};

/// A 1280×720 picture of a 1920×1080 screen. Its JPEG is a stand-in: tests never hold a real one.
pub fn shot() -> Shot {
    Shot {
        frame: Size { width: 1280, height: 720 },
        display: Display {
            id: 1,
            origin: Point { x: 0, y: 0 },
            size: Size { width: 1920, height: 1080 },
            primary: true,
        },
        preview: Arc::from(&b"jpeg"[..]),
        took_ms: 38,
    }
}

/// The step the real side would answer with for `line`, on `shot`.
pub fn step_on(line: &str, performed: bool, shot: &Shot) -> Step {
    let Written::Command(command) = Written::read(line) else {
        panic!("The fake desktop does not know the command: {line}");
    };
    let pixel = match command.at() {
        Some(Place::Pixel(pixel)) => Some(pixel),
        _ => None,
    };
    let (at, spot) = match pixel {
        Some(pixel) => {
            let across = (f64::from(pixel.x) + 0.5) / f64::from(shot.frame.width);
            let down = (f64::from(pixel.y) + 0.5) / f64::from(shot.frame.height);
            let at = Point {
                x: (across * f64::from(shot.display.size.width)) as i32,
                y: (down * f64::from(shot.display.size.height)) as i32,
            };
            (Some(at), Some(Spot { x: across, y: down }))
        }
        None => (None, None),
    };
    Step {
        line: line.to_owned(),
        command,
        at,
        spot,
        control: None,
        opens: None,
        performed,
    }
}

/// The step the real side would answer with for `line`, on the usual picture.
pub fn step(line: &str, performed: bool) -> Step {
    step_on(line, performed, &shot())
}

/// What the fake takes as a command. Anything else is a goal, as `open the settings` is.
fn is_command(line: &str) -> bool {
    let words: Vec<&str> = line.split(' ').collect();
    let pointed = matches!(words.as_slice(), ["click" | "move", x, y] if x.parse::<u32>().is_ok() && y.parse::<u32>().is_ok());
    let quoted = |verb: &str| {
        line.strip_prefix(verb)
            .is_some_and(|rest| rest.starts_with('"') && rest.ends_with('"') && rest.len() > 1)
    };
    pointed || quoted("type ") || quoted("done ")
}

pub struct FakeDesktop {
    /// Every request, in order: "look", "send click 1 2", "steer use the menu", "setMode drive",
    /// "stop", "listen", "stopListening", "close".
    pub requests: RefCell<Vec<String>>,
    pub current: Cell<Mode>,
    pub shot: RefCell<Shot>,
    /// The model goals are sent to. Empty when none is set up.
    pub model_name: RefCell<String>,
    /// When set, look, send, getting the update and opening the log are refused with this sentence.
    pub refusal: RefCell<String>,
    /// The setup saved in the app, and the key that goes with it.
    pub saved: RefCell<Option<Saved>>,
    pub saved_key: RefCell<String>,
    /// What Codex says of itself. Nothing while it has not answered: then it never does.
    pub codex: RefCell<Option<CodexState>>,
    /// What Claude Code says of itself. Nothing while it has not answered: then it never does.
    pub claude: RefCell<Option<ClaudeState>>,
    pub ollama: RefCell<OllamaState>,
    /// The version that came after this one. Empty when this is the newest.
    pub newer: RefCell<String>,
    /// Everything spent so far.
    pub total: Cell<Spent>,
    pub summon: RefCell<Summon>,
    /// When set, the shortcut cannot be changed, with this sentence.
    pub no_shortcut: RefCell<String>,
    /// When set, settings cannot be saved or forgotten, with this sentence.
    pub no_saving: RefCell<String>,
    /// When set, the microphone cannot be opened, with this sentence.
    pub no_microphone: RefCell<String>,
    /// Whether the voice file must be downloaded before the microphone can be opened.
    pub no_voice: Cell<bool>,
    /// A goal is open on this side: it has been sent and has not ended.
    goal: Cell<bool>,
    /// The voice file is being downloaded, and has not come yet.
    fetching: Cell<bool>,
    /// What the fake will answer, in order, as the real side would later.
    outbox: RefCell<VecDeque<Message>>,
}

impl Default for FakeDesktop {
    fn default() -> Self {
        Self {
            requests: RefCell::default(),
            current: Cell::new(Mode::DryRun),
            shot: RefCell::new(shot()),
            model_name: RefCell::new("test-model".to_owned()),
            refusal: RefCell::default(),
            saved: RefCell::default(),
            saved_key: RefCell::default(),
            codex: RefCell::new(Some(CodexState::Missing)),
            claude: RefCell::new(Some(ClaudeState::Missing)),
            ollama: RefCell::new(OllamaState::Missing),
            newer: RefCell::default(),
            total: Cell::default(),
            summon: RefCell::new(Summon {
                keys: "Ctrl+Shift+Space".to_owned(),
                taken: false,
                usual: true,
            }),
            no_shortcut: RefCell::default(),
            no_saving: RefCell::default(),
            no_microphone: RefCell::default(),
            no_voice: Cell::new(false),
            goal: Cell::new(false),
            fetching: Cell::new(false),
            outbox: RefCell::default(),
        }
    }
}

impl FakeDesktop {
    /// The requests that start with `prefix`, such as every "send".
    pub fn sent(&self, prefix: &str) -> Vec<String> {
        self.requests
            .borrow()
            .iter()
            .filter(|request| request.starts_with(prefix))
            .cloned()
            .collect()
    }

    /// The next thing the real side would have answered, in order.
    pub fn next_message(&self) -> Option<Message> {
        self.outbox.borrow_mut().pop_front()
    }

    fn request(&self, request: impl Into<String>) {
        self.requests.borrow_mut().push(request.into());
    }

    fn answer(&self, message: Message) {
        self.outbox.borrow_mut().push_back(message);
    }

    fn refused(&self) -> Option<String> {
        let refusal = self.refusal.borrow();
        (!refusal.is_empty()).then(|| refusal.clone())
    }

    /// Something happens while a goal is worked on.
    pub fn tell(&self, progress: Progress) {
        self.answer(Message::Progress(progress));
    }

    /// Something is said into the open microphone, and comes back as these words.
    pub fn say(&self, words: &str) {
        self.tell(Progress::Writing);
        self.tell(Progress::Heard(words.to_owned()));
    }

    /// The shortcut or the tray shows the panel.
    pub fn open(&self, opening: Opening) {
        self.answer(Message::Opened(opening));
    }

    /// The goal being worked on ends this way.
    pub fn finish(&self, ending: Ending) {
        self.end_quietly();
        self.answer(Message::Sent(Ok(Some(ending))));
    }

    /// The goal being worked on fails with this sentence.
    pub fn fail(&self, reason: &str) {
        self.end_quietly();
        self.answer(Message::Sent(Err(reason.to_owned())));
    }

    /// The goal has ended on this side, and the panel has not been told yet: words said to it now
    /// go nowhere.
    pub fn end_quietly(&self) {
        self.goal.set(false);
    }

    /// The voice file is here.
    pub fn voice_came(&self) {
        self.no_voice.set(false);
        if self.fetching.replace(false) {
            self.answer(Message::Voice(Ok(true)));
        }
    }

    /// The voice file did not come, with this sentence.
    pub fn voice_failed(&self, reason: &str) {
        if self.fetching.replace(false) {
            self.answer(Message::Voice(Err(reason.to_owned())));
        }
    }
}

impl Desktop for FakeDesktop {
    fn mode(&self) -> Mode {
        self.request("mode");
        self.current.get()
    }

    fn set_mode(&self, mode: Mode) -> Result<(), String> {
        self.request(format!(
            "setMode {}",
            match mode {
                Mode::DryRun => "dry-run",
                Mode::Drive => "drive",
            }
        ));
        self.current.set(mode);
        Ok(())
    }

    fn model(&self) -> Result<String, String> {
        self.request("model");
        let name = self.model_name.borrow();
        if name.is_empty() {
            Err("No model is set up. Add OPENROUTER_API_KEY or OPENAI_API_KEY to the .env file.".to_owned())
        } else {
            Ok(name.clone())
        }
    }

    fn settings(&self) -> Option<Saved> {
        self.request("settings");
        self.saved.borrow().clone()
    }

    /// Saves as the real side does: an empty key keeps the one saved for that provider, and a
    /// server needs none. The model in use becomes the one named, or the provider's usual one.
    fn save_settings(&self, change: Change) -> Result<(), String> {
        self.request(format!("saveSettings {}", provider_name(change.provider)));
        let refusal = self.no_saving.borrow().clone();
        if !refusal.is_empty() {
            return Err(refusal);
        }
        if matches!(change.provider, Provider::ChatGpt | Provider::Claude | Provider::Ollama) {
            self.saved_key.borrow_mut().clear();
            *self.saved.borrow_mut() = Some(Saved {
                provider: change.provider,
                model: change.model.clone(),
                key_end: String::new(),
                address: String::new(),
            });
            *self.model_name.borrow_mut() = if change.model.is_empty() {
                "ChatGPT".to_owned()
            } else {
                change.model
            };
            return Ok(());
        }
        let kept = match self.saved.borrow().as_ref() {
            Some(saved) if saved.provider == change.provider => self.saved_key.borrow().clone(),
            _ => String::new(),
        };
        let key = if change.key.trim().is_empty() {
            kept
        } else {
            change.key.trim().to_owned()
        };
        if key.is_empty() && change.provider != Provider::Other {
            return Err("Paste your key first.".to_owned());
        }
        let key_end: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
        *self.saved_key.borrow_mut() = key;
        let model = change.model.trim().to_owned();
        *self.saved.borrow_mut() = Some(Saved {
            provider: change.provider,
            model: model.clone(),
            key_end,
            address: change.address.trim().to_owned(),
        });
        *self.model_name.borrow_mut() = if model.is_empty() {
            format!("usual-{}-model", provider_name(change.provider))
        } else {
            model
        };
        Ok(())
    }

    fn forget_settings(&self) -> Result<(), String> {
        self.request("forgetSettings");
        let refusal = self.no_saving.borrow().clone();
        if !refusal.is_empty() {
            return Err(refusal);
        }
        *self.saved.borrow_mut() = None;
        self.saved_key.borrow_mut().clear();
        self.model_name.borrow_mut().clear();
        Ok(())
    }

    fn ask_codex(&self) {
        self.request("codexState");
        if let Some(state) = self.codex.borrow().clone() {
            self.answer(Message::Codex(state));
        }
    }

    fn ask_claude(&self) {
        self.request("claudeState");
        if let Some(state) = self.claude.borrow().clone() {
            self.answer(Message::Claude(state));
        }
    }

    fn ask_ollama(&self) {
        self.request("ollamaState");
        let state = self.ollama.borrow().clone();
        self.answer(Message::Ollama(state));
    }

    fn shortcut(&self) -> Result<Summon, String> {
        Ok(self.summon.borrow().clone())
    }

    fn set_shortcut(&self, keys: Option<&str>) -> Result<Summon, String> {
        self.request(format!("setShortcut {}", keys.unwrap_or("null")));
        let refusal = self.no_shortcut.borrow().clone();
        if !refusal.is_empty() {
            return Err(refusal);
        }
        let summon = Summon {
            keys: keys.unwrap_or("Ctrl+Shift+Space").to_owned(),
            taken: false,
            usual: keys.is_none(),
        };
        *self.summon.borrow_mut() = summon.clone();
        Ok(summon)
    }

    fn spent(&self) -> Spent {
        self.request("spent");
        self.total.get()
    }

    fn ask_update(&self) {
        self.request("update");
        let newer = self.newer.borrow().clone();
        self.answer(Message::Newer((!newer.is_empty()).then_some(newer)));
    }

    fn get_update(&self) -> Result<(), String> {
        self.request("getUpdate");
        self.refused().map_or(Ok(()), Err)
    }

    fn look(&self) {
        self.request("look");
        let answer = self.refused().map_or_else(|| Ok(self.shot.borrow().clone()), Err);
        self.answer(Message::Looked(answer));
    }

    fn send(&self, line: &str) {
        self.request(format!("send {line}"));
        if let Some(refusal) = self.refused() {
            return self.answer(Message::Sent(Err(refusal)));
        }
        if is_command(line) {
            let performed = self.current.get() == Mode::Drive;
            let step = step_on(line, performed, &self.shot.borrow());
            self.tell(Progress::Step(step));
            self.answer(Message::Sent(Ok(None)));
        } else {
            self.goal.set(true);
        }
    }

    /// Heard only while a goal is open, as on the real side.
    fn steer(&self, line: &str) -> bool {
        self.request(format!("steer {line}"));
        self.goal.get()
    }

    fn approve(&self, id: u64) {
        self.request(format!("approve {id}"));
    }

    fn stop(&self) {
        self.request("stop");
        self.tell(Progress::Stopping);
    }

    fn listen(&self) {
        self.request("listen");
        let refusal = self.no_microphone.borrow().clone();
        let listened = if refusal.is_empty() {
            Ok(!self.no_voice.get())
        } else {
            Err(refusal)
        };
        self.answer(Message::Listened(listened));
    }

    /// Stays open until the test ends it with `voice_came` or `voice_failed`, also once it is
    /// cancelled: the real one takes a moment too.
    fn get_voice(&self) {
        self.request("getVoice");
        self.fetching.set(true);
    }

    fn cancel_voice(&self) {
        self.request("cancelVoice");
    }

    fn stop_listening(&self) {
        self.request("stopListening");
    }

    fn open_logs(&self) -> Result<(), String> {
        self.request("openLogs");
        self.refused().map_or(Ok(()), Err)
    }

    fn minimize(&self) {
        self.request("minimize");
    }

    fn close(&self) {
        self.request("close");
    }
}

/// A provider as it is written in settings.
pub fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::OpenRouter => "openrouter",
        Provider::OpenAi => "openai",
        Provider::ChatGpt => "chatgpt",
        Provider::Claude => "claude",
        Provider::Ollama => "ollama",
        Provider::Other => "server",
    }
}
