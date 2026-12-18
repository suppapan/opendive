//! Which server to ask, which model, and with which key. Read from the settings saved in the
//! app, or from the environment, which the app fills from a `.env` file.

use std::fmt;

use opendive_core::ModelError;
use serde::{Deserialize, Serialize};

use crate::settings::Settings;

/// The model to use. Any model the server offers that can read a picture.
pub const MODEL: &str = "OPENDIVE_MODEL";
/// The speech model asked for at a server set up in the app, which names none. It is OpenAI's own
/// name, and most servers that copy its API answer to it whatever model they run.
pub(crate) const USUAL_SPEECH_MODEL: &str = "whisper-1";
/// The model that writes speech down. Any model the server offers for that.
pub const SPEECH_MODEL: &str = "OPENDIVE_SPEECH_MODEL";
/// `openrouter` or `openai`, to choose between two keys that are both set.
pub const PROVIDER: &str = "OPENDIVE_PROVIDER";
/// The address of any other server that speaks the same chat API, such as a local one.
pub const BASE_URL: &str = "OPENDIVE_BASE_URL";
/// The key for the server at [`BASE_URL`], if it wants one.
pub const API_KEY: &str = "OPENDIVE_API_KEY";

/// Written in settings as `openrouter`, `openai`, `chatgpt`, `claude`, `ollama` or `server`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    OpenRouter,
    OpenAi,
    /// The person's ChatGPT subscription, asked through their own Codex: see [`crate::codex`].
    /// It has no address and no key, so no [`Config`] is ever made for it.
    ChatGpt,
    /// The person's Claude subscription, asked through their own Claude Code: see [`crate::claude`].
    /// Like ChatGPT, it has no address and no key, so no [`Config`] is ever made for it.
    Claude,
    /// A model on this computer, asked through Ollama: see [`crate::ollama`]. It has no key and its
    /// address is known, so no [`Config`] is made for it either.
    Ollama,
    /// Another server that speaks the same API, at an address of the person's choosing.
    #[serde(rename = "server")]
    Other,
}

impl Provider {
    /// The name [`PROVIDER`] chooses it by.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::OpenRouter => "openrouter",
            Self::OpenAi => "openai",
            Self::ChatGpt => "chatgpt",
            Self::Claude => "claude",
            Self::Ollama => "ollama",
            Self::Other => "server",
        }
    }

    /// The variable its key is read from.
    pub fn key_name(self) -> &'static str {
        match self {
            Self::OpenRouter => "OPENROUTER_API_KEY",
            Self::OpenAi => "OPENAI_API_KEY",
            Self::ChatGpt | Self::Claude | Self::Ollama => "",
            Self::Other => API_KEY,
        }
    }

    fn base_url(self) -> &'static str {
        match self {
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::OpenAi => "https://api.openai.com/v1",
            Self::ChatGpt | Self::Claude | Self::Ollama | Self::Other => "",
        }
    }

    /// The model used when none is named. A picture-reading model that points accurately.
    fn default_model(self) -> Option<&'static str> {
        match self {
            Self::OpenRouter => Some("openai/gpt-6.2-sol"),
            Self::OpenAi => Some("gpt-6.2-sol"),
            Self::ChatGpt | Self::Claude | Self::Ollama | Self::Other => None,
        }
    }

    /// The model that writes speech down when none is named.
    fn default_speech_model(self) -> Option<&'static str> {
        match self {
            Self::OpenRouter => Some("openai/whisper-large-v3"),
            Self::OpenAi => Some("gpt-transcribe"),
            Self::ChatGpt | Self::Claude | Self::Ollama | Self::Other => None,
        }
    }

    fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "openrouter" => Some(Self::OpenRouter),
            "openai" => Some(Self::OpenAi),
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub provider: Provider,
    /// Where the chat request is sent.
    pub url: String,
    pub model: String,
    /// Where speech is sent to be written down: the same server as the chat request.
    pub speech_url: String,
    /// The model that writes speech down. Another server has none until it is named, and only
    /// speech needs it, so a setup without it is still good for goals that are typed.
    pub speech_model: Option<String>,
    key: Option<String>,
}

impl Config {
    /// Reads the setup through `var`, which answers with a variable's value. Empty values count
    /// as not set.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Result<Self, ModelError> {
        let var = |name: &str| var(name).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
        let provider = match (var(BASE_URL), var(PROVIDER)) {
            (Some(_), _) => Provider::Other,
            (None, Some(name)) => Provider::named(&name)
                .ok_or_else(|| ModelError::NotSetUp(format!("{PROVIDER} is \"{name}\". Use openrouter or openai.")))?,
            (None, None) => [Provider::OpenRouter, Provider::OpenAi]
                .into_iter()
                .find(|provider| var(provider.key_name()).is_some())
                .ok_or_else(|| ModelError::NotSetUp("Add OPENROUTER_API_KEY or OPENAI_API_KEY to the .env file.".into()))?,
        };

        let key = var(provider.key_name());
        if key.is_none() && provider != Provider::Other {
            return Err(ModelError::NotSetUp(format!("Add {} to the .env file.", provider.key_name())));
        }
        let model = var(MODEL)
            .or_else(|| provider.default_model().map(str::to_owned))
            .ok_or_else(|| ModelError::NotSetUp(format!("Name the model to use in {MODEL}.")))?;
        let speech_model = var(SPEECH_MODEL).or_else(|| provider.default_speech_model().map(str::to_owned));
        let base = var(BASE_URL).unwrap_or_else(|| provider.base_url().to_owned());
        let base = base.trim_end_matches('/');

        Ok(Self {
            provider,
            url: format!("{base}/chat/completions"),
            model,
            speech_url: format!("{base}/audio/transcriptions"),
            speech_model,
            key,
        })
    }

    /// The setup saved in the app. It is the whole setup: the environment adds nothing to it.
    pub fn from_settings(settings: &Settings) -> Result<Self, ModelError> {
        match settings.provider {
            Provider::ChatGpt => Err(ModelError::NotSetUp("A ChatGPT subscription has no key to ask with.".into())),
            Provider::Claude => Err(ModelError::NotSetUp("A Claude subscription has no key to ask with.".into())),
            Provider::Ollama => Err(ModelError::NotSetUp("Ollama is asked in its own way.".into())),
            _ => Self::from_env(|name| settings.var(name)),
        }
    }

    /// The setup in this program's own environment.
    pub fn from_process() -> Result<Self, ModelError> {
        Self::from_env(|name| std::env::var(name).ok())
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }
}

/// The key is never printed, in a log or an error.
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("provider", &self.provider)
            .field("url", &self.url)
            .field("model", &self.model)
            .field("speech_url", &self.speech_url)
            .field("speech_model", &self.speech_model)
            .field("key", &self.key.as_ref().map(|_| "<hidden>"))
            .finish()
    }
}
