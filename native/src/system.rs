//! The real computer behind the panel: this screen, mouse, keyboard and microphone, the files the
//! app keeps, and the model a goal is sent to. Each request is a few lines around a [`Session`] or
//! an [`Agent`]: the work, and its tests, are in `opendive-core`.
//!
//! What takes a while is done on a thread of its own, and what it has to say comes back as a
//! [`Signal`], which the windows take in turn. Nothing here draws or waits for a window.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use opendive_core::log as words;
use opendive_core::{
    Agent, Command, Consent, Ending, Error, Event, Executor, FRAME_WIDTH, Mode, Model, ModelError, Phrases, Said, Session, Sound, Step,
    Stop, Written,
};
use opendive_model::{
    ChatModel, ClaudeModel, CodexModel, Config, OllamaModel, Provider, Settings, SpeechModel, Spent, claude, codex, ollama, update,
};
use opendive_platform::{Listening, SystemControls, SystemLauncher, SystemScreen};
use opendive_whisper::{Whisper, download};

use crate::desktop::{Change, Desktop, Message, Progress, Saved, Shot, Summon};
use crate::hotkeys::{Keys, Pressed};
use crate::input::MainInput;
use crate::log;

/// What the app is known as to the system, and the folder its settings, its key and the voice file
/// are kept under. Versions before this one used it too, so those carry over.
pub const IDENTIFIER: &str = "com.opendive.app";

/// How finely the panel's copy of the picture is kept, from 1 to 100.
const PREVIEW_QUALITY: u8 = 72;

/// How often what the open microphone heard is looked through for something said.
const HEARD_EVERY: Duration = Duration::from_millis(100);

/// A microphone that gave nothing but zeros for this long is not heard at all: no room is that quiet.
const NO_SOUND_FOR: Duration = Duration::from_millis(1500);

/// What the model is called in the panel when it is the usual one of a ChatGPT subscription,
/// which only Codex can name.
const CHATGPT: &str = "ChatGPT";

/// The same for a Claude subscription, whose usual model Claude Code chooses.
const CLAUDE: &str = "Claude";

/// What the panel is told when opendive's own work broke, as a crash does. The crash is in the log.
const BROKE: &str = "Something went wrong in Opendive. Details are in the log.";

/// The same, for a goal.
const GOAL_BROKE: &str = "Something went wrong in Opendive, so the task stopped. Details are in the log.";

/// What writes down something that was said, or says why it could not.
type Writer = Box<dyn FnMut(&Sound) -> Result<String, String> + Send>;

type Computer = Session<SystemScreen, MainInput>;

/// What the windows are told, from whichever thread has something to tell.
#[derive(Debug, Clone, PartialEq)]
pub enum Signal {
    /// For the panel.
    Panel(Message),
    /// For the overlay: where the pointer is going, and later what was done there.
    Step(Step),
    /// A goal waits for an answer: a hidden panel is shown, and its button asks for attention.
    Call,
    /// The next step waits for a yes: the panel comes in front of every window, without the keyboard.
    Raise,
    /// A goal started, or ended.
    Working(bool),
    /// A key held by the app was pressed, anywhere on the computer.
    Key(Pressed),
    /// Something chosen from the tray icon, its menu or the app's menu.
    Choose(Choice),
    /// The panel's own buttons.
    Minimize,
    /// Closing the panel ends the app, and with it whatever it was doing.
    Close,
}

/// What the tray icon, its menu or the app's menu asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The tray icon itself: shows the panel, or hides it.
    Toggle,
    Show,
    Stop,
    Settings,
    /// Opens the website, where the newer version is.
    Update,
    Quit,
}

/// Where signals go. One that is sent after the windows have gone is let go.
#[derive(Clone)]
pub struct Signals(UnboundedSender<Signal>);

impl Signals {
    pub fn new() -> (Self, UnboundedReceiver<Signal>) {
        let (sender, receiver) = unbounded();
        (Self(sender), receiver)
    }

