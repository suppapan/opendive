//! The whole window, as a person sees it: a picture of the screen, what was done on it, and one box
//! to ask for the next thing. Here is only what it shows and what it does when pressed; the drawing
//! is in [`crate::ui`].

use std::collections::VecDeque;
use std::rc::Rc;

use opendive_core::{Command, Ending, Mode, Point, Spot, Step};

use crate::desktop::{Desktop, Message, Opening, Progress, Shot, Spent, message_of};
use crate::model_settings::{Done, ModelSettings};
use crate::shortcut::{KeyPress, ShortcutSetting};
use crate::spent::spent_text;
use crate::steps::{step_place, step_title};

/// What each mode does, in one line.
pub fn mode_about(mode: Mode) -> &'static str {
    match mode {
        Mode::DryRun => "Dry-run shows each step without doing it.",
        Mode::Drive => "Drive uses your real mouse and keyboard.",
    }
}

/// What a run that ended without finishing leaves in the list. A run that finished has said so itself.
fn ending_note(ending: &Ending) -> &'static str {
    match ending {
        Ending::Stopped => "Stopped",
        Ending::OutOfTurns => "Stopped: ran out of steps before finishing",
        Ending::Done { .. } | Ending::Shown => "",
    }
}

/// Whether the words are a plain yes, and nothing more.
pub fn is_yes(words: &str) -> bool {
    let words = words.trim().to_lowercase();
    let words = words.strip_suffix(['.', '!']).unwrap_or(&words);
    matches!(words, "yes" | "yeah" | "yep" | "ok" | "okay")
}

/// Said when a yes to a risky step was only heard.
pub const PRESS_YES: &str = "Press Yes to allow it.";

/// Said in the list once the voice file is here.
pub const VOICE_READY: &str = "Voice is ready. Press Talk to speak.";

/// One line of the list: a step, a question asked before a risky step, a note about the run, what
/// the person said, or what a goal cost.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Step(Step),
    /// What is about to happen, whole: it is what the person says yes to.
    Asked(String),
    /// Such as a line that was skipped, with why under it, or that the run was stopped.
    Note {
        text: String,
        about: Option<String>,
    },
    /// The person's own words, at the start or while the goal was worked on.
    Said(String),
    Spent(String),
}

impl Entry {
    /// The line's words, as they read from left to right.
    pub fn text(&self) -> String {
        match self {
            Self::Step(step) => {
                let mut parts = vec![step_title(&step.command)];
                let place = step_place(step);
                if !place.is_empty() {
                    parts.push(place);
                }
                if !is_spoken(&step.command) {
                    parts.push(if step.performed { "Done" } else { "Shown" }.to_owned());
                }
                parts.join(" ")
            }
            Self::Asked(text) | Self::Said(text) | Self::Spent(text) => text.clone(),
            Self::Note { text, about: None } => text.clone(),
            Self::Note { text, about: Some(about) } => format!("{text} {about}"),
        }
    }
}

/// Words for the person, shown whole. They are neither done to the screen nor only shown.
pub fn is_spoken(command: &Command) -> bool {
    matches!(command, Command::Done { .. } | Command::Ask { .. })
}

/// The microphone: closed, open and waiting for something to be said, or open while what was said
/// is written down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    Off,
    Listening,
    Writing,
}

/// The voice file is missing: the person is asked whether to download it, or it is how far that is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    Asked,
    Fetching(usize),
}

/// What is shown in place of everything under the title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Settings,
    Model,
}

/// The quick answers to what the goal waits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The goal asked something. Anything else is written in the box.
    Question,
    /// A risky step waits for a yes. Anything else is a no.
    Approval(u64),
}

impl Answer {
    pub fn hint(self) -> &'static str {
        match self {
            Self::Question => "Or type an answer.",
            Self::Approval(_) => "Or tell it what to do instead.",
        }
    }
}

/// The settings: one row each. One that takes more than a row, as the model does, has a page of its own.
pub struct SettingsView {
    pub shortcut: ShortcutSetting,
    /// Why the log could not be opened.
    pub log_problem: String,
}

