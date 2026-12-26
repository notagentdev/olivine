//! What every agent's translation has in common: actions become lines to its program, its lines become events.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::claude::{self, Claude};
use crate::codex::{self, Codex};
use crate::notagent::{self, Notagent};
use crate::{AgentError, AgentKind, Answer, Event, Image, Rights, StartOptions};

/// The text of a file the program's line names, read before the translation.
pub(crate) type ReadFile<'a> = &'a dyn Fn(&Path) -> Option<String>;

/// Pure: it starts nothing and reads nothing. Every action gives the lines to write, in order; none is fine.
pub(crate) trait Driver: Send {
    /// The first lines of the process.
    fn open(&mut self) -> Vec<String>;
    fn user(&mut self, text: &str) -> Vec<String>;
    fn answer(&mut self, request: &str, answer: Answer) -> Vec<String>;
    fn stop(&mut self) -> Vec<String>;
    fn set_rights(&mut self, rights: Rights) -> Vec<String>;
    fn set_model(&mut self, model: Option<&str>) -> Vec<String>;
    /// A message with pictures, given by the paths of their files and their bytes.
    fn user_with(&mut self, text: &str, _images: &[Image]) -> Vec<String> {
        self.user(text)
    }
    /// A message into the running turn. `None`: the program cannot, or no turn runs.
    fn steer(&mut self, _text: &str) -> Option<Vec<String>> {
        None
    }
    /// `None`: the program's own choice.
    fn set_effort(&mut self, _effort: Option<&str>) -> Vec<String> {
        Vec::new()
    }
    /// Summarizes the conversation, to make room.
    fn compact(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// The files whose text `read` needs for this line.
    fn files(&self, line: &Value) -> Vec<PathBuf>;
    /// One line of the program: the events it means, and lines to write back.
    fn read(&mut self, line: &Value, file: ReadFile<'_>) -> (Vec<Event>, Vec<String>);
}

/// The arguments the program starts with.
pub(crate) fn args(kind: AgentKind, options: &StartOptions) -> Result<Vec<String>, AgentError> {
    match kind {
        AgentKind::ClaudeCode => claude::prompt_in_file(claude::args(options), options, "--append-system-prompt-file"),
        AgentKind::Codex => Ok(codex::args()),
        // Its flag takes a text or the path of a file.
        AgentKind::NotagentLite => claude::prompt_in_file(notagent::args(options)?, options, "--append-system-prompt"),
    }
}

/// `options`: `None` in a scripted session.
pub(crate) fn driver(kind: AgentKind, options: Option<StartOptions>) -> Box<dyn Driver> {
    match kind {
        AgentKind::ClaudeCode => Box::new(Claude::new(options.as_ref())),
        AgentKind::Codex => Box::new(Codex::new(options)),
        AgentKind::NotagentLite => Box::new(Notagent::new(options)),
    }
}

impl Driver for Claude {
    fn open(&mut self) -> Vec<String> {
        vec![self.initialize()]
    }

    fn user(&mut self, text: &str) -> Vec<String> {
        vec![Claude::user(self, text)]
    }

    fn answer(&mut self, request: &str, answer: Answer) -> Vec<String> {
        vec![Claude::answer(self, request, answer)]
    }

    fn stop(&mut self) -> Vec<String> {
        vec![self.interrupt()]
    }

    fn set_rights(&mut self, rights: Rights) -> Vec<String> {
        vec![Claude::set_rights(self, rights)]
    }

    fn set_model(&mut self, model: Option<&str>) -> Vec<String> {
        vec![Claude::set_model(self, model)]
    }

    fn user_with(&mut self, text: &str, images: &[Image]) -> Vec<String> {
        vec![Claude::user_with(self, text, images)]
    }

    fn steer(&mut self, text: &str) -> Option<Vec<String>> {
        Claude::steer(self, text).map(|line| vec![line])
    }

    fn set_effort(&mut self, effort: Option<&str>) -> Vec<String> {
        vec![Claude::set_effort(self, effort)]
    }

    /// A turn of ours: `compact_boundary` and `status` come in it, its `result` ends it.
    fn compact(&mut self) -> Vec<String> {
        vec![Claude::compact(self)]
    }

    fn files(&self, line: &Value) -> Vec<PathBuf> {
        claude::files(line)
    }

    fn read(&mut self, line: &Value, file: ReadFile<'_>) -> (Vec<Event>, Vec<String>) {
        let (events, write) = self.read_value(line, file);
        (events, write.into_iter().collect())
    }
}
