//! notagent-lite: the pure translation between the JSON lines of its RPC mode and our events and actions.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::claude::SYSTEM_PROMPT;
use crate::driver::{Driver, ReadFile};
use crate::{
    AgentError, Answer, Ask, Change, Doing, Event, Model, OUTPUT_MAX, Question, QuestionOption, Request, Rights,
    StartOptions, StepKind, TurnEnd,
};

/// The extension that asks, written into `StartOptions::data` at every start.
const EXTENSION: &str = include_str!("notagent-ask.mjs");
const EXTENSION_FILE: &str = "notagent-ask.mjs";
/// The title of the `confirm` of our extension.
const APPROVAL: &str = "olivine-approval";
const NOT_LOADED: &str = "notagent-lite did not load Olivine's approval extension";

pub(crate) fn args(options: &StartOptions) -> Result<Vec<String>, AgentError> {
    // A security rule: the file is ours, so it must not be in a vault that came from somebody else.
    if options.data.as_os_str().is_empty() || crate::relative(&options.data, &options.folder).is_ok() {
        return Err(AgentError::Start("The folder for the approval extension must be outside the vault".to_owned()));
    }
    let file = options.data.join(EXTENSION_FILE);
    std::fs::create_dir_all(&options.data)
        .and_then(|()| std::fs::write(&file, EXTENSION))
        .map_err(|error| AgentError::Io(format!("Cannot write {}: {error}", file.display())))?;
    let mut args: Vec<String> = ["--mode", "rpc", "--no-trust", "-e"]
        .into_iter()
        .map(str::to_owned)
        .chain([file.to_string_lossy().into_owned()])
        .collect();
    args.extend(["--append-system-prompt".to_owned(), SYSTEM_PROMPT.to_owned()]);
    if let Some(session) = options.resume.as_deref().filter(|session| !session.is_empty()) {
        args.extend(["--session-id".to_owned(), session.to_owned()]);
    }
    Ok(args)
}

/// What a response of ours is waited for.
enum Cmd {
    /// A message of the user: a failure ends the turn.
    Prompt,
    /// The answer to a message sent after the extension failed.
    Refuse,
}

enum Open {
    /// The id of the step it is for.
    Confirm(Option<String>),
    Select,
    Input,
}

#[derive(PartialEq)]
enum Check {
    Waiting,
    Passed,
    Failed,
}

/// A call of `edit` or `write` that started: the file as it was.
struct Started {
    path: PathBuf,
    before: Option<String>,
}

pub(crate) struct Notagent {
    folder: PathBuf,
    model: Option<String>,
    /// The model the program started with: what "Default model" goes back to.
    default_model: Option<String>,
    rights: Rights,
    check: Check,
    /// Messages that wait until the extension is confirmed.
    waiting: Vec<String>,
    stopped_early: bool,
    next: u64,
    pending: HashMap<String, Cmd>,
    open: HashMap<String, Open>,
    started: HashMap<String, Started>,
    running: bool,
    interrupted: bool,
    had_text: bool,
    /// A block of thoughts was announced.
    thinking: bool,
    /// The model is asked again after a failure: the next `agent_start` goes on.
    retrying: bool,
    /// The text of the last message if it ended in an error.
    failure: Option<String>,
}

impl Notagent {
    /// `None`: a scripted session.
    pub(crate) fn new(options: Option<StartOptions>) -> Self {
        let (folder, model, rights) = match options {
            Some(options) => (options.folder, options.model, options.rights),
            None => (PathBuf::from("/vault"), None, Rights::AskFirst),
        };
        Notagent {
            folder,
            model: model.filter(|model| !model.is_empty()),
            default_model: None,
            rights,
            check: Check::Waiting,
            waiting: Vec::new(),
            stopped_early: false,
            next: 0,
            pending: HashMap::new(),
            open: HashMap::new(),
            started: HashMap::new(),
            running: false,
            interrupted: false,
            had_text: false,
            thinking: false,
            retrying: false,
            failure: None,
        }
    }

    fn command(&mut self, body: Value) -> (String, String) {
        self.next += 1;
        let id = self.next.to_string();
        let mut body = body;
        if let Some(object) = body.as_object_mut() {
            object.insert("id".to_owned(), id.clone().into());
        }
        (id, body.to_string())
    }