/// How many of the microphone's levels are kept to be drawn: the last few seconds.
pub const LEVELS: usize = 60;

pub struct Panel {
    desktop: Rc<dyn Desktop>,
    mac: bool,
    mode: Mode,
    model: String,
    shot: Option<Shot>,
    looking: bool,
    entries: Vec<Entry>,
    aim: Option<Spot>,
    line: String,
    busy: bool,
    /// A goal is with the model: it is being asked, or its commands are being carried out.
    working: bool,
    asking: bool,
    /// The person has the mouse, and the goal waits until they have let go of it.
    waiting: bool,
    /// The goal has asked something, and waits until something is said back.
    asked: bool,
    /// The risky step that waits for a yes, by the number of its question.
    approval: Option<u64>,
    /// Whether the Esc key will stop the goal being worked on. Another program may hold that key.
    esc_stops: bool,
    stopping: bool,
    /// What the goal being worked on has cost so far.
    spent: Spent,
    error: String,
    voice: Voice,
    /// How loud the microphone was lately, oldest first, while it is open.
    levels: VecDeque<f32>,
    offer: Option<Offer>,
    /// What is shown in place of everything under the title bar: the last of these. Back leaves the
    /// one before it.
    pages: Vec<Page>,
    settings: Option<SettingsView>,
    model_settings: Option<ModelSettings>,
    /// The version that came after this one, when the website says one did.
    newer: String,
    /// The download of the voice file is waited for. One that was cancelled no longer is.
    getting: bool,
    /// What was sent, until it ends.
    sent: Option<String>,
    /// The goal that was sent, until the model is first asked about it: then it goes into the list.
    goal: String,
    /// Where the newest step pointed, to be marked once a dry-run has ended.
    last_spot: Option<Spot>,
    /// What the goal has cost, and everything spent.
    cost_goal: Spent,
    cost_total: Spent,
    /// A picture is taken for the mark of a dry-run that ended: it goes on that picture.
    aim_after_look: Option<Spot>,
    /// How many times the cursor was put in the box: the window puts it there when this grows.
    focus: u64,
}

impl Panel {
    /// Opens in the mode the app is in, with the model goals go to, and asks whether a newer version is out.
    pub fn new(desktop: Rc<dyn Desktop>, mac: bool) -> Self {
        let mode = desktop.mode();
        // With no model set up, a goal says why when it is sent.
        let model = desktop.model().unwrap_or_default();
        desktop.ask_update();
        Self {
            desktop,
            mac,
            mode,
            model,
            shot: None,
            looking: false,
            entries: Vec::new(),
            aim: None,
            line: String::new(),
            busy: false,
            working: false,
            asking: false,
            waiting: false,
            asked: false,
            approval: None,
            esc_stops: false,
            stopping: false,
            spent: Spent::default(),
            error: String::new(),
            voice: Voice::Off,
            levels: VecDeque::new(),
            offer: None,
            pages: Vec::new(),
            settings: None,
            model_settings: None,
            newer: String::new(),
            getting: false,
            sent: None,
            goal: String::new(),
            last_spot: None,
            cost_goal: Spent::default(),
            cost_total: Spent::default(),
            aim_after_look: None,
            focus: 0,
        }
    }

    // What it shows.

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The mode cannot change under a goal that is being worked on.
    pub fn mode_locked(&self) -> bool {
        self.busy
    }

    /// The model goals are sent to, as its button says it. With none set up, it says how to add one.
    pub fn model_label(&self) -> &str {
        if self.model.is_empty() { "Add a model" } else { &self.model }
    }

    pub fn has_model(&self) -> bool {
        !self.model.is_empty()
    }

    /// The model's button opens its settings, but not under a goal.
    pub fn model_locked(&self) -> bool {
        self.busy
    }

    /// The picture of the screen: there is one only in dry-run. In Drive the screen itself shows what happens.
    pub fn screen(&self) -> Option<(Option<&Shot>, bool, Option<Spot>)> {
        (self.mode == Mode::DryRun).then_some((self.shot.as_ref(), self.looking, self.aim))
    }

