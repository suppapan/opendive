//! Which model to ask, and the key for it: the provider, its key and, for those who want another than
//! the usual one, the model. The key is saved on this computer and never shown again. A ChatGPT or
//! Claude subscription and Ollama have no key: in its place is whether Codex, Claude Code, or Ollama,
//! is ready. A server of
//! one's own has an address, and a key only if it wants one.

use std::rc::Rc;

use crate::desktop::{Change, ClaudeState, CodexState, Desktop, Offered, OllamaState, Provider, Saved, message_of};
use crate::models::{is_listed, models, takes_key};
use crate::spent::spent_text;

/// The providers, in the order they are offered, with what a person calls them.
pub const PROVIDERS: [(Provider, &str); 6] = [
    (Provider::OpenRouter, "OpenRouter"),
    (Provider::OpenAi, "OpenAI"),
    (Provider::ChatGpt, "ChatGPT"),
    (Provider::Claude, "Claude"),
    (Provider::Ollama, "Ollama"),
    (Provider::Other, "Server"),
];

/// The choice in the list that lets a model be written by hand. No model has this name.
pub const CUSTOM: &str = "custom";

/// Where each provider that takes a key gives them out.
fn keys_from(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::OpenRouter => Some("openrouter.ai/keys"),
        Provider::OpenAi => Some("platform.openai.com/api-keys"),
        _ => None,
    }
}

/// Where what is sent goes, said under the form.
pub fn goes_to(provider: Provider) -> &'static str {
    match provider {
        Provider::OpenRouter | Provider::OpenAi => "The key is kept on this computer and sent only to the provider.",
        Provider::ChatGpt => {
            "Tasks and screenshots go to OpenAI through Codex and count toward your plan. Your voice is transcribed on this computer."
        }
        Provider::Claude => {
            "Tasks and screenshots go to Anthropic through Claude Code and count toward your plan. Your voice is transcribed on this computer."
        }
        Provider::Ollama => "Tasks, screenshots and your voice stay on this computer.",
        Provider::Other => {
            "Tasks, screenshots and the key go only to this server. Your voice goes there too if it supports speech, or is transcribed on this computer."
        }
    }
}

/// Whether a model has to be written by hand, for a provider whose models are listed here.
fn by_hand(provider: Provider, model: &str) -> bool {
    takes_key(provider) && !is_listed(provider, model)
}

/// One line of what a program on this computer says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Text(&'static str),
    /// Something to write in a terminal.
    Typed(&'static str),
    /// Why asking it failed, in its own words.
    Failed(String),
}

/// What is said of Codex.
pub fn codex_news(state: &CodexState) -> Vec<Said> {
    match state {
        CodexState::Ready { models } if !models.is_empty() => vec![Said::Text("Signed in to Codex with ChatGPT. No key needed.")],
        CodexState::Ready { .. } => vec![Said::Text("Signed in to Codex, but your plan has no model that can read images.")],
        CodexState::Missing => vec![
            Said::Text("Codex isn't installed. Install it and sign in with ChatGPT. In a terminal:"),
            Said::Typed("npm install -g @openai/codex"),
            Said::Typed("codex login"),
        ],
        CodexState::SignedOut => vec![
            Said::Text("Codex isn't signed in. Run this in a terminal and sign in with ChatGPT:"),
            Said::Typed("codex login"),
        ],
        CodexState::OtherAccount => vec![
            Said::Text("Codex is using an API key, which is billed by use. To use your ChatGPT plan, run this in a terminal:"),
            Said::Typed("codex login"),
        ],
        CodexState::Failed { message } => vec![Said::Failed(message.clone())],
    }
}

/// What is said of Claude Code.
pub fn claude_news(state: &ClaudeState) -> Vec<Said> {
    match state {
        ClaudeState::Ready { .. } => vec![Said::Text("Signed in to Claude Code with your Claude account. No key needed.")],
        ClaudeState::Missing => vec![
            Said::Text("Claude Code isn't installed. Install it and sign in with your Claude account. In a terminal:"),
            Said::Typed("npm install -g @anthropic-ai/claude-code"),
            Said::Typed("claude auth login"),
        ],
        ClaudeState::SignedOut => vec![
            Said::Text("Claude Code isn't signed in. Run this in a terminal and sign in with your Claude account:"),
            Said::Typed("claude auth login"),
        ],
        ClaudeState::OtherAccount => vec![
            Said::Text(
                "Claude Code is using an API key or another cloud, which is billed by use. To use your Claude plan, run this in a terminal:",
            ),
            Said::Typed("claude auth login"),
        ],
        ClaudeState::Failed { message } => vec![Said::Failed(message.clone())],
    }
}

