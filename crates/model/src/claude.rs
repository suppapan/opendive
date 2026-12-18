//! A Claude subscription, asked through the person's own Claude Code: the program of Anthropic's
//! that they installed and signed in to. No key is used, and nothing is charged to one. This is
//! the way T3 Code reaches a Claude plan too.
//!
//! Each turn starts `claude -p`, which takes one JSON message a line and answers the same way, and
//! ends it once it has answered. It signs in by itself: opendive asks it what kind of account it
//! has, and never sees or reads what it signs in with.
//!
//! Claude Code is made to carry out work of its own on a computer. Here it may only answer: every
//! tool, MCP server, setting file, skill and command is turned off ([`LOCKED`]), and if it starts
//! on anything but an answer all the same, the turn is ended. The answer is command lines, as from
//! any other model, and opendive alone carries them out.
//!
//! The running program is the [`Wire`] trait, as for Codex, so tests never need Claude Code.

mod process;

use std::time::{Duration, Instant};

use opendive_core::prompt::{instructions, question};
use opendive_core::{Ask, Model, ModelError, Scale, Stop};
use serde::Serialize;
use serde_json::{Value, json};

pub use process::{Process, find, find_in, status};

use crate::chat::picture;
pub use crate::codex::{Offered, Wire};

/// The longest one turn may take, starting Claude Code included.
const TURN_TIMEOUT: Duration = Duration::from_secs(120);

/// How often a wait for Claude Code looks whether the run was asked to stop.
const GLANCE: Duration = Duration::from_millis(100);

/// What Claude may write in a turn: its thinking, and its answer. Anything else is acting.
const ALLOWED: [&str; 3] = ["text", "thinking", "redacted_thinking"];

/// What to do when Claude Code is not there.
const INSTALL: &str = "Claude Code was not found. Install it, run claude auth login, then try again.";

/// What to do when Claude Code has no Claude account.
const SIGN_IN: &str = "Run claude auth login in a terminal and sign in with your Claude account.";

/// Said in place of Claude Code's own instructions, which are for writing code. Opendive's own come
/// in the message, so that nothing long has to be written on a command line.
const SYSTEM: &str = "You look at a screenshot and answer with the commands asked for in the message, and nothing else.";

/// How Claude Code is started for a turn, over the person's own settings: everything it could act
/// with, or that would put the words of something else before the model, is off.
pub const LOCKED: &[&str] = &[
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    // No tool at all: no shell, no files, no web, no agents.
    "--tools",
    "",
    // Only the MCP servers named here, and none are.
    "--strict-mcp-config",
    // None of the person's settings files: their hooks, plugins and permissions stay out.
    "--setting-sources",
    "",
    "--disable-slash-commands",
    // Nothing is kept: every turn says all there is to say.
    "--no-session-persistence",
    // The next commands are a small step, and the person is waiting for them.
    "--effort",
    "low",
];

/// The models offered by name. Claude Code follows each name to the newest model of that kind, so
/// none goes out of date. The first is Claude Code's own choice for the plan, saved as nothing.
const MODELS: [(&str, &str); 4] = [
    ("", "Claude Code's default (most commonly used)"),
    ("opus", "Opus"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
];

/// Whether goals can be sent through Claude Code, for the settings to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum State {
    /// Claude Code is not on this computer, or not where programs usually are.
    Missing,
    SignedOut,
    /// Claude Code is signed in with something that is paid for by use, such as an API key, or
    /// through another cloud.
    OtherAccount,
    /// Signed in with a Claude account. The first model is the usual one.
    Ready {
        models: Vec<Offered>,
    },
    Failed {
        message: String,
    },
}

/// Looks for Claude Code on this computer and asks it who is signed in. Nothing is sent to a model.
pub fn state() -> State {
    match find() {
        None => State::Missing,
        Some(file) => state_of(status(&file)),
    }
}

/// The same, from what `claude auth status --json` answered, or why it could not be asked.
pub fn state_of(status: Result<Value, String>) -> State {
    let status = match status {
        Ok(status) => status,
        Err(message) => return State::Failed { message },
    };
    if status["loggedIn"] != true {
        return State::SignedOut;
    }
    if status["authMethod"] == "claude.ai" && status["apiProvider"].as_str().is_none_or(|provider| provider == "firstParty") {
        State::Ready { models: offered() }
    } else {
        State::OtherAccount
    }
}

/// The models offered, the usual one first.
pub fn offered() -> Vec<Offered> {
    MODELS
        .iter()
        .map(|(value, label)| Offered {
            value: (*value).to_owned(),
            label: (*label).to_owned(),
        })
        .collect()
}

/// Starts a Claude Code for one turn, asking for this model or, with nothing, the plan's usual one.
type Start<W> = Box<dyn FnMut(Option<&str>) -> Result<W, ModelError> + Send>;

