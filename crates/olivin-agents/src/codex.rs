//! Codex: the pure translation between the JSON-RPC lines of `codex app-server` and our events and actions.

use std::path::PathBuf;

use serde_json::Value;

use crate::driver::{Driver, ReadFile};
use crate::{Answer, Event, Rights, StartOptions};

pub(crate) fn args() -> Vec<String> {
    vec!["app-server".to_owned()]
}

pub(crate) struct Codex {
    /// `None` in a scripted session.
    options: Option<StartOptions>,
}

impl Codex {
    pub(crate) fn new(options: Option<StartOptions>) -> Self {
        Codex { options }
    }
}

impl Driver for Codex {
    fn open(&mut self) -> Vec<String> {
        Vec::new()
    }

    fn user(&mut self, _text: &str) -> Vec<String> {
        Vec::new()
    }

    fn answer(&mut self, _request: &str, _answer: Answer) -> Vec<String> {
        Vec::new()
    }

    fn stop(&mut self) -> Vec<String> {
        Vec::new()
    }

    fn set_rights(&mut self, rights: Rights) -> Vec<String> {
        if let Some(options) = &mut self.options {
            options.rights = rights;
        }
        Vec::new()
    }

    fn set_model(&mut self, model: Option<&str>) -> Vec<String> {
        if let Some(options) = &mut self.options {
            options.model = model.map(str::to_owned);
        }
        Vec::new()
    }

    fn files(&self, _line: &Value) -> Vec<PathBuf> {
        Vec::new()
    }

    fn read(&mut self, _line: &Value, _file: ReadFile<'_>) -> (Vec<Event>, Vec<String>) {
        (Vec::new(), Vec::new())
    }
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