    fn prompt(&mut self, text: &str) -> String {
        self.running = true;
        self.interrupted = false;
        self.had_text = false;
        self.thinking = false;
        self.retrying = false;
        // A message that begins with `/` would be a command of the program.
        let message = if text.starts_with('/') { format!(" {text}") } else { text.to_owned() };
        let (id, line) = self.command(json!({"type": "prompt", "message": message}));
        self.pending.insert(id, Cmd::Prompt);
        line
    }

    fn rights_line(&mut self) -> String {
        let mode = if self.rights == Rights::EditFreely { "edit" } else { "ask" };
        self.command(json!({"type": "prompt", "message": format!("/olivine-rights {mode}")})).1
    }

    /// `provider/id` split at the first `/`.
    fn model_line(&mut self, model: &str) -> Option<String> {
        let (provider, id) = model.split_once('/')?;
        Some(self.command(json!({"type": "set_model", "provider": provider, "modelId": id})).1)
    }

    fn path(&self, path: &str) -> PathBuf {
        self.folder.join(path)
    }

    /// The path an `edit` or `write` names.
    fn named(&self, tool: &str, input: &Value) -> Option<PathBuf> {
        matches!(tool, "edit" | "write").then(|| input.get("path")?.as_str().map(|path| self.path(path))).flatten()
    }

    fn step(&self, tool: &str, args: &Value) -> StepKind {
        let field = |key: &str| text(args, key);
        match tool {
            "read" => StepKind::Read(self.path(&field("path"))),
            "edit" => StepKind::Edit(self.path(&field("path"))),
            "write" => StepKind::Write(self.path(&field("path"))),
            "grep" | "find" | "ls" => {
                let search = [field("pattern"), field("path")].into_iter().find(|text| !text.is_empty());
                StepKind::Search(search.unwrap_or_else(|| ".".to_owned()))
            }
            "bash" | "powershell" => StepKind::Run(field("command")),
            other => StepKind::Other(other.to_owned()),
        }
    }

    /// The extension is confirmed: the wanted model and rights, then the messages that waited.
    fn passed(&mut self, events: &mut Vec<Event>, writes: &mut Vec<String>) {
        self.check = Check::Passed;
        if let Some(line) = self.model.clone().and_then(|model| self.model_line(&model)) {
            writes.push(line);
        }
        writes.push(self.rights_line());
        let waiting = std::mem::take(&mut self.waiting);
        if self.stopped_early {
            self.stopped_early = false;
            if !waiting.is_empty() {
                events.push(Event::TurnEnded(TurnEnd::Stopped));
            }
            return;
        }
        for text in waiting {
            writes.push(self.prompt(&text));
        }
    }

    /// The extension did not load or failed: nothing may be sent any more.
    fn fail(&mut self, events: &mut Vec<Event>, writes: &mut Vec<String>) {
        if self.check == Check::Failed {
            return;
        }
        let turn = self.running || !self.waiting.is_empty();
        if self.running {
            // Its `agent_settled` is no turn end of ours: `running` is false then.
            writes.push(self.command(json!({"type": "abort"})).1);
        }
        self.check = Check::Failed;
        self.waiting.clear();
        self.running = false;
        self.open.clear();
        if turn {
            events.push(Event::TurnEnded(TurnEnd::Failed(NOT_LOADED.to_owned())));
        }
    }

