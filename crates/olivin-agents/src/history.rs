//! Saved conversations: one JSON file per conversation in a folder, written atomically.

use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use serde::Deserialize;

use crate::{AgentKind, Conversation, Model, TurnEnd};

/// The folder beside the conversations that keeps the models per agent.
const MODELS: &str = "models";

pub struct History {
    dir: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub kind: AgentKind,
    pub modified: SystemTime,
}

/// The part of a saved conversation the list needs.
#[derive(Deserialize)]
struct Head {
    id: String,
    title: String,
    kind: AgentKind,
}

impl History {
    pub fn open(dir: impl Into<PathBuf>) -> Self {
        History { dir: dir.into() }
    }

    pub fn save(&self, conversation: &Conversation) -> io::Result<()> {
        let path = self.file(&conversation.id)?;
        std::fs::create_dir_all(&self.dir)?;
        let text = serde_json::to_string(conversation).map_err(io::Error::other)?;
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, &path)
    }

    /// Newest first; a file that cannot be read is passed over.
    pub fn list(&self) -> Vec<Entry> {
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut entries: Vec<Entry> = dir
            .flatten()
            .filter(|file| file.path().extension().is_some_and(|ext| ext == "json"))
            .filter_map(|file| {
                let head: Head = serde_json::from_slice(&std::fs::read(file.path()).ok()?).ok()?;
                let modified = file.metadata().and_then(|meta| meta.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                Some(Entry { id: head.id, title: head.title, kind: head.kind, modified })
            })
            .collect();
        entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.id.cmp(&a.id)));
        entries
    }

    /// A turn that was saved while it ran (the app ended during it) is loaded as stopped.
    pub fn load(&self, id: &str) -> io::Result<Conversation> {
        let text = std::fs::read(self.file(id)?)?;
        let mut conversation: Conversation =
            serde_json::from_slice(&text).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if let Some(turn) = conversation.turns.last_mut()
            && turn.end.is_none()
        {
            turn.end = Some(TurnEnd::Stopped);
        }
        Ok(conversation)
    }

    /// Keeps the models the program of `kind` named last, so that a model can be chosen before the next start.
    pub fn save_models(&self, kind: AgentKind, models: &[Model]) -> io::Result<()> {
        let dir = self.dir.join(MODELS);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}.json", kind.id()));
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, serde_json::to_string(models).map_err(io::Error::other)?)?;
        std::fs::rename(&temporary, &path)
    }

    /// The models the program of `kind` named last; none when it never ran.
    pub fn models(&self, kind: AgentKind) -> Vec<Model> {
        let path = self.dir.join(MODELS).join(format!("{}.json", kind.id()));
        std::fs::read(path).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    pub fn remove(&self, id: &str) -> io::Result<()> {
        std::fs::remove_file(self.file(id)?)
    }

    /// The file of an id; an id is letters, digits and `-` only, so it names nothing outside the folder.
    fn file(&self, id: &str) -> io::Result<PathBuf> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Not a conversation id"));
        }
        Ok(self.dir.join(format!("{id}.json")))
    }
}
