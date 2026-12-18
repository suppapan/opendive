//! What is written down of a run, for a person to look up later or to send along with a report.
//!
//! Nothing private goes in: no text that was typed, no words of a model, no name of a control or a
//! window, and nothing that looks like a key. Each thing is worded here, and not with the message the
//! person is shown, because such a message may quote any of those.

use crate::command::{Command, Key, ParseError};
use crate::error::Error;
use crate::executor::Step;
use crate::gate::Risk;
use crate::launch::OpenError;
use crate::model::ModelError;

/// How much of a goal is kept: enough to know which one it was.
const GOAL: usize = 80;

/// How much of what a server or the system said is kept.
const REASON: usize = 300;

/// The fewest letters and digits in a row that are taken for a key. The parts of a model's name are
/// shorter.
const KEY: usize = 16;

/// A goal, cut short, with anything that looks like a secret left out.
pub fn goal(goal: &str) -> String {
    let mut secret = false;
    let words = goal.split_whitespace().map(|word| {
        let plain = word.trim_matches(|ch: char| !ch.is_alphanumeric()).to_lowercase();
        let names_one = matches!(plain.as_str(), "password" | "passcode" | "passphrase" | "pin" | "code" | "key");
        // `password: hunter2`, `the password is hunter2`.
        let joins = matches!(plain.as_str(), "" | "is" | "to" | "as" | "with");
        let hidden = secret && !names_one && !joins;
        secret = names_one || (secret && joins);
        if hidden { "[hidden]" } else { word }
    });
    cut(&clean(&words.collect::<Vec<_>>().join(" ")), GOAL)
}

/// A step that was carried out, or only shown.
pub fn step(step: &Step) -> String {
    let at = step.at.map(|at| format!(" at {}, {}", at.x, at.y)).unwrap_or_default();
    // `button "Save"`: what it is, and not what it is called.
    let on = step
        .control
        .as_deref()
        .and_then(|control| control.split_whitespace().next())
        .map(|role| format!(" on a {role}"))
        .unwrap_or_default();
    let did = command(&step.command, step.opens.as_deref());
    let shown = if step.performed { "" } else { " (only shown)" };
    format!("{did}{on}{at}{shown}")
}

fn command(command: &Command, opens: Option<&str>) -> String {
    match command {
        Command::Move { .. } => "move".to_owned(),
        Command::Click { button, count, .. } => format!("click {button:?} x{count}").to_lowercase(),
        Command::Drag { .. } => "drag".to_owned(),
        Command::Scroll { dx, dy, .. } => format!("scroll {dx} {dy}"),
        Command::Type { text } => format!("type {} characters", text.chars().count()),
        Command::Key { keys } => format!("key {}", pressed(keys)),
        Command::Wait { ms } => format!("wait {ms} ms"),
        Command::Open { .. } => format!("open {}", opens.map_or("something".to_owned(), opened)),
        Command::Ask { question } => format!("ask, {} characters", question.chars().count()),
        Command::Done { summary } => format!("done, {} characters", summary.chars().count()),
    }
}

/// Keys pressed one at a time can spell what is private, so a character by itself is not named.
fn pressed(keys: &[Key]) -> String {
    let spells = !keys.iter().any(|key| matches!(key, Key::Ctrl | Key::Win | Key::Alt));
    let names = keys.iter().map(|key| match key {
        Key::Char(_) if spells => "(a character)".to_owned(),
        key => key.to_string(),
    });
    names.collect::<Vec<_>>().join("+")
}

/// An app by its name, and an address without what comes after its site.
fn opened(thing: &str) -> String {
    if thing.starts_with("mailto:") {
        return "a mail address".to_owned();
    }
    clean(thing)
}

/// What a step that is asked about may do.
pub fn risk(risk: Risk) -> &'static str {
    match risk {
        Risk::Send => "send",
        Risk::Delete => "delete",
        Risk::Pay => "pay",
        Risk::SignIn => "sign in",
        Risk::Run => "install or run",
        Risk::Close => "close",
    }
}