    fn response(&mut self, line: &Value, events: &mut Vec<Event>, writes: &mut Vec<String>) {
        let ok = line.get("success").and_then(Value::as_bool).unwrap_or(false);
        let data = line.get("data").unwrap_or(&Value::Null);
        match (self.pending.remove(&text(line, "id")), text(line, "command").as_str()) {
            (Some(Cmd::Refuse), _) => events.push(Event::TurnEnded(TurnEnd::Failed(NOT_LOADED.to_owned()))),
            (Some(Cmd::Prompt), _) if !ok => {
                self.running = false;
                let error = text(line, "error");
                let error = if error.is_empty() { "The turn failed".to_owned() } else { error };
                events.push(Event::TurnEnded(TurnEnd::Failed(error)));
            }
            (_, "get_state") if ok => {
                let model = data.get("model").unwrap_or(&Value::Null);
                let (provider, id) = (text(model, "provider"), text(model, "id"));
                if !provider.is_empty() && !id.is_empty() {
                    self.default_model = Some(format!("{provider}/{id}"));
                }
                let session = text(data, "sessionId");
                if !session.is_empty() {
                    events.push(Event::Started { session });
                }
            }
            (_, "get_commands") if self.check == Check::Waiting => {
                let found = |command: &&Value| {
                    text(command, "name") == "olivine-rights" && text(command, "source") == "extension"
                };
                let commands = data.get("commands").and_then(Value::as_array);
                if ok && commands.is_some_and(|commands| commands.iter().any(|command| found(&command))) {
                    self.passed(events, writes);
                } else {
                    self.fail(events, writes);
                }
            }
            (_, "get_available_models") if ok => {
                let models = data.get("models").and_then(Value::as_array).into_iter().flatten();
                let models = models
                    .map(|model| Model {
                        id: format!("{}/{}", text(model, "provider"), text(model, "id")),
                        name: text(model, "name"),
                    })
                    .filter(|model| !model.name.is_empty())
                    .collect();
                events.push(Event::Models(models));
            }
            (_, "get_session_stats") if ok => {
                if let Some(percent) = data.pointer("/contextUsage/percent").and_then(Value::as_f64) {
                    events.push(Event::Context { percent: percent.clamp(0., 100.).round() as u8 });
                }
            }
            _ => {}
        }
    }

    fn ui(&mut self, line: &Value, file: ReadFile<'_>, events: &mut Vec<Event>) {
        let id = text(line, "id");
        if id.is_empty() {
            return;
        }
        let (title, message) = (text(line, "title"), text(line, "message"));
        let request = match text(line, "method").as_str() {
            "confirm" if title == APPROVAL => {
                let (ask, step) = self.approval(&title, &message, file);
                self.open.insert(id.clone(), Open::Confirm(step.clone()));
                Request { id, step, ask }
            }
            "confirm" => {
                self.open.insert(id.clone(), Open::Confirm(None));
                Request { id, step: None, ask: Ask::Other { name: title, detail: message } }
            }
            "select" => {
                let options = line.get("options").and_then(Value::as_array).into_iter().flatten();
                let options = options
                    .filter_map(Value::as_str)
                    .map(|label| QuestionOption { label: label.to_owned(), description: String::new() })
                    .collect();
                self.open.insert(id.clone(), Open::Select);
                let question = Question { text: title, header: String::new(), options, many: false };
                Request { id, step: None, ask: Ask::Questions(vec![question]) }
            }
            "input" | "editor" => {
                self.open.insert(id.clone(), Open::Input);
                let hint = [text(line, "placeholder"), text(line, "prefill")].into_iter().find(|hint| !hint.is_empty());
                let text = match hint {
                    Some(hint) => format!("{title}\n\n{hint}"),
                    None => title,
                };
                let question = Question { text, header: String::new(), options: Vec::new(), many: false };
                Request { id, step: None, ask: Ask::Questions(vec![question]) }
            }
            "notify" => {
                if !message.is_empty() {
                    events.push(Event::Notice(message));
                }
                return;
            }
            // Status line, widgets, the terminal's title and the text of its input field: nothing of them is shown
            // here, and none waits for an answer.
            "setStatus" | "setWidget" | "setTitle" | "set_editor_text" => return,
            _ => return,
        };
        events.push(Event::Asks(request));
    }

    /// What the extension asks about: the call as a `Change`, a command, or the raw input.
    fn approval(&self, title: &str, message: &str, file: ReadFile<'_>) -> (Ask, Option<String>) {
        let call: Value = serde_json::from_str(message).unwrap_or(Value::Null);
        let (tool, input) = (text(&call, "tool"), call.get("input").unwrap_or(&Value::Null));
        let step = Some(text(&call, "id")).filter(|id| !id.is_empty());
        let ask = match tool.as_str() {
            "edit" | "write" => self.proposed(step.as_deref().unwrap_or_default(), &tool, input, file).map(Ask::Change),
            "bash" | "powershell" => {
                Some(Ask::Run { command: text(input, "command"), note: text(input, "description") })
            }
            _ => None,
        };
        let ask = ask.unwrap_or_else(|| {
            let detail = if input.is_null() {
                message.to_owned()
            } else {
                serde_json::to_string_pretty(input).unwrap_or_default()
            };
            Ask::Other { name: if tool.is_empty() { title.to_owned() } else { tool }, detail }
        });
        (ask, step)
    }