    pub fn send(&self, signal: Signal) {
        let _ = self.0.unbounded_send(signal);
    }

    fn tell(&self, progress: Progress) {
        self.send(Signal::Panel(Message::Progress(progress)));
    }

    fn answer(&self, message: Message) {
        self.send(Signal::Panel(message));
    }
}

/// The folders the app keeps its files in.
#[derive(Debug, Clone)]
pub struct Folders {
    /// The settings, and the total spent.
    pub config: PathBuf,
    /// What belongs to this computer alone: the log, and the voice file, which is large.
    pub local: PathBuf,
}

impl Folders {
    /// The folders of the person signed in. Where the system names none, a folder for passing files
    /// is better than no settings at all.
    pub fn of_this_person() -> Self {
        let named = |folder: Option<PathBuf>| folder.unwrap_or_else(std::env::temp_dir).join(IDENTIFIER);
        Self {
            config: named(dirs::config_dir()),
            local: named(dirs::data_local_dir()),
        }
    }

    pub fn settings(&self) -> PathBuf {
        self.config.join("settings.json")
    }

    fn spent(&self) -> PathBuf {
        self.config.join("spent.json")
    }

    pub fn logs(&self) -> PathBuf {
        self.local.join("logs")
    }

    fn voice(&self) -> PathBuf {
        self.local.join(download::NAME)
    }
}

/// What every thread of the app shares: the one session on this computer, and what a goal is told
/// from outside it.
struct Desk {
    session: Mutex<Computer>,
    /// Stops the goal being worked on. It is apart from the session, which a run keeps locked.
    stop: Stop,
    /// What is said to the goal being worked on. Apart from the session for the same reason.
    said: Said,
    /// The yes to a risky step of it.
    consent: Consent,
    /// Whether a goal is being worked on.
    working: AtomicBool,
    /// Whether the microphone is open. Setting it to false closes the microphone. The rest of the
    /// time there is none.
    listening: Mutex<Option<Arc<AtomicBool>>>,
    /// Setting it to true ends the download of the voice file. Nothing when there was none.
    fetching: Mutex<Option<Arc<AtomicBool>>>,
    /// Held while the total spent is added to: a goal and the microphone may both have cost
    /// something in the same moment.
    counting: Arc<Mutex<()>>,
    folders: Folders,
    signals: Signals,
}

/// A lock that a thread which panicked left behind is still good: it left nothing half-done.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// This computer, as the panel sees it.
pub struct SystemDesktop {
    desk: Arc<Desk>,
    keys: Keys,
    /// The languages of the computer: what is said is most likely in one of them.
    languages: Vec<String>,
}

impl SystemDesktop {
    /// The app starts in drive. Dry-run is there to be picked. The keys are taken here, so this is
    /// made on the thread that draws the windows.
    pub fn new(folders: Folders, signals: Signals) -> Self {
        let executor = Executor::new(MainInput)
            .with_controls(SystemControls::default())
            .with_launcher(SystemLauncher);
        let mut session = Session::new(SystemScreen, executor);
        session.set_mode(Mode::Drive);
        let keys = Keys::start(folders.settings(), {
            let signals = signals.clone();
            move |pressed| signals.send(Signal::Key(pressed))
        });
        Self {
            desk: Arc::new(Desk {
                session: Mutex::new(session),
                stop: Stop::default(),
                said: Said::default(),
                consent: Consent::default(),
                working: AtomicBool::default(),
                listening: Mutex::default(),
                fetching: Mutex::default(),
                counting: Arc::default(),
                folders,
                signals,
            }),
            keys,
            languages: sys_locale::get_locales().collect(),
        }
    }

    /// Whether a goal is being worked on.
    pub fn working(&self) -> bool {
        self.desk.working.load(Ordering::Relaxed)
    }

