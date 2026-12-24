//! notagent-lite: the pure translation between the JSON lines of its RPC mode and our events and actions.

use std::path::PathBuf;

use serde_json::Value;

use crate::driver::{Driver, ReadFile};
use crate::{AgentError, Answer, Event, Rights, StartOptions};

pub(crate) fn args(_options: &StartOptions) -> Result<Vec<String>, AgentError> {
    Ok(["--mode", "rpc", "--no-trust"].map(str::to_owned).to_vec())
}

pub(crate) struct Notagent {
    /// `None` in a scripted session.
    options: Option<StartOptions>,
}

impl Notagent {
    pub(crate) fn new(options: Option<StartOptions>) -> Self {
        Notagent { options }
    }
}

impl Driver for Notagent {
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
#[path = "notagent_tests.rs"]
mod tests;