    /// The file as it would be after the call. `None`: the edits do not fit, there is nothing to show.
    fn proposed(&self, step: &str, tool: &str, input: &Value, file: ReadFile<'_>) -> Option<Change> {
        let path = self.named(tool, input)?;
        let before = match self.started.get(step) {
            Some(started) => started.before.clone(),
            None => file(&path),
        };
        let after = if tool == "write" {
            input.get("content")?.as_str()?.to_owned()
        } else {
            edited(before.as_deref()?, input)?
        };
        Some(Change { path, before, after: Some(after) })
    }

    /// The text of a message of the program; `Some` if it ended in an error.
    fn record(&mut self, message: Option<&Value>) {
        let Some(message) = message.filter(|message| text(message, "role") == "assistant") else { return };
        self.failure = (text(message, "stopReason") == "error").then(|| {
            let error = text(message, "errorMessage");
            if !error.is_empty() {
                return error;
            }
            let blocks = message.get("content").and_then(Value::as_array).into_iter().flatten();
            let said: String = blocks.map(|block| text(block, "text")).collect();
            if said.trim().is_empty() { "The turn failed".to_owned() } else { said.trim().to_owned() }
        });
    }

    fn settled(&mut self, line: &Value, events: &mut Vec<Event>, writes: &mut Vec<String>) {
        // No message of ours runs: a compaction outside a turn, or the turn was already ended.
        if !self.running {
            return;
        }
        let aborted = line.get("aborted").and_then(Value::as_bool).unwrap_or(false);
        let end = match self.failure.take() {
            _ if aborted => TurnEnd::Stopped,
            Some(_) if self.interrupted => TurnEnd::Stopped,
            Some(error) => TurnEnd::Failed(error),
            None => TurnEnd::Done,
        };
        self.running = false;
        self.interrupted = false;
        self.had_text = false;
        self.open.clear();
        self.started.clear();
        events.push(Event::TurnEnded(end));
        writes.push(self.command(json!({"type": "get_session_stats"})).1);
    }
}

impl Driver for Notagent {
    fn open(&mut self) -> Vec<String> {
        ["get_state", "get_commands", "get_available_models"]
            .into_iter()
            .map(|command| self.command(json!({"type": command})).1)
            .collect()
    }

    fn user(&mut self, text: &str) -> Vec<String> {
        match self.check {
            Check::Passed => vec![self.prompt(text)],
            Check::Waiting => {
                self.waiting.push(text.to_owned());
                Vec::new()
            }
            Check::Failed => {
                let (id, line) = self.command(json!({"type": "get_state"}));
                self.pending.insert(id, Cmd::Refuse);
                vec![line]
            }
        }
    }

    fn answer(&mut self, request: &str, answer: Answer) -> Vec<String> {
        let Some(open) = self.open.remove(request) else { return Vec::new() };
        let line = match (open, answer) {
            (Open::Confirm(_), answer) => {
                json!({"type": "extension_ui_response", "id": request, "confirmed": answer == Answer::Allow})
                    .to_string()
            }
            (Open::Select | Open::Input, Answer::Answers(lists)) => {
                match lists.into_iter().next().and_then(|list| list.into_iter().next()) {
                    Some(value) => json!({"type": "extension_ui_response", "id": request, "value": value}).to_string(),
                    None => cancelled(request),
                }
            }
            _ => cancelled(request),
        };
        vec![line]
    }

    fn stop(&mut self) -> Vec<String> {
        match self.check {
            Check::Waiting => {
                self.stopped_early = true;
                Vec::new()
            }
            Check::Failed => Vec::new(),
            Check::Passed => {
                self.interrupted = true;
                vec![self.command(json!({"type": "abort"})).1]
            }
        }
    }

    fn set_rights(&mut self, rights: Rights) -> Vec<String> {
        self.rights = rights;
        if self.check == Check::Passed { vec![self.rights_line()] } else { Vec::new() }
    }

