//! What the view draws: pure data, changed by events and by what the user does.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use olivin_core::VaultPath;
use serde::{Deserialize, Serialize};

use crate::{AgentKind, Change, Doing, Event, Model, Request, Rights, StepKind, TurnEnd};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Attached {
    Note(VaultPath),
    Lines { path: VaultPath, first: usize, last: usize, text: String },
    Folder(VaultPath),
}

impl Attached {
    /// The name on its chip.
    pub fn name(&self) -> String {
        match self {
            Attached::Note(path) => path.stem().to_owned(),
            Attached::Lines { first, last, .. } => {
                let count = last.saturating_sub(*first) + 1;
                if count == 1 { "1 line".to_owned() } else { format!("{count} lines") }
            }
            Attached::Folder(path) => path.file_name().to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub id: String,
    pub step: StepKind,
    /// `None` while it runs; `Some(ok)` when done.
    pub done: Option<bool>,
    /// What the program wrote for it, the end of it when it is long.
    #[serde(default)]
    pub output: String,
}

/// What a running turn does at this moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now<'a> {
    /// It waits for an answer of the user.
    You,
    Step(&'a Step),
    Doing(&'a Doing),
}

/// The user's message and the agent's answer to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub message: String,
    /// The names of the attached parts.
    pub attached: Vec<String>,
    pub steps: Vec<Step>,
    pub text: String,
    /// `None` while it runs.
    pub end: Option<TurnEnd>,
    /// Open requests; they end with the turn.
    #[serde(skip)]
    pub requests: Vec<Request>,
    /// One per file: the text before the first change and after the last.
    pub changes: Vec<Change>,
    /// Seconds since the Unix epoch.
    pub started: u64,
    pub seconds: u64,
    pub undone: bool,
    /// Sentences of the program for the user.
    #[serde(default)]
    pub notices: Vec<String>,
    #[serde(skip)]
    pub doing: Doing,
    /// When the program last said something, in seconds since the Unix epoch.
    #[serde(skip)]
    pub heard: u64,
}

impl Turn {
    /// `None`: the turn has ended.
    pub fn now(&self) -> Option<Now<'_>> {
        if self.end.is_some() {
            return None;
        }
        if !self.requests.is_empty() {
            return Some(Now::You);
        }
        let step = self.steps.iter().rev().find(|step| step.done.is_none());
        Some(step.map_or(Now::Doing(&self.doing), Now::Step))
    }

    fn change(&mut self, change: Change) {
        match self.changes.iter_mut().find(|known| known.path == change.path) {
            Some(known) => known.after = change.after,
            None => self.changes.push(change),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Queued {
    pub message: String,
    pub attached: Vec<Attached>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub kind: AgentKind,
    pub title: String,
    pub turns: Vec<Turn>,
    pub queue: Vec<Queued>,
    pub model: Option<String>,
    pub rights: Rights,
    /// The id for `resume`.
    pub session: Option<String>,
    /// How full the context is, in percent.
    pub context: Option<u8>,
    #[serde(default)]
    pub models: Vec<Model>,
}

impl Conversation {
    pub fn new(kind: AgentKind) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos());
        Conversation {
            id: format!("{nanos:x}-{:x}", NEXT.fetch_add(1, Ordering::Relaxed)),
            kind,
            title: String::new(),
            turns: Vec::new(),
            queue: Vec::new(),
            model: None,
            rights: Rights::default(),
            session: None,
            context: None,
            models: Vec::new(),
        }
    }

    /// The text to send now; `None`: queued, because a turn runs.
    pub fn ask(&mut self, text: String, attached: Vec<Attached>) -> Option<String> {
        if self.running() {
            self.queue.push(Queued { message: text, attached });
            return None;
        }
        Some(self.begin(text, attached))
    }

    /// Takes a waiting message out of the queue; its text.
    pub fn unqueue(&mut self, index: usize) -> Option<String> {
        (index < self.queue.len()).then(|| self.queue.remove(index).message)
    }

    /// A queued text that is to be sent now.
    pub fn apply(&mut self, event: Event) -> Option<String> {
        if let Some(turn) = self.current() {
            turn.heard = now();
        }
        match event {
            Event::Models(models) => self.models = models,
            Event::Started { session } => self.session = Some(session),
            Event::Text(text) => {
                if let Some(turn) = self.current() {
                    turn.text.push_str(&text);
                    turn.doing = Doing::Writing;
                }
            }
            Event::TextBreak => {
                if let Some(turn) = self.current()
                    && !turn.text.is_empty()
                    && !turn.text.ends_with("\n\n")
                {
                    turn.text.push_str("\n\n");
                }
            }
            Event::Step { id, step } => {
                if let Some(turn) = self.current() {
                    match turn.steps.iter_mut().find(|known| known.id == id) {
                        Some(known) => known.step = step,
                        None => turn.steps.push(Step { id, step, done: None, output: String::new() }),
                    }
                }
            }
            Event::StepDone { id, ok, change } => {
                if let Some(turn) = self.turns.last_mut() {
                    if let Some(step) = turn.steps.iter_mut().find(|step| step.id == id) {
                        step.done = Some(ok);
                    }
                    turn.doing = Doing::Waiting;
                    if let Some(change) = change {
                        turn.change(change);
                    }
                }
            }
            Event::Output { id, text } => {
                if let Some(turn) = self.turns.last_mut()
                    && let Some(step) = turn.steps.iter_mut().find(|step| step.id == id)
                {
                    step.output = text;
                }
            }
            Event::Doing(doing) => {
                if let Some(turn) = self.current() {
                    turn.doing = doing;
                }
            }
            Event::Changed(changes) => {
                if let Some(turn) = self.turns.last_mut() {
                    changes.into_iter().for_each(|change| turn.change(change));
                }
            }
            Event::Notice(text) => {
                if let Some(turn) = self.turns.last_mut() {
                    turn.notices.push(text);
                }
            }
            Event::Asks(request) => {
                if let Some(turn) = self.current() {
                    turn.requests.push(request);
                }
            }
            Event::Withdrawn { id } => self.answered(&id),
            Event::Context { percent } => self.context = Some(percent),
            Event::TurnEnded(end) => {
                let done = end == TurnEnd::Done;
                self.finish(end);
                if done && !self.queue.is_empty() {
                    let next = self.queue.remove(0);
                    return Some(self.begin(next.message, next.attached));
                }
            }
            Event::Exited { message } => {
                self.finish(TurnEnd::Failed(message.unwrap_or_else(|| "The agent ended".to_owned())));
            }
        }
        None
    }

    pub fn running(&self) -> bool {
        self.turns.last().is_some_and(|turn| turn.end.is_none())
    }

    /// The request was answered: it leaves the turn.
    pub fn answered(&mut self, request: &str) {
        if let Some(turn) = self.turns.last_mut() {
            turn.requests.retain(|open| open.id != request);
        }
    }

    fn current(&mut self) -> Option<&mut Turn> {
        self.turns.last_mut().filter(|turn| turn.end.is_none())
    }

    fn begin(&mut self, message: String, attached: Vec<Attached>) -> String {
        if self.title.is_empty() {
            self.title = message.lines().next().unwrap_or_default().trim().chars().take(60).collect();
        }
        let text = compose(&message, &attached);
        self.turns.push(Turn {
            message,
            attached: attached.iter().map(Attached::name).collect(),
            started: now(),
            heard: now(),
            ..Turn::default()
        });
        text
    }

    fn finish(&mut self, end: TurnEnd) {
        if let Some(turn) = self.current() {
            turn.end = Some(end);
            turn.requests.clear();
            turn.seconds = now().saturating_sub(turn.started);
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

/// The attached parts in a block `<olivine-context>`, then the message.
fn compose(message: &str, attached: &[Attached]) -> String {
    if attached.is_empty() {
        return message.to_owned();
    }
    let mut text = String::from("<olivine-context>\n");
    for part in attached {
        match part {
            Attached::Note(path) => text.push_str(&format!("Open note: {path}\n")),
            Attached::Lines { path, first, last, text: lines } => {
                text.push_str(&format!("Selected lines {first}-{last} of {path}:\n{lines}\n"));
            }
            Attached::Folder(path) => text.push_str(&format!("Folder: {path}\n")),
        }
    }
    text.push_str("</olivine-context>\n\n");
    text.push_str(message);
    text
}

/// "Read 4 notes, ran 1 search".
pub fn summary(turn: &Turn) -> String {
    // A refused or failed step did nothing.
    let done = || turn.steps.iter().filter(|step| step.done == Some(true));
    let count = |pick: fn(&StepKind) -> Option<&Path>| done().filter_map(|step| pick(&step.step)).collect::<Vec<_>>();
    let notes = |paths: &[&Path]| {
        let all_notes = paths.iter().all(|path| path.extension().is_some_and(|ext| ext == "md"));
        let n = paths.len();
        match (all_notes, n) {
            (true, 1) => "1 note".to_owned(),
            (true, _) => format!("{n} notes"),
            (false, 1) => "1 file".to_owned(),
            (false, _) => format!("{n} files"),
        }
    };
    let others = |pick: fn(&StepKind) -> bool| done().filter(|step| pick(&step.step)).count();
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };

    let mut parts = Vec::new();
    let reads = count(|step| if let StepKind::Read(path) = step { Some(path.as_path()) } else { None });
    let edits = count(|step| if let StepKind::Edit(path) = step { Some(path.as_path()) } else { None });
    let writes = count(|step| if let StepKind::Write(path) = step { Some(path.as_path()) } else { None });
    if !reads.is_empty() {
        parts.push(format!("read {}", notes(&reads)));
    }
    if !edits.is_empty() {
        parts.push(format!("edited {}", notes(&edits)));
    }
    if !writes.is_empty() {
        parts.push(format!("wrote {}", notes(&writes)));
    }
    let searches = others(|step| matches!(step, StepKind::Search(_)));
    if searches > 0 {
        parts.push(format!("ran {}", plural(searches, "search", "searches")));
    }
    let runs = others(|step| matches!(step, StepKind::Run(_)));
    if runs > 0 {
        parts.push(format!("ran {}", plural(runs, "command", "commands")));
    }
    let webs = others(|step| matches!(step, StepKind::Web(_)));
    if webs > 0 {
        parts.push(format!("looked up {}", plural(webs, "page", "pages")));
    }
    let tools = others(|step| matches!(step, StepKind::Other(_)));
    if tools > 0 {
        parts.push(format!("used {}", plural(tools, "tool", "tools")));
    }
    let text = parts.join(", ");
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}