    /// What the Stop button, the Esc key and the tray's Stop all do.
    pub fn ask_to_stop(&self) {
        self.desk.stop.ask();
        self.desk.signals.tell(Progress::Stopping);
    }

    /// What was sent has ended, however it ended: Esc goes back to whatever program is in front.
    pub fn ended(&self) {
        self.keys.give_back_esc();
    }

    /// Runs `work` on a thread of its own, with the desk.
    /// Does `work` on a thread of its own and gives the panel what it answers. Work that breaks
    /// answers too, with `broke`, so the panel is never left waiting for an answer that will not come.
    /// The crash itself is in the log, written by its hook.
    fn on_a_thread(&self, work: impl FnOnce(&Desk) -> Message + Send + 'static, broke: impl FnOnce(String) -> Message + Send + 'static) {
        let desk = self.desk.clone();
        thread::spawn(move || {
            let answer = catch_unwind(AssertUnwindSafe(|| work(&desk))).unwrap_or_else(|_| broke(BROKE.to_owned()));
            desk.signals.answer(answer);
        });
    }

    /// As [`Self::on_a_thread`], for a goal, which says it broke in its own words.
    fn goal_on_a_thread(&self, work: impl FnOnce(&Desk) -> Message + Send + 'static) {
        let desk = self.desk.clone();
        thread::spawn(move || {
            let answer = catch_unwind(AssertUnwindSafe(|| work(&desk))).unwrap_or_else(|_| Message::Sent(Err(GOAL_BROKE.to_owned())));
            desk.signals.answer(answer);
        });
    }
}

impl Desktop for SystemDesktop {
    fn mode(&self) -> Mode {
        locked(&self.desk.session).mode()
    }

    fn set_mode(&self, mode: Mode) -> Result<(), String> {
        locked(&self.desk.session).set_mode(mode);
        Ok(())
    }

    fn model(&self) -> Result<String, String> {
        match self.desk.saved() {
            Some(settings) if settings.provider == Provider::ChatGpt => Ok(settings.model.unwrap_or_else(|| CHATGPT.to_owned())),
            Some(settings) if settings.provider == Provider::Claude => Ok(settings.model.unwrap_or_else(|| CLAUDE.to_owned())),
            Some(settings) if settings.provider == Provider::Ollama => Ok(settings.model.unwrap_or_default()),
            saved => config(saved.as_ref()).map(|config| config.model),
        }
    }

    fn settings(&self) -> Option<Saved> {
        let settings = self.desk.saved()?;
        Some(Saved {
            provider: settings.provider,
            model: settings.model.clone().unwrap_or_default(),
            key_end: settings.key_end().to_owned(),
            address: settings.address.clone().unwrap_or_default(),
        })
    }

    fn save_settings(&self, change: Change) -> Result<(), String> {
        let file = self.desk.folders.settings();
        Settings::changed(
            Settings::read(&file).as_ref(),
            change.provider,
            &change.key,
            &change.model,
            &change.address,
        )?
        .save(&file)
        .map_err(|error| format!("The settings could not be saved: {error}"))
    }

    fn forget_settings(&self) -> Result<(), String> {
        Settings::forget(&self.desk.folders.settings()).map_err(|error| format!("The settings could not be deleted: {error}"))
    }

    /// Codex is started to be asked, which takes a moment.
    fn ask_codex(&self) {
        self.on_a_thread(|_| Message::Codex(codex::state()), |_| Message::Codex(codex::State::Missing));
    }

    /// Claude Code is started to be asked, which takes a moment.
    fn ask_claude(&self) {
        self.on_a_thread(|_| Message::Claude(claude::state()), |_| Message::Claude(claude::State::Missing));
    }

    fn ask_ollama(&self) {
        self.on_a_thread(|_| Message::Ollama(ollama::state()), |_| Message::Ollama(ollama::State::Missing));
    }

    fn shortcut(&self) -> Result<Summon, String> {
        Ok(self.keys.now())
    }