    /// What the button on an empty picture says.
    pub fn look_label(&self) -> &'static str {
        if self.looking { "Looking…" } else { "Look at the screen" }
    }

    /// The size of the picture and how long the look took: "1280 × 720 · 38 ms".
    pub fn shot_info(&self) -> Option<String> {
        self.shot
            .as_ref()
            .map(|shot| format!("{} × {} · {} ms", shot.frame.width, shot.frame.height, shot.took_ms))
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Nothing has been asked yet, and nothing is being done: the window has room for things to try.
    pub fn fresh(&self) -> bool {
        !self.busy && self.entries.is_empty() && self.status().is_empty()
    }

    /// While the goal waits, for the model or for the person to let go of the mouse, a last line says what for.
    pub fn status(&self) -> &'static str {
        if self.approval.is_some() && !self.stopping {
            "Waiting for your approval"
        } else if self.waiting {
            "Waiting while you use the mouse"
        } else if self.asking {
            "Looking at the screen"
        } else {
            ""
        }
    }

    /// The list as it reads: each line's words, and the status line last.
    pub fn list(&self) -> Vec<String> {
        let mut lines: Vec<String> = self.entries.iter().map(Entry::text).collect();
        let status = self.status();
        if !status.is_empty() {
            lines.push(status.to_owned());
        }
        lines
    }

    pub fn line(&self) -> &str {
        &self.line
    }

    pub fn placeholder(&self) -> &'static str {
        if self.working {
            "Add something to the task"
        } else {
            "Type a task or command"
        }
    }

    /// Whether the goal can be stopped, and whether the Stop button can be pressed.
    pub fn stop_button(&self) -> Option<bool> {
        self.working.then_some(!self.stopping)
    }

    /// What the button that sends says: Run, or Say while a goal is worked on.
    pub fn send_label(&self) -> &'static str {
        if self.working { "Say" } else { "Run" }
    }

    /// A single command, or a goal the model has not been asked about yet, holds the box until it ends.
    fn held_up(&self) -> bool {
        self.busy && !self.working
    }

    pub fn can_send(&self) -> bool {
        !self.held_up() && !self.line.trim().is_empty()
    }

    /// The quick answers, while the goal waits on the person.
    pub fn answer(&self) -> Option<Answer> {
        if !self.working || self.stopping {
            return None;
        }
        if self.asked {
            return Some(Answer::Question);
        }
        self.approval.map(Answer::Approval)
    }

    /// How loud the microphone was lately, oldest first: at most [`LEVELS`] of them.
    pub fn levels(&self) -> &VecDeque<f32> {
        &self.levels
    }

    pub fn voice(&self) -> Voice {
        self.voice
    }

    pub fn offer(&self) -> Option<Offer> {
        self.offer
    }

    /// One quiet line under the box: what went wrong, or how to stop what is going on, or else what
    /// the mode does. An open microphone says so first. True when it says what went wrong.
    pub fn note(&self) -> (String, bool) {
        if !self.error.is_empty() {
            return (self.error.clone(), true);
        }
        let doing = if self.working {
            let working = if self.stopping {
                "Stopping…"
            } else if self.esc_stops {
                "Press Esc to stop."
            } else {
                "Press Stop to end."
            };
            let spent = spent_text(self.spent);
            if spent.is_empty() {
                working.to_owned()
            } else {
                format!("{working} Spent {spent} so far.")
            }
        } else {
            mode_about(self.mode).to_owned()
        };
        let note = match self.voice {
            Voice::Writing => "Writing down what you said.".to_owned(),
            Voice::Listening => format!("Listening. {doing}"),
            Voice::Off => doing,
        };
        (note, false)
    }

    pub fn page(&self) -> Option<Page> {
        self.pages.last().copied()
    }

    pub fn settings(&self) -> Option<&SettingsView> {
        self.settings.as_ref().filter(|_| self.page() == Some(Page::Settings))
    }

    pub fn settings_mut(&mut self) -> Option<&mut SettingsView> {
        let shown = self.page() == Some(Page::Settings);
        self.settings.as_mut().filter(|_| shown)
    }

    pub fn model_settings(&self) -> Option<&ModelSettings> {
        self.model_settings.as_ref().filter(|_| self.page() == Some(Page::Model))
    }

    pub fn model_settings_mut(&mut self) -> Option<&mut ModelSettings> {
        let shown = self.page() == Some(Page::Model);
        self.model_settings.as_mut().filter(|_| shown)
    }

    /// The settings cannot be opened while a goal is worked on.
    pub fn settings_locked(&self) -> bool {
        self.busy
    }

    /// "Version 0.2.0 is out", once the website says so.
    pub fn newer(&self) -> Option<String> {
        (!self.newer.is_empty()).then(|| format!("Version {} is available", self.newer))
    }

    /// How many times the cursor was put in the box.
    pub fn focus(&self) -> u64 {
        self.focus
    }

    // What comes back.

    /// Takes what came back from the computer, in the order it came.
    pub fn receive(&mut self, message: Message) {
        match message {
            Message::Progress(progress) => self.progress(progress),
            Message::Opened(opening) => self.opened(opening),
            Message::Looked(looked) => self.looked(looked),
            Message::Sent(sent) => self.ended(sent),
            Message::Newer(newer) => self.newer = newer.unwrap_or_default(),
            Message::Codex(state) => {
                if let Some(page) = self.model_settings.as_mut() {
                    page.codex_answered(state);
                }
            }
            Message::Claude(state) => {
                if let Some(page) = self.model_settings.as_mut() {
                    page.claude_answered(state);
                }
            }
            Message::Ollama(state) => {
                if let Some(page) = self.model_settings.as_mut() {
                    page.ollama_answered(state);
                }
            }
            Message::Listened(listened) => self.listened(listened),
            Message::Voice(voice) => self.voice_came(voice),
        }
    }

    fn progress(&mut self, progress: Progress) {
        match progress {
            Progress::Asking { turn, esc } => {
                if turn == 1 {
                    // The goal is with the model now. The box is free for what the person says next.
                    self.entries.push(Entry::Said(self.goal.clone()));
                    // A goal that was said left the box alone, and what is being written there stays.
                    if self.line.trim() == self.goal {
                        self.line.clear();
                    }
                }
                self.working = true;
                self.asking = true;
                self.waiting = false;
                self.asked = false;
                self.approval = None;
                self.esc_stops = esc;
            }
            Progress::Step(step) => {
                self.asking = false;
                let spot = step.spot;
                if let Command::Ask { .. } = step.command {
                    // In dry-run the question is only shown: nothing waits for an answer.
                    self.asked = step.performed;
                    self.entries.push(Entry::Step(step));
                    return;
                }
                self.entries.push(Entry::Step(step));
                if let Some(spot) = spot {
                    self.last_spot = Some(spot);
                    self.aim = Some(spot);
                }
            }
            Progress::Problem { line, message } => {
                self.asking = false;
                self.entries.push(Entry::Note {
                    text: format!("Skipped: {line}"),
                    about: Some(message),
                });
            }
            Progress::Waiting => {
                self.asking = false;
                self.waiting = true;
            }
            Progress::Approval { id, question } => {
                self.asking = false;
                self.approval = Some(id);
                self.entries.push(Entry::Asked(question));
            }
            Progress::Spent { spent, total } => {
                self.cost_goal += spent;
                self.cost_total = total;
                self.spent = self.cost_goal;
            }
            Progress::Stopping => self.stopping = true,
            Progress::Writing => {
                if self.voice != Voice::Off {
                    self.voice = Voice::Writing;
                }
            }
            Progress::Heard(words) => {
                let open = self.voice != Voice::Off;
                if open {
                    self.voice = Voice::Listening;
                }
                self.hear(open, &words);
            }
            Progress::Unheard(message) => {
                if self.voice != Voice::Off {
                    self.voice = Voice::Listening;
                }
                self.error = message;
            }
            Progress::Level(levels) => {
                if self.voice != Voice::Off {
                    self.levels.extend(levels);
                    let over = self.levels.len().saturating_sub(LEVELS);
                    self.levels.drain(..over);
                }
            }
            Progress::NoSound => {
                if self.voice != Voice::Off {
                    self.voice = Voice::Off;
                    self.error = if self.mac {
                        "No sound from the microphone. Please check System Settings › Privacy & Security › Microphone."
                    } else {
                        "No sound from the microphone. Please check Settings › Privacy & security › Microphone."
                    }
                    .to_owned();
                }
            }
            Progress::Fetching(percent) => {
                if let Some(Offer::Fetching(_)) = self.offer {
                    self.offer = Some(Offer::Fetching(percent));
                }
            }
        }
    }

    /// What was said goes where the same words would go from the box, with nothing pressed: to the
    /// goal being worked on, or else as a new goal. Where neither can take them, they are written down.
    fn hear(&mut self, open: bool, words: &str) {
        if !open || words.is_empty() {
            return;
        }
        // It may have come from a film or from someone else, so a risky step takes a press.
        if self.approval.is_some() && is_yes(words) {
            PRESS_YES.clone_into(&mut self.error);
            return;
        }
        if self.working {
            if !self.steer(words) {
                self.write(words);
            }
        } else if self.busy || !self.pages.is_empty() {
            self.write(words);
        } else {
            self.run(words);
        }
    }

    /// Puts words where typing would put them: after what is already written.
    fn write(&mut self, words: &str) {
        self.line = if self.line.trim().is_empty() {
            words.to_owned()
        } else {
            format!("{} {words}", self.line.trim_end())
        };
    }

    fn looked(&mut self, looked: Result<Shot, String>) {
        match looked {
            Ok(shot) => {
                self.shot = Some(shot);
                // The old mark was a place on the old picture.
                self.aim = None;
                self.error.clear();
            }
            Err(failure) => self.error = message_of(&failure),
        }
        self.looking = false;
        // The mark of a dry-run goes on last: a new picture clears the old one.
        if let Some(spot) = self.aim_after_look.take() {
            self.aim = Some(spot);
        }
    }

    fn ended(&mut self, sent: Result<Option<Ending>, String>) {
        let Some(line) = self.sent.take() else { return };
        match sent {
            Ok(ending) => {
                let note = ending.as_ref().map(ending_note).unwrap_or_default();
                if !note.is_empty() {
                    self.entries.push(Entry::Note {
                        text: note.to_owned(),
                        about: None,
                    });
                }
                // What was written since, for the next goal, stays.
                if self.line.trim() == line {
                    self.line.clear();
                }
                self.error.clear();
            }
            Err(failure) => {
                self.error = message_of(&failure);
                // The goal is put back to be sent again, unless something else was written since.
                if self.line.is_empty() {
                    self.line.clone_from(&line);
                }
            }
        }
        // However it ended, it was paid for.
        let cost = spent_text(self.cost_goal);
        if !cost.is_empty() {
            self.entries
                .push(Entry::Spent(format!("Cost {cost} · {} in total", spent_text(self.cost_total))));
        }
        self.busy = false;
        self.working = false;
        self.asking = false;
        self.waiting = false;
        self.asked = false;
        self.approval = None;
        self.stopping = false;
        self.focus += 1;
        // Dry-run shows where it would have acted, on a new picture.
        if self.mode == Mode::DryRun
            && let Some(spot) = self.last_spot
        {
            self.aim_after_look = Some(spot);
            self.look();
        }
    }

    fn voice_came(&mut self, voice: Result<bool, String>) {
        if !std::mem::take(&mut self.getting) {
            return;
        }
        self.offer = None;
        match voice {
            Ok(true) => self.entries.push(Entry::Note {
                text: VOICE_READY.to_owned(),
                about: None,
            }),
            Ok(false) => {}
            Err(failure) => self.error = message_of(&failure),
        }
    }

    fn opened(&mut self, opening: Opening) {
        match opening {
            Opening::Box => self.focus += 1,
            // The settings stay shut under a goal, as they do in the panel.
            Opening::Settings if !self.busy => self.show_pages(vec![Page::Settings]),
            Opening::Settings => {}
        }
    }

    // What a person does.

    /// The box is written in.
    pub fn type_line(&mut self, line: &str) {
        line.clone_into(&mut self.line);
    }

    /// The box is sent, with Enter or with its button.
    pub fn submit(&mut self) {
        if !self.can_send() {
            return;
        }
        match self.approval {
            Some(id) if is_yes(&self.line) => self.approve(id),
            _ if self.working => {
                let words = self.line.trim().to_owned();
                self.steer(&words);
            }
            _ => {
                let words = self.line.trim().to_owned();
                self.run(&words);
            }
        }
    }

    /// The Yes of the quick answers.
    pub fn press_yes(&mut self) {
        match self.answer() {
            Some(Answer::Approval(id)) => self.approve(id),
            Some(Answer::Question) => {
                self.steer("Yes");
            }
            None => {}
        }
    }

    /// The No of the quick answers.
    pub fn press_no(&mut self) {
        if self.answer().is_some() {
            self.steer("No");
        }
    }

    pub fn press_stop(&mut self) {
        if self.stop_button() == Some(true) {
            self.desktop.stop();
        }
    }

    pub fn look(&mut self) {
        if self.looking {
            return;
        }
        self.looking = true;
        self.desktop.look();
    }

    /// A place of the picture was clicked: a click there is written in the box.
    pub fn pick(&mut self, place: Point) {
        self.line = format!("click {} {}", place.x, place.y);
        self.error.clear();
        self.focus += 1;
    }

    /// Something to try was pressed: it is written in the box, for the person to send or change.
    pub fn suggest(&mut self, words: &str) {
        self.line = words.to_owned();
        self.error.clear();
        self.focus += 1;
    }

    pub fn change_mode(&mut self, next: Mode) {
        if self.busy {
            return;
        }
        match self.desktop.set_mode(next) {
            Ok(()) => {
                self.mode = next;
                // By the time it is dry-run again, the screen is another one.
                self.shot = None;
                self.aim = None;
                self.error.clear();
            }
            Err(failure) => self.error = message_of(&failure),
        }
    }

    /// One press opens the microphone, which then listens until the next press closes it.
    pub fn press_talk(&mut self) {
        if !self.pages.is_empty() || matches!(self.offer, Some(Offer::Fetching(_))) {
            return;
        }
        if self.voice != Voice::Off {
            self.voice = Voice::Off;
            self.desktop.stop_listening();
            return;
        }
        self.voice = Voice::Listening;
        self.levels.clear();
        self.error.clear();
        self.offer = None;
        self.desktop.listen();
    }

    /// The microphone opened, or did not. It may have been closed again by a press in between: then
    /// what opened is closed at once, or it would listen with nobody knowing.
    fn listened(&mut self, listened: Result<bool, String>) {
        if self.voice == Voice::Off {
            if listened == Ok(true) {
                self.desktop.stop_listening();
            }
            return;
        }
        match listened {
            Ok(true) => {}
            Ok(false) => {
                self.voice = Voice::Off;
                self.offer = Some(Offer::Asked);
            }
            Err(failure) => {
                self.voice = Voice::Off;
                self.error = message_of(&failure);
            }
        }
    }

    /// A key, anywhere in the window. Ctrl+Space is the microphone button; a key that is held says so
    /// again and again, and that is one press.
    pub fn key_down(&mut self, press: &KeyPress) {
        if press.code == "Space" && press.ctrl && !press.shift && !press.alt && !press.meta && !press.repeat {
            self.press_talk();
        }
    }

    /// Gets the voice file. The microphone stays closed after it: the person may have turned to something else.
    pub fn get_voice(&mut self) {
        self.offer = Some(Offer::Fetching(0));
        self.error.clear();
        self.getting = true;
        self.desktop.get_voice();
    }

    /// "Not now": nothing is downloaded.
    pub fn leave_voice(&mut self) {
        self.offer = None;
    }

    /// What is on its way still has to come before the download ends, and nobody waits for that.
    pub fn cancel_voice(&mut self) {
        self.getting = false;
        self.offer = None;
        self.desktop.cancel_voice();
    }

    /// The gear: it opens the settings, and shuts them again.
    pub fn press_settings(&mut self) {
        if self.busy {
            return;
        }
        if self.pages.is_empty() {
            self.show_pages(vec![Page::Settings]);
        } else {
            self.show_pages(Vec::new());
        }
    }

    /// The model's name, under the box: its settings open in place of the rest of the window.
    pub fn press_model(&mut self) {
        if !self.busy {
            self.show_pages(vec![Page::Model]);
        }
    }

    /// The model's row in the settings.
    pub fn open_model_from_settings(&mut self) {
        if self.page() == Some(Page::Settings) {
            let mut pages = self.pages.clone();
            pages.push(Page::Model);
            self.show_pages(pages);
        }
    }

    /// Back, from the page in front to the one it was opened from.
    pub fn back(&mut self) {
        let mut pages = self.pages.clone();
        pages.pop();
        self.show_pages(pages);
    }

    /// Saves the model settings. Back where they were opened from once it is saved.
    pub fn save_model(&mut self) {
        let done = self.model_settings_mut().and_then(ModelSettings::save);
        if let Some(done) = done {
            self.leave_model(done);
        }
    }

    pub fn forget_model(&mut self) {
        let done = self.model_settings_mut().and_then(ModelSettings::forget);
        if let Some(done) = done {
            self.leave_model(done);
        }
    }

    /// Opens the folder of the log, or says why it could not.
    pub fn open_logs(&mut self) {
        let opened = self.desktop.open_logs();
        if let Some(settings) = self.settings_mut() {
            settings.log_problem = opened.err().map(|failure| message_of(&failure)).unwrap_or_default();
        }
    }

    /// "Version 0.2.0 is out": the website opens, where the installer is.
    pub fn get_update(&mut self) {
        if let Err(failure) = self.desktop.get_update() {
            self.error = message_of(&failure);
        }
    }

    pub fn minimize(&self) {
        self.desktop.minimize();
    }

    pub fn close(&self) {
        self.desktop.close();
    }

    // How.

    fn run(&mut self, sent: &str) {
        if sent.is_empty() {
            return;
        }
        self.busy = true;
        sent.clone_into(&mut self.goal);
        self.sent = Some(sent.to_owned());
        self.last_spot = None;
        self.cost_goal = Spent::default();
        self.spent = Spent::default();
        self.desktop.send(sent);
    }

    /// Says more to the goal being worked on: what is written in the box, or an answer to what it asked.
    /// False when the goal did not get the words: when it ended in that moment nobody heard them,
    /// and they stay to be sent as the next goal.
    fn steer(&mut self, words: &str) -> bool {
        if words.is_empty() || !self.desktop.steer(words) {
            return false;
        }
        self.entries.push(Entry::Said(words.to_owned()));
        self.asked = false;
        self.approval = None;
        if self.line.trim() == words {
            self.line.clear();
        }
        self.error.clear();
        true
    }

    /// Lets the risky step that waits go ahead, and no other.
    fn approve(&mut self, id: u64) {
        self.approval = None;
        if is_yes(&self.line) {
            self.line.clear();
        }
        self.entries.push(Entry::Said("Yes".to_owned()));
        self.desktop.approve(id);
        self.error.clear();
    }

    fn leave_model(&mut self, done: Done) {
        self.back();
        if !done.changed {
            return;
        }
        // Whatever went wrong before was said about the old setup.
        self.error.clear();
        if self.offer == Some(Offer::Asked) {
            self.offer = None;
        }
        self.model = self.desktop.model().unwrap_or_default();
    }

    /// Shows these pages. A page that comes in front starts again from what is saved, as a new one would.
    fn show_pages(&mut self, pages: Vec<Page>) {
        let before = self.page();
        self.pages = pages;
        let now = self.page();
        if now == before {
            return;
        }
        self.settings = (now == Some(Page::Settings)).then(|| SettingsView {
            shortcut: ShortcutSetting::new(Rc::clone(&self.desktop), self.mac),
            log_problem: String::new(),
        });
        self.model_settings = (now == Some(Page::Model)).then(|| ModelSettings::new(Rc::clone(&self.desktop)));
    }

    /// Back from the model settings, saving nothing.
    pub fn leave_model_settings(&mut self) {
        if self.page() == Some(Page::Model) {
            self.leave_model(Done { changed: false });
        }
    }
}