/// What is said of Ollama.
pub fn ollama_news(state: &OllamaState) -> Vec<Said> {
    match state {
        OllamaState::Ready { .. } => vec![Said::Text("Ollama is running. Only models that can read images are shown.")],
        OllamaState::Missing => vec![Said::Text("Ollama isn't running. Please open it, or install it from ollama.com.")],
        OllamaState::NoModels => vec![
            Said::Text("Ollama has no model that can read images. Get one in a terminal:"),
            Said::Typed("ollama pull qwen3-vl:4b"),
        ],
        OllamaState::Failed { message } => vec![Said::Failed(message.clone())],
    }
}

/// The program a provider is asked through, and what it said, for those that list their own models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub title: &'static str,
    /// What it said, or that it is being asked.
    pub said: Vec<Said>,
    /// It has answered and is not ready: it can be asked again.
    pub check_again: bool,
}

/// What the page ends with: something was saved or forgotten, or nothing changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done {
    pub changed: bool,
}

pub struct ModelSettings {
    desktop: Rc<dyn Desktop>,
    saved: Option<Saved>,
    provider: Provider,
    key: String,
    model: String,
    address: String,
    custom: bool,
    /// What Codex said of itself. Nothing while it is asked.
    codex: Option<CodexState>,
    /// What Claude Code said of itself. Nothing while it is asked.
    claude: Option<ClaudeState>,
    ollama: Option<OllamaState>,
    /// Everything spent so far, written out.
    spent: String,
    error: String,
}

impl ModelSettings {
    /// Opens with what is saved, or empty when nothing is.
    pub fn new(desktop: Rc<dyn Desktop>) -> Self {
        let saved = desktop.settings();
        let spent = spent_text(desktop.spent());
        let mut page = Self {
            desktop,
            saved: None,
            provider: Provider::OpenRouter,
            key: String::new(),
            model: String::new(),
            address: String::new(),
            custom: false,
            codex: None,
            claude: None,
            ollama: None,
            spent,
            error: String::new(),
        };
        if let Some(saved) = saved {
            page.provider = saved.provider;
            page.model.clone_from(&saved.model);
            page.address.clone_from(&saved.address);
            page.custom = by_hand(saved.provider, &saved.model);
            page.saved = Some(saved);
        }
        page.ask_program();
        page
    }

    /// Codex, Claude Code or Ollama is asked when it is chosen, and again when the person has done
    /// what it needed.
    fn ask_program(&self) {
        match self.provider {
            Provider::ChatGpt => self.desktop.ask_codex(),
            Provider::Claude => self.desktop.ask_claude(),
            Provider::Ollama => self.desktop.ask_ollama(),
            _ => {}
        }
    }

    /// Codex has answered. An answer for a provider no longer chosen is left.
    pub fn codex_answered(&mut self, state: CodexState) {
        if self.provider == Provider::ChatGpt {
            self.codex = Some(state);
        }
    }

    /// Claude Code has answered. An answer for a provider no longer chosen is left.
    pub fn claude_answered(&mut self, state: ClaudeState) {
        if self.provider == Provider::Claude {
            self.claude = Some(state);
        }
    }

    pub fn ollama_answered(&mut self, state: OllamaState) {
        if self.provider == Provider::Ollama {
            self.ollama = Some(state);
        }
    }