    fn set_shortcut(&self, keys: Option<&str>) -> Result<Summon, String> {
        self.keys.change(keys)
    }

    fn spent(&self) -> Spent {
        Spent::read(&self.desk.folders.spent())
    }

    /// It is only said: nothing is downloaded. A copy from the Microsoft Store does not ask: the Store
    /// updates it, and the website's installer is not for it.
    fn ask_update(&self) {
        if opendive_platform::from_store() {
            return;
        }
        self.on_a_thread(
            |_| Message::Newer(update::newer_than(env!("CARGO_PKG_VERSION"))),
            |_| Message::Newer(None),
        );
    }

    fn get_update(&self) -> Result<(), String> {
        open::that_detached(update::DOWNLOADS).map_err(|error| format!("The browser could not be opened: {error}"))
    }

    fn look(&self) {
        self.on_a_thread(|desk| Message::Looked(desk.look()), |broke| Message::Looked(Err(broke)));
    }

    fn send(&self, line: &str) {
        // Esc stops the run from anywhere, for as long as the run lasts. The keys are the system's to
        // lend, and only to this thread.
        let esc = self.keys.hold_esc();
        let line = line.to_owned();
        self.goal_on_a_thread(move |desk| Message::Sent(desk.send(&line, esc)));
    }

    /// False when no goal is worked on, as when it ended in that moment: the words went nowhere.
    fn steer(&self, line: &str) -> bool {
        self.desk.said.say(line.trim())
    }

    fn approve(&self, id: u64) {
        self.desk.consent.give(id);
    }

    fn stop(&self) {
        self.ask_to_stop();
    }

    /// Each thing said is written down as soon as the person pauses, and told to the panel: nothing
    /// is pressed. Only what was said goes to the model's provider, never the quiet between, and none
    /// of it is kept. Where the connection has no speech it goes nowhere: it is written down on this
    /// computer.
    fn listen(&self) {
        let languages = self.languages.clone();
        self.on_a_thread(
            move |desk| Message::Listened(desk.listen(&languages)),
            |broke| Message::Listened(Err(broke)),
        );
    }

    fn get_voice(&self) {
        let cancelled = Arc::new(AtomicBool::new(false));
        if let Some(old) = locked(&self.desk.fetching).replace(cancelled.clone()) {
            old.store(true, Ordering::Relaxed);
        }
        self.on_a_thread(
            move |desk| Message::Voice(desk.get_voice(&cancelled)),
            |broke| Message::Voice(Err(broke)),
        );
    }

    /// Nothing of what came is kept.
    fn cancel_voice(&self) {
        if let Some(cancelled) = locked(&self.desk.fetching).take() {
            cancelled.store(true, Ordering::Relaxed);
        }
    }

    /// What was being said in that moment is left.
    fn stop_listening(&self) {
        if let Some(open) = locked(&self.desk.listening).take() {
            open.store(false, Ordering::Relaxed);
        }
    }

    fn open_logs(&self) -> Result<(), String> {
        open::that_detached(self.desk.folders.logs()).map_err(|error| format!("The folder could not be opened: {error}"))
    }

    fn minimize(&self) {
        self.desk.signals.send(Signal::Minimize);
    }

    fn close(&self) {
        self.desk.signals.send(Signal::Close);
    }
}

