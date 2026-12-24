//! The agent window without its look: a coding agent driven as a process, the conversation, the diff, the history.

mod claude;
mod codex;
mod conversation;
mod diff;
mod driver;
mod find;
mod history;
mod notagent;
mod session;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use conversation::{Attached, Conversation, Step, Turn, summary};
pub use diff::{DiffLine, counts, diff};
pub use find::find;
pub use history::{Entry, History};
pub use session::{Session, models};

/// The path relative to `folder` after following every symbolic link and `..`, the file's own too: what the user
/// allows must be the file that is written. `Err`: outside, with the real path.
pub fn relative(path: &Path, folder: &Path) -> Result<PathBuf, PathBuf> {
    let real = real_path(path).ok_or_else(|| path.to_path_buf())?;
    let folder = real_path(folder).unwrap_or_else(|| folder.to_path_buf());
    real.strip_prefix(folder).map(Path::to_path_buf).map_err(|_| real.clone())
}

/// The real path of a file that may not be there yet. `None`: a link to nothing, or `..` in what is not there.
fn real_path(path: &Path) -> Option<PathBuf> {
    let mut names = Vec::new();
    let mut at = path;
    loop {
        if let Ok(real) = at.canonicalize() {
            return Some(names.iter().rev().fold(real, |real, name| real.join(name)));
        }
        if at.is_symlink() {
            return None;
        }
        names.push(at.file_name()?);
        at = at.parent()?;
    }
}

/// A coding agent Olivine can drive. One driver (translation) per kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentKind {
    ClaudeCode,
    Codex,
    NotagentLite,
}

impl AgentKind {
    pub const ALL: [AgentKind; 3] = [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::NotagentLite];

    pub fn id(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude-code",
            AgentKind::Codex => "codex",
            AgentKind::NotagentLite => "notagent-lite",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::Codex => "Codex",
            AgentKind::NotagentLite => "notagent-lite",
        }
    }
}

/// A program that was found, with the version it reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    pub version: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rights {
    #[default]
    AskFirst,
    EditFreely,
}

impl Rights {
    pub fn name(self) -> &'static str {
        match self {
            Rights::AskFirst => "Ask first",
            Rights::EditFreely => "Edit freely",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartOptions {
    pub program: PathBuf,
    pub folder: PathBuf,
    /// A folder of the app, outside the vault, for a file the program needs.
    pub data: PathBuf,
    pub model: Option<String>,
    pub rights: Rights,
    pub resume: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentError {
    /// The program was not found, or is not allowed.
    NotFound(String),
    /// It could not be started.
    Start(String),
    /// The process is gone; nothing more can be written.
    Closed,
    Io(String),
}

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentError::NotFound(text) | AgentError::Start(text) | AgentError::Io(text) => f.write_str(text),
            AgentError::Closed => f.write_str("The agent has ended"),
        }
    }
}

impl std::error::Error for AgentError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Models(Vec<Model>),
    /// The id for `resume`.
    Started {
        session: String,
    },
    /// A piece of the answer.
    Text(String),
    /// The next `Text` starts a new paragraph.
    TextBreak,
    /// The same id again replaces the step.
    Step {
        id: String,
        step: StepKind,
    },
    StepDone {
        id: String,
        ok: bool,
        change: Option<Change>,
    },
    Asks(Request),
    Context {
        percent: u8,
    },
    TurnEnded(TurnEnd),
    /// The agent took the request back: it needs no answer any more.
    Withdrawn {
        id: String,
    },
    /// The last event; `None`: we closed it.
    Exited {
        message: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnEnd {
    Done,
    Stopped,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepKind {
    Read(PathBuf),
    Edit(PathBuf),
    Write(PathBuf),
    Search(String),
    Run(String),
    Web(String),
    Other(String),
}

/// `before` None: a new file. `after` None: a deleted one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    pub step: Option<String>,
    pub ask: Ask,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ask {
    /// The file as it would be.
    Change(Change),
    Run {
        command: String,
        note: String,
    },
    Questions(Vec<Question>),
    Other {
        name: String,
        detail: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub text: String,
    pub header: String,
    pub options: Vec<QuestionOption>,
    pub many: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    pub description: String,
}

/// `Answers`: one list per question, in their order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Deny,
    Answers(Vec<Vec<String>>),
}

#[cfg(test)]
mod tests;