/// Why something could not be done: what really went wrong, without what it quotes.
pub fn error(error: &Error) -> String {
    match error {
        Error::Parse(ParseError::Empty) => "the line was empty".to_owned(),
        Error::Parse(ParseError::Unknown(_)) => "the line was not a command".to_owned(),
        Error::Parse(ParseError::Usage(usage)) => format!("the line was not written as: {usage}"),
        Error::Stale(_) => "the control was not as it was listed".to_owned(),
        Error::Open(OpenError::NotFound(_)) => "nothing by that name is installed".to_owned(),
        Error::Open(OpenError::Several { apps, .. }) => format!("{} apps have that name", apps.len()),
        Error::Open(OpenError::Failed { why, .. }) => format!("it could not be opened: {}", reason(why)),
        Error::Model(error) => model(error),
        Error::Open(OpenError::Scheme | OpenError::NotAName)
        | Error::OutsideFrame(_)
        | Error::NoFrame
        | Error::NotListed(_)
        | Error::Changed
        | Error::Desktop(_) => reason(&error.to_string()),
    }
}

/// The same for a model. What it wrote is left out, and what its server said is kept.
pub fn model(error: &ModelError) -> String {
    let size = |text: &str| text.chars().count();
    match error {
        ModelError::Unreadable(text) => format!("the model's answer could not be read ({} characters)", size(text)),
        ModelError::NotCommands(text) => format!("the model did not answer with commands ({} characters)", size(text)),
        ModelError::NotSetUp(_)
        | ModelError::Unreachable(_)
        | ModelError::Refused { .. }
        | ModelError::Sightless(_)
        | ModelError::Blank
        | ModelError::NoVoice(_)
        | ModelError::Codex(_)
        | ModelError::Claude(_)
        | ModelError::Stopped => reason(&error.to_string()),
    }
}

/// What a server or the system said, cut short and without secrets.
pub fn reason(text: &str) -> String {
    cut(&clean(text), REASON)
}

/// The text on one line, with keys, mail addresses and all but the site of a web address left out.
/// Everything that is written down goes through this, whatever it is.
pub fn clean(text: &str) -> String {
    let mut bearer = false;
    let words = text.split_whitespace().map(|word| {
        let after_bearer = std::mem::replace(&mut bearer, word.trim_end_matches(':').eq_ignore_ascii_case("bearer"));
        if after_bearer {
            "[hidden]".to_owned()
        } else if let Some(at) = word.find("https://").or_else(|| word.find("http://")) {
            let (before, address) = word.split_at(at);
            let (scheme, rest) = address.split_once("://").unwrap_or_default();
            let site = rest.split(['/', '?', '#']).next().unwrap_or_default();
            // `name:password@site`
            let site = site.rsplit('@').next().unwrap_or_default();
            format!("{}{scheme}://{site}", hide_keys(before))
        } else if word.contains('@') {
            "[address]".to_owned()
        } else {
            hide_keys(word)
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

/// A word with every part of it that looks like a key left out.
fn hide_keys(word: &str) -> String {
    // Some servers show a key with stars in its middle.
    let of_key = |ch: char| ch.is_alphanumeric() || matches!(ch, '-' | '_' | '*');
    let mut shown = String::new();
    let mut rest = word;
    while !rest.is_empty() {
        let end = rest.find(|ch| !of_key(ch)).unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        shown.push_str(if is_key(part) { "[hidden]" } else { part });
        let end = after.find(of_key).unwrap_or(after.len());
        let (between, after) = after.split_at(end);
        shown.push_str(between);
        rest = after;
    }
    shown
}

fn is_key(part: &str) -> bool {
    let starts = ["sk-", "sk_", "pk-", "pk_", "ghp_", "gho_", "xox", "AKIA", "AIza"];
    starts.iter().any(|start| part.starts_with(start))
        || part.contains("**")
        || part
            .split(['-', '_'])
            .any(|run| run.chars().count() >= KEY && run.contains(|ch: char| ch.is_ascii_digit()) && run.contains(char::is_alphabetic))
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}