impl Desk {
    fn session(&self) -> MutexGuard<'_, Computer> {
        locked(&self.session)
    }

    fn saved(&self) -> Option<Settings> {
        Settings::read(&self.folders.settings())
    }

    fn look(&self) -> Result<Shot, String> {
        let started = Instant::now();
        let frame = self
            .session()
            .look(FRAME_WIDTH)
            .map_err(|error| failed("looking at the screen", &error))?;
        let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let jpeg = frame.jpeg(PREVIEW_QUALITY).map_err(|error| error.to_string())?;
        Ok(Shot {
            frame: frame.size(),
            display: frame.display(),
            preview: jpeg.into(),
            took_ms,
        })
    }

    /// A line that is a command is carried out as it is; anything else is a goal, which the model
    /// works on until it ends. The answer is how a goal ended, or nothing for a single command.
    fn send(&self, line: &str, esc: bool) -> Result<Option<Ending>, String> {
        let line = line.trim();
        let mut session = self.session();
        // Why an `open` opened nothing.
        let mut unopened = None;
        match Written::read(line) {
            Written::Command(_) => {
                // The overlay shows where the pointer is going before anything moves.
                let mut aim = session.plan(line);
                // A place is one of a picture of the screen, and none was taken yet.
                if aim == Err(Error::NoFrame) {
                    aim = session.look(FRAME_WIDTH).and_then(|_| session.plan(line));
                }
                let aim = aim.map_err(|error| failed("a command by hand", &error))?;
                self.show(&aim);
                match session.act(line) {
                    Ok(step) => {
                        log::write(&format!("by hand: {}", words::step(&step)));
                        self.took(&step);
                        return Ok(None);
                    }
                    // `open the report and print it` is a goal: nothing is installed by that name.
                    Err(Error::Open(error)) => unopened = Some(error.to_string()),
                    Err(error) => return Err(failed("a command by hand", &error)),
                }
            }
            // A slip of the hand is answered here: no picture of the screen is sent anywhere for it.
            Written::Mistyped(error) => return Err(error.to_string()),
            Written::Goal => {}
        }

        let saved = self.saved();
        let provider = saved.as_ref().map(|settings| settings.provider);
        let mut name = saved.as_ref().and_then(|settings| settings.model.clone());
        let model: Box<dyn Model> = match saved {
            // Nothing is counted as spent: a subscription has no price for one answer, and a model on
            // this computer has none at all.
            Some(settings) if settings.provider == Provider::ChatGpt => {
                Box::new(CodexModel::installed(settings.model).with_stop(self.stop.clone()))
            }
            Some(settings) if settings.provider == Provider::Claude => {
                Box::new(ClaudeModel::installed(settings.model).with_stop(self.stop.clone()))
            }
            Some(settings) if settings.provider == Provider::Ollama => Box::new(OllamaModel::installed(settings.model.unwrap_or_default())),
            saved => {
                let config = config(saved.as_ref()).map_err(|missing| {
                    log::write(&format!("no goal was started: {}", words::reason(&missing)));
                    unopened.unwrap_or(missing)
                })?;
                name = Some(config.model.clone());
                let counter = self.counter();
                Box::new(ChatModel::over_http(config).with_spent(move |spent| counter.count(spent)))
            }
        };
        log::write(&format!(
            "goal \"{}\", {:?}, through {}, model {}",
            words::goal(line),
            session.mode(),
            provider.map_or("the .env file".to_owned(), |provider| format!("{provider:?}")),
            name.as_deref().unwrap_or("the default"),
        ));
        let _working = Working::start(self);
        let mut agent = Agent::new(model)
            .with_stop(self.stop.clone())
            .with_said(self.said.clone())
            .with_consent(self.consent.clone());
        let mut last = Instant::now();
        let on = |event: Event<'_>| {
            let after = std::mem::replace(&mut last, Instant::now()).elapsed();
            if let Some(line) = log::event(&event, after) {
                log::write(&line);
            }
            match event {
                Event::Asking { turn } => self.signals.tell(Progress::Asking { turn, esc }),
                Event::Aim(step) => self.show(step),
                Event::Step(step) => {
                    self.took(step);
                    if step.performed && matches!(step.command, Command::Ask { .. }) {
                        self.signals.send(Signal::Call);
                    }
                }
                Event::Problem { line, error } => self.signals.tell(Progress::Problem {
                    line: line.to_owned(),
                    message: error.to_string(),
                }),
                Event::Waiting => self.signals.tell(Progress::Waiting),
                Event::Approval { question, danger } => {
                    self.signals.tell(Progress::Approval {
                        id: question,
                        question: danger.question.clone(),
                    });
                    // Nothing goes on without an answer, so the question is put where it is seen.
                    self.signals.send(Signal::Raise);
                    self.signals.send(Signal::Call);
                }
                Event::Replied | Event::Answered { .. } => {}
            }
        };
        // Without this the panel would never hear how a run ended that broke.
        let ending = catch_unwind(AssertUnwindSafe(|| agent.run(&mut session, line, on))).map_err(|_| GOAL_BROKE.to_owned())?;
        log::write(&log::ending(&ending));
        ending.map(Some).map_err(|error| error.to_string())
    }

    /// Opens the microphone, which stays open until it is closed. It is refused when what it hears
    /// could not be written down, so nobody speaks for nothing. False when all that is missing is the
    /// voice file.
    fn listen(&self, languages: &[String]) -> Result<bool, String> {
        let Some(mut write) = self.writer(languages)? else {
            return Ok(false);
        };
        let listening = Listening::start().map_err(|error| {
            let error = error.to_string();
            log::write(&format!("the microphone failed: {}", words::reason(&error)));
            error
        })?;
        let open = Arc::new(AtomicBool::new(true));
        // One that was left open is closed by being replaced.
        if let Some(old) = locked(&self.listening).replace(open.clone()) {
            old.store(false, Ordering::Relaxed);
        }
        let signals = self.signals.clone();
        // The microphone is read by a thread of its own, and closed when that thread ends.
        thread::spawn(move || {
            let mut phrases = Phrases::default();
            let started = Instant::now();
            let mut sounded = false;
            while open.load(Ordering::Relaxed) {
                thread::sleep(HEARD_EVERY);
                let sound = listening.take();
                sounded |= sound.samples().iter().any(|&sample| sample != 0);
                if !sounded && started.elapsed() >= NO_SOUND_FOR {
                    log::write("the microphone gave no sound");
                    signals.tell(Progress::NoSound);
                    break;
                }
                signals.tell(Progress::Level(levels(&sound)));
                for phrase in phrases.hear(&sound) {
                    signals.tell(Progress::Writing);
                    match write(&phrase) {
                        Ok(words) => signals.tell(Progress::Heard(words)),
                        Err(message) => signals.tell(Progress::Unheard(message)),
                    }
                }
            }
        });
        Ok(true)
    }

    /// What writes down what is said: the provider's speech model or, where there is none, the one on
    /// this computer. A key lying elsewhere is not used for it without being asked. Nothing when the
    /// one on this computer is needed and has not been downloaded.
    fn writer(&self, languages: &[String]) -> Result<Option<Writer>, String> {
        let saved = self.saved();
        if let Some(Provider::ChatGpt | Provider::Claude | Provider::Ollama) = saved.as_ref().map(|settings| settings.provider) {
            return Ok(self.own_writer(languages));
        }
        let unheard = |error: ModelError| failed("writing down speech", &error.into());
        let model = SpeechModel::over_http(config(saved.as_ref())?).and_then(|model| model.check().map(|()| model));
        match model {
            Ok(model) => {
                let counter = self.counter();
                let model = model.with_spent(move |spent| counter.count(spent));
                Ok(Some(Box::new(move |sound| model.words(sound).map_err(unheard))))
            }
            // A server of the person's own that has no speech, or none that was named.
            Err(ModelError::NoVoice(_) | ModelError::NotSetUp(_)) => Ok(self.own_writer(languages)),
            Err(error) => Err(unheard(error)),
        }
    }

    /// The speech model on this computer. Nothing when it has not been downloaded: a file that
    /// cannot be read is as good as none, and downloading it again mends it.
    fn own_writer(&self, languages: &[String]) -> Option<Writer> {
        let mut whisper = Whisper::open(&self.folders.voice(), languages).ok()?;
        Some(Box::new(move |sound| {
            whisper.words(sound).map_err(|error| {
                let error = error.to_string();
                log::write(&format!("writing down speech failed: {}", words::reason(&error)));
                error
            })
        }))
    }

    /// Downloads the voice file. False when it was cancelled.
    fn get_voice(&self, cancelled: &AtomicBool) -> Result<bool, String> {
        download::download(&download::Web::default(), &self.folders.voice(), cancelled, |came| {
            // What is still on its way after a cancel is not for the panel.
            if !cancelled.load(Ordering::Relaxed) {
                self.signals.tell(Progress::Fetching(came * 100 / download::LENGTH));
            }
        })
        .map_err(|error| {
            let error = error.to_string();
            log::write(&format!("the voice download failed: {}", words::reason(&error)));
            error
        })
    }

    /// What counts what answers cost, from the thread the answer came on.
    fn counter(&self) -> Counter {
        Counter {
            file: self.folders.spent(),
            signals: self.signals.clone(),
            counting: self.counting.clone(),
        }
    }

    /// A step that was carried out, or in dry-run only shown.
    fn took(&self, step: &Step) {
        if step.performed {
            self.show(step);
        }
        self.signals.tell(Progress::Step(step.clone()));
    }

    /// A step is carried out whether or not the overlay could draw it.
    fn show(&self, step: &Step) {
        self.signals.send(Signal::Step(step.clone()));
    }
}

