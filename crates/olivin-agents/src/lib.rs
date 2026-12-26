//! The agent window without its look: a coding agent driven as a process, the conversation, the diff, the history.

mod claude;
mod codex;
mod conversation;
mod diff;
mod driver;
mod find;
mod history;
mod notagent;
mod picture;
mod session;
mod snapshot;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use conversation::{Attached, Conversation, Now, Step, Turn, summary};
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
    /// Files and commands without a question; Claude Code and Codex check each risky step with a reviewer of their own.
    Auto,
}

impl Rights {
    pub const ALL: [Self; 3] = [Self::AskFirst, Self::EditFreely, Self::Auto];

    /// What a new conversation starts with while the user never chose: no question where the program has a reviewer.
    pub fn start(kind: AgentKind) -> Self {
        match kind {
            AgentKind::ClaudeCode | AgentKind::Codex => Self::Auto,
            AgentKind::NotagentLite => Self::EditFreely,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Rights::AskFirst => "ask",
            Rights::EditFreely => "edit",
            Rights::Auto => "auto",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rights| rights.id() == id)
    }

    /// What it means, in one line.
    pub fn about(self, kind: AgentKind) -> &'static str {
        match (self, kind) {
            (Rights::AskFirst, _) => "Asks before every change",
            (Rights::EditFreely, _) => "Asks before commands",
            (Rights::Auto, AgentKind::NotagentLite) => "Never asks",
            (Rights::Auto, _) => "Never asks, checks itself",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Rights::AskFirst => "Ask first",
            Rights::EditFreely => "Edit freely",
            Rights::Auto => "Auto",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
}

/// A command of the program that is written as a message, "/name".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    /// Without the "/".
    pub name: String,
    pub description: String,
}

/// A picture that goes along with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub path: PathBuf,
    /// "image/png", "image/jpeg", "image/gif" or "image/webp".
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartOptions {
    pub program: PathBuf,
    pub folder: PathBuf,
    /// A folder of the app, outside the vault, for a file the program needs.
    pub data: PathBuf,
    pub model: Option<String>,
    pub effort: Option<String>,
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
    /// How much the model may think, from little to much; empty when it cannot be chosen.
    Efforts(Vec<String>),
    Commands(Vec<Command>),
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
    /// What the program has written so far for a step: the whole text, `OUTPUT_MAX` bytes from its end at most.
    Output {
        id: String,
        text: String,
    },
    /// A picture a step gave: one it read, a screenshot, one it made. The session writes `Picture::Bytes` to a file, so
    /// that only `Picture::File` leaves it.
    Picture {
        id: String,
        picture: Picture,
    },
    /// What the agent does between two steps. Text and steps say it by themselves.
    Doing(Doing),
    /// Files a command changed, found by the session; never sent by a driver.
    Changed(Vec<Change>),
    /// A sentence of the program for the user.
    Notice(String),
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picture {
    File(PathBuf),
    Bytes { mime: String, bytes: Vec<u8> },
}

/// The most an `Event::Output` holds, in bytes.
pub const OUTPUT_MAX: usize = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Doing {
    /// The model was asked and has sent nothing yet.
    #[default]
    Waiting,
    /// Only while the program sends thoughts.
    Thinking,
    /// The answer arrives.
    Writing,
    /// Something else, or the program does not say what.
    Working,
    /// The context is being summarized.
    Compacting,
    /// The model failed and is asked again.
    Retry { attempt: u32, of: u32, reason: String },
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
mod conversation_tests;
#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod tests;