    pub fn provider(&self) -> Provider {
        self.provider
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// The model written by hand, for a server or a custom one.
    pub fn model_name(&self) -> &str {
        &self.model
    }

    pub fn is_custom(&self) -> bool {
        self.custom
    }

    fn listing(&self) -> bool {
        matches!(self.provider, Provider::ChatGpt | Provider::Claude | Provider::Ollama)
    }

    fn server(&self) -> bool {
        self.provider == Provider::Other
    }

    /// The models found by Codex, Claude Code or Ollama, once they are ready.
    fn found(&self) -> Vec<Offered> {
        match self.provider {
            Provider::ChatGpt => match &self.codex {
                Some(CodexState::Ready { models }) => models.clone(),
                _ => Vec::new(),
            },
            // Claude Code's own first one is already its usual one, saved as nothing.
            Provider::Claude => match &self.claude {
                Some(ClaudeState::Ready { models }) => models.clone(),
                _ => Vec::new(),
            },
            Provider::Ollama => match &self.ollama {
                Some(OllamaState::Ready { models }) => models.clone(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The models to choose from. The first of a plan is its usual one, which is saved as nothing so
    /// that it follows the plan.
    pub fn offered(&self) -> Vec<Offered> {
        if let Some(models) = models(self.provider) {
            return models;
        }
        let found = self.found();
        if self.provider == Provider::ChatGpt {
            return found
                .into_iter()
                .enumerate()
                .map(|(index, each)| {
                    if index == 0 {
                        Offered {
                            value: String::new(),
                            label: format!("{} (most commonly used)", each.label),
                        }
                    } else {
                        each
                    }
                })
                .collect();
        }
        found
    }

    /// The model the list shows as picked. Codex and Ollama list their own, and one they no longer
    /// offer gives way to the first.
    pub fn chosen(&self) -> String {
        let offered = self.offered();
        if self.listing() && !offered.iter().any(|each| each.value == self.model) {
            offered.first().map(|each| each.value.clone()).unwrap_or_default()
        } else {
            self.model.clone()
        }
    }

    /// What the list shows as picked: a model, or [`CUSTOM`].
    pub fn picked(&self) -> String {
        if self.custom { CUSTOM.to_owned() } else { self.chosen() }
    }

    /// The choices of the list, as `(value, label)`: Custom first, for a provider whose models are listed here.
    pub fn choices(&self) -> Vec<(String, String)> {
        let mut choices = Vec::new();
        if !self.listing() {
            choices.push((CUSTOM.to_owned(), "Custom".to_owned()));
        }
        choices.extend(self.offered().into_iter().map(|each| (each.value, each.label)));
        choices
    }

    /// Whether there is a model to choose or write: always for a server, and for the rest once
    /// there is one to offer.
    pub fn has_model(&self) -> bool {
        self.server() || !self.offered().is_empty()
    }

    /// Whether a model's name is written in a field of its own under the list.
    pub fn model_by_hand(&self) -> Option<&'static str> {
        self.custom.then_some(if self.provider == Provider::OpenRouter {
            "maker/model-name"
        } else {
            "model-name"
        })
    }

    /// Said under the model: for one that is written by hand.
    pub fn model_hint(&self) -> Option<&'static str> {
        (self.custom || self.server()).then_some("Any model that can read images.")
    }

    /// A key saved for this provider stays as it is unless another is written. A server's stays
    /// with its address.
    fn kept(&self) -> bool {
        self.saved
            .as_ref()
            .is_some_and(|saved| saved.provider == self.provider && (!self.server() || saved.address == self.address.trim()))
    }

    /// Whether there is a field for a key: not for a provider asked through a program.
    pub fn asks_key(&self) -> bool {
        !self.listing()
    }

    /// What the empty key field says.
    pub fn key_placeholder(&self) -> String {
        match &self.saved {
            Some(saved) if self.kept() => {
                if saved.key_end.is_empty() {
                    "Saved".to_owned()
                } else {
                    format!("Saved, ends in {}", saved.key_end)
                }
            }
            _ if self.server() => "Only if the server needs one".to_owned(),
            _ => "Paste your key".to_owned(),
        }
    }

    /// Where the key comes from, for a provider that gives them out.
    pub fn key_hint(&self) -> Option<String> {
        keys_from(self.provider).map(|from| format!("From {from}"))
    }

    /// Whether there is a field for the address: only for a server.
    pub fn asks_address(&self) -> bool {
        self.server()
    }

    /// The program asked, for a ChatGPT or Claude subscription, or Ollama.
    pub fn program(&self) -> Option<Program> {
        match self.provider {
            Provider::ChatGpt => Some(Program {
                title: "ChatGPT subscription",
                said: self
                    .codex
                    .as_ref()
                    .map_or_else(|| vec![Said::Text("Looking for Codex…")], codex_news),
                check_again: self.codex.as_ref().is_some_and(|state| !matches!(state, CodexState::Ready { .. })),
            }),
            Provider::Claude => Some(Program {
                title: "Claude subscription",
                said: self
                    .claude
                    .as_ref()
                    .map_or_else(|| vec![Said::Text("Looking for Claude Code…")], claude_news),
                check_again: self
                    .claude
                    .as_ref()
                    .is_some_and(|state| !matches!(state, ClaudeState::Ready { .. })),
            }),
            Provider::Ollama => Some(Program {
                title: "On this computer",
                said: self
                    .ollama
                    .as_ref()
                    .map_or_else(|| vec![Said::Text("Looking for Ollama…")], ollama_news),
                check_again: self
                    .ollama
                    .as_ref()
                    .is_some_and(|state| !matches!(state, OllamaState::Ready { .. })),
            }),
            _ => None,
        }
    }

    /// Whether it can be saved as it is.
    pub fn ready(&self) -> bool {
        let named = !self.model.trim().is_empty();
        if self.listing() {
            !self.offered().is_empty()
        } else if self.server() {
            !self.address.trim().is_empty() && named
        } else {
            (!self.key.trim().is_empty() || self.kept()) && (!self.custom || named)
        }
    }

    /// Whether there is something saved to forget.
    pub fn can_forget(&self) -> bool {
        self.saved.is_some()
    }

    /// The line under the form: why it could not be saved, or where what is sent goes.
    pub fn note(&self) -> (&str, bool) {
        if self.error.is_empty() {
            (goes_to(self.provider), false)
        } else {
            (&self.error, true)
        }
    }

    /// Everything spent, for a provider that takes a key: a subscription and a model of one's own
    /// add nothing to it.
    pub fn spent(&self) -> Option<String> {
        (!self.spent.is_empty() && takes_key(self.provider)).then(|| format!("Spent so far: {}.", self.spent))
    }

    /// Providers name their models differently, so a model chosen for one is not carried to the other.
    pub fn choose_provider(&mut self, next: Provider) {
        if next == self.provider {
            return;
        }
        let named = match &self.saved {
            Some(saved) if saved.provider == next => saved.model.clone(),
            _ => String::new(),
        };
        self.provider = next;
        self.custom = by_hand(next, &named);
        self.model = named;
        self.ask_program();
    }

    pub fn write_key(&mut self, key: &str) {
        key.clone_into(&mut self.key);
    }

    pub fn write_address(&mut self, address: &str) {
        address.clone_into(&mut self.address);
    }

    /// The model written by hand.
    pub fn write_model(&mut self, model: &str) {
        model.clone_into(&mut self.model);
    }

    /// A choice of the list, by its value.
    pub fn pick_model(&mut self, value: &str) {
        self.custom = value == CUSTOM;
        self.model = if self.custom { String::new() } else { value.to_owned() };
    }

    pub fn check_again(&mut self) {
        self.codex = None;
        self.claude = None;
        self.ollama = None;
        self.ask_program();
    }

    /// Saves what is chosen, when it is ready to be.
    pub fn save(&mut self) -> Option<Done> {
        if !self.ready() {
            return None;
        }
        let listing = self.listing();
        let server = self.server();
        let change = Change {
            provider: self.provider,
            key: if listing { String::new() } else { self.key.clone() },
            model: self.chosen(),
            address: if server { self.address.clone() } else { String::new() },
        };
        let saved = self.desktop.save_settings(change);
        self.finish(saved)
    }

    pub fn forget(&mut self) -> Option<Done> {
        // There is nothing to forget until something was saved.
        self.saved.as_ref()?;
        let forgotten = self.desktop.forget_settings();
        self.finish(forgotten)
    }

    fn finish(&mut self, work: Result<(), String>) -> Option<Done> {
        match work {
            Ok(()) => Some(Done { changed: true }),
            Err(failure) => {
                self.error = message_of(&failure);
                None
            }
        }
    }
}