/// Adds what an answer cost to the total, and tells the panel both.
struct Counter {
    file: PathBuf,
    signals: Signals,
    counting: Arc<Mutex<()>>,
}

impl Counter {
    fn count(&self, spent: Spent) {
        let _counting = locked(&self.counting);
        let mut total = Spent::read(&self.file);
        total += spent;
        // A total that cannot be kept must not end the goal it was spent on.
        let _ = total.save(&self.file);
        self.signals.tell(Progress::Spent { spent, total });
    }
}

/// A goal being worked on, for as long as this lives, however the goal ends.
struct Working<'a>(&'a Desk);

impl<'a> Working<'a> {
    fn start(desk: &'a Desk) -> Self {
        desk.working.store(true, Ordering::Relaxed);
        desk.signals.send(Signal::Working(true));
        Self(desk)
    }
}

impl Drop for Working<'_> {
    fn drop(&mut self) {
        self.0.working.store(false, Ordering::Relaxed);
        self.0.signals.send(Signal::Working(false));
    }
}

/// The setup for a server that takes the chat API: what was saved in the app or, with nothing saved,
/// the environment, which a `.env` file fills.
fn config(saved: Option<&Settings>) -> Result<Config, String> {
    let config = match saved {
        Some(settings) => Config::from_settings(settings),
        None => Config::from_process(),
    }
    .map_err(|error| error.to_string())?;
    log::hide(config.key().unwrap_or_default());
    Ok(config)
}

/// Writes down why something other than a goal failed, and words it for the person.
fn failed(what: &str, error: &Error) -> String {
    log::write(&format!("{what} failed: {}", words::error(error)));
    error.to_string()
}

/// Starts the log in its folder, with what it takes to read it.
pub fn start_log(folders: &Folders) {
    log::start(
        &folders.logs(),
        &format!("opendive {} on {}", env!("CARGO_PKG_VERSION"), opendive_platform::system()),
    );
}

/// How loud each twentieth of a second of `sound` was, from 0 to 1, as the ear hears it: from about
/// a whisper across the room to a voice close by.
fn levels(sound: &Sound) -> Vec<f32> {
    let piece = (sound.rate() as usize / 20).max(1);
    sound
        .samples()
        .chunks(piece)
        .map(|piece| {
            let power = piece.iter().map(|&sample| (f32::from(sample) / 32768.).powi(2)).sum::<f32>() / piece.len() as f32;
            let decibels = 10. * power.max(1e-10).log10();
            ((decibels + 55.) / 45.).clamp(0., 1.)
        })
        .collect()
}
