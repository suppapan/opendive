//! The model: it is shown the screen and writes the next commands.
//!
//! This is only the question and the answer. `opendive-model` asks a real model over the
//! network; tests use [`crate::fakes::FakeModel`].

use thiserror::Error;

use crate::frame::Frame;
use crate::geometry::Scale;

/// What a model is asked each turn.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    /// What the person wants done, in their words.
    pub goal: &'a str,
    /// The screen as it is now. Commands point at places on it, on the model's [`Scale`].
    pub picture: &'a Frame,
    /// The controls of the window in front, one a line, that commands can name by number. Empty
    /// when they could not be read.
    pub controls: &'a str,
    /// The turns before this one, oldest first.
    pub past: &'a [Turn],
}

/// One earlier turn: what the model wrote, and what came of each line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub reply: String,
    /// One sentence a line, in the order the lines were written.
    pub results: Vec<String>,
    /// What the person said while this turn was worked on, in their words, oldest first.
    pub said: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ModelError {
    #[error("No model is set up. {0}")]
    NotSetUp(String),
    #[error("The model could not be reached: {0}")]
    Unreachable(String),
    #[error("The model rejected the request ({status}): {message}")]
    Refused { status: u16, message: String },
    #[error("The model's answer could not be read: {0}")]
    Unreadable(String),
    /// Holds the server's own words.
    #[error("This model does not support images, so it cannot see your screen. Choose another. The server said: {0}")]
    Sightless(String),
    #[error("The model sent an empty reply. Try again, or choose another model.")]
    Blank,
    /// Holds the server's own words.
    #[error("This server does not support voice. Type your task instead. The server said: {0}")]
    NoVoice(String),
    /// Holds the start of what it wrote.
    #[error("The model did not answer with commands. Choose another model. It wrote: {0}")]
    NotCommands(String),
    #[error("ChatGPT could not answer through Codex: {0}")]
    Codex(String),
    #[error("Claude could not answer through Claude Code: {0}")]
    Claude(String),
    #[error("The model was stopped before it answered.")]
    Stopped,
}

pub trait Model {
    /// The model's reply: commands, one per line.
    fn next(&mut self, ask: &Ask<'_>) -> Result<String, ModelError>;

    /// What the X and Y of its commands count.
    fn scale(&self) -> Scale {
        Scale::Pixels
    }
}

/// Lets an agent be given whichever model was chosen while the app runs.
impl<M: Model + ?Sized> Model for Box<M> {
    fn next(&mut self, ask: &Ask<'_>) -> Result<String, ModelError> {
        (**self).next(ask)
    }

    fn scale(&self) -> Scale {
        (**self).scale()
    }
}