pub struct ClaudeModel<W = Process> {
    /// The model to ask for. Nothing means Claude Code's own choice.
    model: Option<String>,
    start: Start<W>,
    stop: Stop,
}

impl ClaudeModel<Process> {
    /// The Claude Code installed on this computer. Each turn starts it, and ends it once answered.
    pub fn installed(model: Option<String>) -> Self {
        Self::new(model, |model| {
            let file = find().ok_or_else(|| ModelError::NotSetUp(INSTALL.into()))?;
            Process::start(&file, model).map_err(ModelError::Claude)
        })
    }
}

impl<W: Wire> ClaudeModel<W> {
    pub fn new(model: Option<String>, start: impl FnMut(Option<&str>) -> Result<W, ModelError> + Send + 'static) -> Self {
        Self {
            model: model.filter(|model| !model.trim().is_empty()),
            start: Box::new(start),
            stop: Stop::default(),
        }
    }

    /// Ends a turn that is being answered as soon as `stop` is asked.
    pub fn with_stop(mut self, stop: Stop) -> Self {
        self.stop = stop;
        self
    }
}

impl<W: Wire> Model for ClaudeModel<W> {
    /// One turn, in a Claude Code of its own, with everything the model needs in it. It ends with
    /// the turn, whatever came of it.
    fn next(&mut self, ask: &Ask<'_>) -> Result<String, ModelError> {
        let picture = picture(ask.picture)?;
        let mut wire = (self.start)(self.model.as_deref())?;
        let message = json!({
            "type": "user",
            "message": {
                "role": "user",
                "content": [
                    { "type": "text", "text": instructions(ask.picture.size(), Scale::Pixels) },
                    { "type": "text", "text": question(ask.goal, ask.controls, ask.past) },
                    { "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": picture } },
                ],
            },
        });
        wire.send(&message).map_err(ModelError::Claude)?;
        reply(&mut wire, &self.stop)
    }
}

/// Waits for the turn to end. The reply is what Claude Code gives as its result.
fn reply<W: Wire>(wire: &mut W, stop: &Stop) -> Result<String, ModelError> {
    let until = Instant::now() + TURN_TIMEOUT;
    loop {
        if stop.asked() {
            return Err(ModelError::Stopped);
        }
        if Instant::now() >= until {
            return Err(ModelError::Claude("it took too long.".into()));
        }
        let Some(message) = wire.receive(GLANCE).map_err(ModelError::Claude)? else {
            continue;
        };
        match message["type"].as_str().unwrap_or_default() {
            "system" if message["subtype"] == "init" => started(&message)?,
            "assistant" => {
                let content = message.pointer("/message/content").and_then(Value::as_array);
                for block in content.into_iter().flatten() {
                    let kind = block["type"].as_str().unwrap_or("unknown");
                    if !ALLOWED.contains(&kind) {
                        return Err(not_allowed(kind));
                    }
                }
            }
            // It asks only when it would act, and it is given nothing to act with.
            "control_request" => return Err(not_allowed("a request")),
            "result" => return result(&message),
            _ => {}
        }
    }
}

/// What Claude Code said of itself as it started: it must have nothing to act with, and be paid
/// for by the plan.
fn started(init: &Value) -> Result<(), ModelError> {
    let none = |what: &str| init[what].as_array().is_none_or(Vec::is_empty);
    if !none("tools") {
        return Err(not_allowed("tools"));
    }
    if !none("mcp_servers") {
        return Err(not_allowed("MCP server"));
    }
    match init["apiKeySource"].as_str() {
        None | Some("none") => Ok(()),
        Some(_) => Err(ModelError::NotSetUp(format!(
            "Claude Code is using an API key, which is billed by use. {SIGN_IN}"
        ))),
    }
}

/// How the turn ended.
fn result(message: &Value) -> Result<String, ModelError> {
    let text = message["result"].as_str().unwrap_or_default();
    if message["is_error"] == true || message["subtype"] != "success" {
        let errors = message["errors"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let said = Some(text.trim()).filter(|text| !text.is_empty()).map(str::to_owned);
        let reason = said.or_else(|| errors.map(str::to_owned).reduce(|all, each| format!("{all} {each}")));
        return Err(ModelError::Claude(
            reason.unwrap_or_else(|| "it stopped without an answer and gave no reason.".into()),
        ));
    }
    if text.trim().is_empty() {
        return Err(ModelError::Unreadable("the answer was empty".into()));
    }
    Ok(text.to_owned())
}

fn not_allowed(kind: &str) -> ModelError {
    ModelError::Claude(format!("it tried to do something other than answer ({kind}), so it was stopped."))
}