    fn set_model(&mut self, model: Option<&str>) -> Vec<String> {
        self.model = model.filter(|model| !model.is_empty()).map(str::to_owned);
        if self.check != Check::Passed {
            return Vec::new();
        }
        let wanted = self.model.clone().or_else(|| self.default_model.clone());
        wanted.and_then(|model| self.model_line(&model)).into_iter().collect()
    }

    fn files(&self, line: &Value) -> Vec<PathBuf> {
        let path = match text(line, "type").as_str() {
            "tool_execution_start" => self.named(&text(line, "toolName"), line.get("args").unwrap_or(&Value::Null)),
            "tool_execution_end" => self.started.get(&text(line, "toolCallId")).map(|started| started.path.clone()),
            "extension_ui_request" if text(line, "title") == APPROVAL => {
                let call: Value = serde_json::from_str(&text(line, "message")).unwrap_or(Value::Null);
                self.named(&text(&call, "tool"), call.get("input").unwrap_or(&Value::Null))
            }
            _ => None,
        };
        path.into_iter().collect()
    }

    fn read(&mut self, line: &Value, file: ReadFile<'_>) -> (Vec<Event>, Vec<String>) {
        let (mut events, mut writes) = (Vec::new(), Vec::new());
        let kind = text(line, "type");
        // A line of a helper: its text and thoughts change nothing, its steps are shown.
        if line.get("parentToolCallId").is_some_and(|parent| !parent.is_null()) && !kind.starts_with("tool_execution_")
        {
            return (events, writes);
        }
        match kind.as_str() {
            "response" => self.response(line, &mut events, &mut writes),
            "extension_ui_request" => self.ui(line, file, &mut events),
            // Another extension of the user may fail; without ours nothing would ask.
            "extension_error" if ours(&text(line, "extensionPath")) => self.fail(&mut events, &mut writes),
            "agent_start" => {
                self.failure = None;
                if std::mem::take(&mut self.retrying) {
                    events.push(Event::Doing(Doing::Waiting));
                }
            }
            "auto_retry_start" | "summarization_retry_scheduled" => {
                self.retrying = true;
                let number = |key: &str| line.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
                events.push(Event::Doing(Doing::Retry {
                    attempt: number("attempt").unwrap_or_default(),
                    of: number("maxAttempts").unwrap_or_default(),
                    reason: text(line, "errorMessage"),
                }));
            }
            "auto_retry_end" | "summarization_retry_finished" => {
                self.retrying = false;
                events.push(Event::Doing(Doing::Waiting));
            }
            "compaction_start" => events.push(Event::Doing(Doing::Compacting)),
            "compaction_end" => {
                events.push(Event::Doing(Doing::Waiting));
                let error = text(line, "errorMessage");
                if !error.is_empty() {
                    events.push(Event::Notice(error));
                }
            }
            // The program's own queue (we keep ours and never queue there), a saved entry of the session (its content
            // came as messages already), the session's name (the conversation has its title), the thinking level
            // (not set from here yet), and the output of a user's `!` command (we send none): nothing to tell.
            "queue_update"
            | "entry_appended"
            | "session_info_changed"
            | "thinking_level_changed"
            | "bash_execution_update" => {}
            "message_update" => {
                let update = line.get("assistantMessageEvent").unwrap_or(&Value::Null);
                match text(update, "type").as_str() {
                    "thinking_start" | "thinking_delta" if !self.thinking => {
                        self.thinking = true;
                        events.push(Event::Doing(Doing::Thinking));
                    }
                    "thinking_end" => self.thinking = false,
                    "toolcall_start" => events.push(Event::Doing(Doing::Working)),
                    "text_start" if self.had_text => events.push(Event::TextBreak),
                    "text_delta" => {
                        let piece = text(update, "delta");
                        if !piece.is_empty() {
                            self.had_text = true;
                            events.push(Event::Text(piece));
                        }
                    }
                    "error" => self.record(update.get("error")),
                    _ => {}
                }
            }
            "message_end" | "turn_end" => self.record(line.get("message")),
            "agent_end" => {
                self.record(line.get("messages").and_then(Value::as_array).and_then(|messages| messages.last()))
            }
            "tool_execution_start" => {
                let (id, tool) = (text(line, "toolCallId"), text(line, "toolName"));
                let step = self.step(&tool, line.get("args").unwrap_or(&Value::Null));
                if let StepKind::Edit(path) | StepKind::Write(path) = &step {
                    self.started.insert(id.clone(), Started { path: path.clone(), before: file(path) });
                }
                events.push(Event::Step { id, step });
            }
            "tool_execution_update" => events.extend(output(line, "partialResult", false)),
            "tool_execution_end" => {
                let id = text(line, "toolCallId");
                let ok = !line.get("isError").and_then(Value::as_bool).unwrap_or(false);
                events.extend(output(line, "result", !ok));
                let started = self.started.remove(&id);
                let change = started.filter(|_| ok).and_then(|started| {
                    let after = file(&started.path)?;
                    Some(Change { path: started.path, before: started.before, after: Some(after) })
                });
                // A request of this step that is still open was refused by the program itself, as on a stop.
                let stale: Vec<String> = self
                    .open
                    .iter()
                    .filter(|(_, open)| matches!(open, Open::Confirm(Some(step)) if *step == id))
                    .map(|(request, _)| request.clone())
                    .collect();
                for id in stale {
                    self.open.remove(&id);
                    events.push(Event::Withdrawn { id });
                }
                events.push(Event::StepDone { id, ok, change });
            }
            "agent_settled" => self.settled(line, &mut events, &mut writes),
            _ => {}
        }
        (events, writes)
    }
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// Whether an error names our extension, or none.
fn ours(path: &str) -> bool {
    Path::new(path).file_name().is_none_or(|name| name == EXTENSION_FILE)
}

/// What a tool wrote, from the `content` blocks of the type `text` of `key`. Reading and editing tools have an
/// output only when they failed: the error.
fn output(line: &Value, key: &str, failed: bool) -> Option<Event> {
    if !failed && matches!(text(line, "toolName").as_str(), "read" | "grep" | "find" | "ls" | "edit" | "write") {
        return None;
    }
    let blocks = line.get(key)?.get("content")?.as_array()?;
    let said: String =
        blocks.iter().filter(|block| text(block, "type") == "text").map(|block| text(block, "text")).collect();
    let said = tail(&plain(&said));
    (!said.is_empty()).then(|| Event::Output { id: text(line, "toolCallId"), text: said })
}

/// The text without the control sequences of a terminal: escape sequences (CSI, OSC and the short ones) and every
/// other control character but line feed and tab.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI: parameters up to a final byte from `@` to `~`.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC, DCS and the like: up to BEL or ESC `\`.
                Some(']' | 'P' | '_' | '^' | 'X') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// At most `OUTPUT_MAX` bytes from the end, cut at the start of a character.
fn tail(text: &str) -> String {
    let start = text.len().saturating_sub(OUTPUT_MAX);
    let start = (start..text.len()).find(|at| text.is_char_boundary(*at)).unwrap_or(text.len());
    text.get(start..).unwrap_or_default().to_owned()
}

fn cancelled(id: &str) -> String {
    json!({"type": "extension_ui_response", "id": id, "cancelled": true}).to_string()
}

/// The text after the edits of an `edit` call, applied as the program does: every `oldText` is looked for in the
/// original text, occurs exactly once, and no two overlap. `None`: the edits do not fit.
fn edited(before: &str, input: &Value) -> Option<String> {
    let edits = input.get("edits")?.as_array().filter(|edits| !edits.is_empty())?;
    let crlf = before.contains("\r\n");
    let fit = |text: &str| if crlf && !text.contains('\r') { text.replace('\n', "\r\n") } else { text.to_owned() };
    let mut found = Vec::new();
    for edit in edits {
        let old = fit(edit.get("oldText")?.as_str()?);
        let new = fit(edit.get("newText")?.as_str()?);
        let mut at = before.match_indices(old.as_str()).map(|(start, _)| start);
        let start = at.next().filter(|_| !old.is_empty())?;
        if at.next().is_some() {
            return None;
        }
        found.push((start, start + old.len(), new));
    }
    found.sort_by_key(|(start, ..)| *start);
    let (mut out, mut at) = (String::new(), 0);
    for (start, end, new) in found {
        out.push_str(before.get(at..start)?);
        out.push_str(&new);
        at = end;
    }
    out.push_str(before.get(at..)?);
    Some(out)
}

#[cfg(test)]
#[path = "notagent_tests.rs"]
mod tests;
