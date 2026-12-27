//! Codex: the pure translation between the JSON-RPC lines of `codex app-server` and our events and actions.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::claude::{SYSTEM_PROMPT, output_text};
use crate::driver::{Driver, ReadFile};
use crate::picture;
use crate::{
    Answer, Ask, Change, Doing, Event, Image, Model, Question, QuestionOption, Request, Rights, StartOptions, StepKind,
    TurnEnd,
};

/// A security rule: every thread and every turn names it, so that no configuration file decides.
const APPROVAL: &str = "on-request";

pub(crate) fn args() -> Vec<String> {
    vec!["app-server".to_owned()]
}

/// What we are waiting for from the program, by the id of our request.
enum Pending {
    Initialize,
    Models,
    Thread,
    Turn,
    Interrupt,
    /// The text of a message sent into the running turn.
    Steer(String),
    Compact,
}

/// What waits for the thread or for the running turn to end.
enum Waiting {
    /// A message: its text and the paths of its pictures.
    Message(String, Vec<PathBuf>),
    Compact,
}

/// The reasoning efforts of a model of `model/list`.
struct Efforts {
    id: String,
    default: bool,
    levels: Vec<String>,
    /// `defaultReasoningEffort`.
    own: String,
}

/// A request of the program that waits for the user.
enum Open {
    Approval,
    /// The ids of the questions.
    Questions(Vec<String>),
}

/// One file of a `fileChange` item.
struct File {
    path: PathBuf,
    kind: String,
    moved: Option<PathBuf>,
    diff: String,
    /// The text on disk when the item started, before the program writes.
    before: Option<String>,
}

/// What a line of the program means: events for the window, lines to write back.
#[derive(Default)]
struct Out {
    events: Vec<Event>,
    lines: Vec<String>,
}

/// Up to this length the output of a command goes out whole with every piece, in bytes.
const WHOLE_EACH_TIME: usize = 64 * 1024;

/// What a command has written so far, and how much of it went out.
#[derive(Default)]
struct Written {
    text: String,
    sent: usize,
}

impl Written {
    /// The whole text when a part of it did not go out yet.
    fn rest(self) -> Option<String> {
        (self.sent < self.text.len()).then_some(self.text)
    }
}

pub(crate) struct Codex {
    folder: PathBuf,
    model: Option<String>,
    rights: Rights,
    resume: Option<String>,
    next: u64,
    pending: HashMap<u64, Pending>,
    /// `initialize` is answered.
    ready: bool,
    thread: Option<String>,
    thread_asked: bool,
    /// The model of the thread, for "Default model".
    default_model: Option<String>,
    /// The model the next turn runs with unless a turn names another one.
    current_model: Option<String>,
    /// Messages that wait for the thread or the turn: text and the paths of pictures.
    waiting: VecDeque<Waiting>,
    running: bool,
    turn: Option<String>,
    stop_wanted: bool,
    /// Requests that wait for the user: the id as the program wrote it.
    open: HashMap<String, (Value, Open)>,
    /// The files of the `fileChange` items that run, until they end.
    changes: HashMap<String, Vec<File>>,
    had_text: bool,
    /// `Thinking` was sent for the reasoning that runs.
    thinking: bool,
    /// A retry was shown: the next item is `Waiting` unless it names a state.
    retrying: bool,
    /// The retries of this turn, for a message that does not count them.
    tries: u32,
    /// What the commands that run have written so far, by item id.
    outputs: HashMap<String, Written>,
    /// The chosen effort; `None`: the model's own.
    effort: Option<String>,
    /// A turn named an effort: it stays for the turns after it until another names the model's own.
    effort_named: bool,
    efforts: Vec<Efforts>,
}

impl Codex {
    /// `options`: `None` in a scripted session.
    pub(crate) fn new(options: Option<StartOptions>) -> Self {
        let (folder, model, effort, rights, resume) = match options {
            Some(options) => (
                options.folder,
                options.model.filter(|model| !model.is_empty()),
                options.effort.filter(|effort| !effort.is_empty()),
                options.rights,
                options.resume,
            ),
            None => (PathBuf::from("/vault"), None, None, Rights::AskFirst, None),
        };
        Codex {
            folder,
            model,
            rights,
            resume,
            next: 0,
            pending: HashMap::new(),
            ready: false,
            thread: None,
            thread_asked: false,
            default_model: None,
            current_model: None,
            waiting: VecDeque::new(),
            running: false,
            turn: None,
            stop_wanted: false,
            open: HashMap::new(),
            changes: HashMap::new(),
            had_text: false,
            thinking: false,
            retrying: false,
            tries: 0,
            outputs: HashMap::new(),
            effort,
            effort_named: false,
            efforts: Vec::new(),
        }
    }

    /// The efforts of the chosen model, or of the default one.
    fn model_efforts(&self) -> Option<&Efforts> {
        match &self.model {
            Some(model) => self.efforts.iter().find(|efforts| &efforts.id == model),
            None => self.efforts.iter().find(|efforts| efforts.default),
        }
    }

    fn request(&mut self, method: &str, params: Value, pending: Pending) -> String {
        self.next += 1;
        self.pending.insert(self.next, pending);
        json!({"id": self.next, "method": method, "params": params}).to_string()
    }

    /// Who answers what leaves the sandbox: the user, or with "Auto" a reviewer of Codex. Always named, as the policy.
    fn reviewer(&self) -> &'static str {
        if self.rights == Rights::Auto { "auto_review" } else { "user" }
    }

    fn thread_request(&mut self) -> String {
        self.thread_asked = true;
        let mut params = json!({
            "cwd": olivin_core::plain_path(&self.folder).to_string_lossy(),
            "approvalPolicy": APPROVAL,
            "sandbox": match self.rights {
                Rights::AskFirst => "read-only",
                Rights::EditFreely | Rights::Auto => "workspace-write",
            },
            "approvalsReviewer": self.reviewer(),
            "developerInstructions": SYSTEM_PROMPT.as_str(),
        });
        let resume = self.resume.clone();
        if let Some(object) = params.as_object_mut() {
            if let Some(model) = &self.model {
                object.insert("model".to_owned(), json!(model));
            }
            if let Some(thread) = &resume {
                object.insert("threadId".to_owned(), json!(thread));
            }
        }
        self.request(if resume.is_some() { "thread/resume" } else { "thread/start" }, params, Pending::Thread)
    }

    /// Sends the next waiting message, or the compaction, when the thread is there and no turn runs.
    fn start_turn(&mut self, out: &mut Out) {
        let (Some(thread), false) = (self.thread.clone(), self.running) else { return };
        let (text, images) = match self.waiting.pop_front() {
            None => return,
            Some(Waiting::Message(text, images)) => (text, images),
            // A turn without a message: `turn/started`, a `contextCompaction` item, `turn/completed`.
            Some(Waiting::Compact) => {
                self.running = true;
                let line = self.request("thread/compact/start", json!({"threadId": thread}), Pending::Compact);
                out.lines.push(line);
                return;
            }
        };
        let mut params = json!({
            "threadId": thread,
            "input": input(&text, &images),
            "approvalPolicy": APPROVAL,
            "sandboxPolicy": match self.rights {
                Rights::AskFirst => json!({"type": "readOnly", "networkAccess": false}),
                Rights::EditFreely | Rights::Auto => json!({"type": "workspaceWrite", "networkAccess": false}),
            },
            "approvalsReviewer": self.reviewer(),
        });
        // "Default model" is the one the thread started with; a turn names a model only when it changes.
        let wanted = self.model.clone().or_else(|| self.default_model.clone());
        if let (Some(model), Some(object)) = (wanted.clone(), params.as_object_mut())
            && wanted != self.current_model
        {
            object.insert("model".to_owned(), json!(model));
            self.current_model = wanted;
        }
        let effort = match &self.effort {
            Some(effort) => Some(effort.clone()),
            // Back to the model's own: named once, because the effort of a turn stays for the turns after it.
            None if self.effort_named => self.model_efforts().map(|efforts| efforts.own.clone()),
            None => None,
        };
        self.effort_named = self.effort.is_some();
        if let (Some(effort), Some(object)) = (effort, params.as_object_mut()) {
            object.insert("effort".to_owned(), json!(effort));
        }
        self.running = true;
        let line = self.request("turn/start", params, Pending::Turn);
        out.lines.push(line);
    }

    /// The next waiting turn goes out, or the thread is asked for first.
    fn send_waiting(&mut self) -> Vec<String> {
        let mut out = Out::default();
        if self.thread.is_some() {
            self.start_turn(&mut out);
        } else if self.ready && !self.thread_asked {
            out.lines.push(self.thread_request());
        }
        out.lines
    }

    /// The turn id is known: an interrupt that waited can go out.
    fn turn_known(&mut self, turn: &str, out: &mut Out) {
        self.turn = Some(turn.to_owned());
        if self.stop_wanted
            && let Some(thread) = self.thread.clone()
        {
            self.stop_wanted = false;
            let line = self.request("turn/interrupt", json!({"threadId": thread, "turnId": turn}), Pending::Interrupt);
            out.lines.push(line);
        }
    }

    fn end_turn(&mut self, end: TurnEnd, out: &mut Out) {
        self.running = false;
        self.turn = None;
        self.stop_wanted = false;
        self.had_text = false;
        self.thinking = false;
        self.retrying = false;
        self.tries = 0;
        self.open.clear();
        self.changes.clear();
        for (id, written) in std::mem::take(&mut self.outputs) {
            if let Some(text) = written.rest() {
                out.events.push(Event::Output { id, text: output_text(&text) });
            }
        }
        out.events.push(Event::TurnEnded(end));
    }

    /// An error answer to `thread/start`, `thread/resume` or `turn/start`.
    fn fail(&mut self, error: &Value, out: &mut Out) {
        let message = text(error, "message");
        self.thread_asked = false;
        self.waiting.clear();
        self.end_turn(TurnEnd::Failed(if message.is_empty() { "The turn failed".to_owned() } else { message }), out);
    }

    fn response(&mut self, id: u64, line: &Value, out: &mut Out) {
        let Some(pending) = self.pending.remove(&id) else { return };
        let error = line.get("error");
        let result = line.get("result").unwrap_or(&Value::Null);
        match pending {
            Pending::Initialize => {
                if let Some(error) = error {
                    return self.fail(error, out);
                }
                self.ready = true;
                out.lines.push(json!({"method": "initialized"}).to_string());
                out.lines.push(self.request("model/list", json!({}), Pending::Models));
                if !self.thread_asked {
                    out.lines.push(self.thread_request());
                }
            }
            Pending::Models => {
                let models: Vec<&Value> = result.get("data").and_then(Value::as_array).into_iter().flatten().collect();
                self.efforts = models
                    .iter()
                    .map(|model| Efforts {
                        id: text(model, "id"),
                        default: model.get("isDefault").and_then(Value::as_bool) == Some(true),
                        levels: model
                            .get("supportedReasoningEfforts")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .map(|option| text(option, "reasoningEffort"))
                            // `persistent` is no amount of thinking.
                            .filter(|level| !level.is_empty() && level != "persistent")
                            .collect(),
                        own: text(model, "defaultReasoningEffort"),
                    })
                    .collect();
                if self.default_model.is_none() {
                    self.default_model = models
                        .iter()
                        .find(|model| model.get("isDefault").and_then(Value::as_bool) == Some(true))
                        .map(|model| text(model, "id"));
                }
                out.events.push(Event::Models(
                    models
                        .iter()
                        .map(|model| {
                            let id = text(model, "id");
                            let name = text(model, "displayName");
                            Model { name: if name.is_empty() { id.clone() } else { name }, id }
                        })
                        .filter(|model| !model.id.is_empty())
                        .collect(),
                ));
                out.events.push(Event::Efforts(self.model_efforts().map(|e| e.levels.clone()).unwrap_or_default()));
            }
            Pending::Thread => {
                if let Some(error) = error {
                    return self.fail(error, out);
                }
                let session = text(result.get("thread").unwrap_or(&Value::Null), "id");
                if session.is_empty() {
                    return self.fail(&json!({"message": "The thread has no id"}), out);
                }
                let model = text(result, "model");
                if !model.is_empty() {
                    if self.model.is_none() {
                        self.default_model = Some(model.clone());
                    }
                    self.current_model = Some(model);
                }
                self.thread = Some(session.clone());
                self.thread_asked = false;
                out.events.push(Event::Started { session });
                self.start_turn(out);
            }
            Pending::Turn => {
                if let Some(error) = error {
                    return self.fail(error, out);
                }
                let turn = text(result.get("turn").unwrap_or(&Value::Null), "id");
                if !turn.is_empty() && self.running {
                    self.turn_known(&turn, out);
                }
            }
            Pending::Interrupt => {}
            Pending::Steer(steered) => {
                if let Some(error) = error {
                    let message = text(error, "message");
                    out.events.push(Event::Notice(format!(
                        "The message did not reach the running turn: {message}\n\n{steered}"
                    )));
                }
            }
            // A compaction that does not start has no `turn/completed`: its turn ends here.
            Pending::Compact => {
                if let Some(error) = error
                    && self.running
                {
                    let message = text(error, "message");
                    let message = if message.is_empty() { "The compaction failed".to_owned() } else { message };
                    self.end_turn(TurnEnd::Failed(message), out);
                    self.start_turn(out);
                }
            }
        }
    }

    /// A request of the program: command, file change, question; everything else is refused at once.
    fn server_request(&mut self, method: &str, id: &Value, params: &Value, out: &mut Out) {
        let step = Some(text(params, "itemId")).filter(|item| !item.is_empty());
        let ask = match method {
            "item/commandExecution/requestApproval" => {
                let reason = text(params, "reason");
                let host = params.pointer("/networkApprovalContext/host").and_then(Value::as_str);
                match (host, params.get("command").and_then(Value::as_str)) {
                    (Some(host), command) => {
                        let lines = [host, command.unwrap_or_default(), &reason];
                        let detail = lines.into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n");
                        Ask::Other { name: "the network".to_owned(), detail }
                    }
                    (None, Some(command)) => Ask::Run { command: unwrapped(command).to_owned(), note: reason },
                    // Nobody can judge a command that is not named.
                    (None, None) => {
                        out.lines.push(json!({"id": id, "result": {"decision": "decline"}}).to_string());
                        return;
                    }
                }
            }
            // Asks for a whole folder for the rest of the session: more than the change that is shown.
            "item/fileChange/requestApproval" if params.get("grantRoot").is_some_and(|root| !root.is_null()) => {
                out.lines.push(json!({"id": id, "result": {"decision": "decline"}}).to_string());
                return;
            }
            "item/fileChange/requestApproval" => self.file_ask(step.as_deref().unwrap_or_default()),
            "item/tool/requestUserInput" => {
                let questions: Vec<&Value> =
                    params.get("questions").and_then(Value::as_array).into_iter().flatten().collect();
                self.open.insert(
                    id_text(id),
                    (id.clone(), Open::Questions(questions.iter().map(|q| text(q, "id")).collect())),
                );
                let questions = questions.iter().map(|question| Question {
                    text: text(question, "question"),
                    header: text(question, "header"),
                    options: question
                        .get("options")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .map(|option| QuestionOption {
                            label: text(option, "label"),
                            description: text(option, "description"),
                        })
                        .collect(),
                    many: false,
                });
                out.events.push(Event::Asks(Request {
                    id: id_text(id),
                    step,
                    ask: Ask::Questions(questions.collect()),
                }));
                return;
            }
            "mcpServer/elicitation/request" => {
                out.lines.push(json!({"id": id, "result": {"action": "decline"}}).to_string());
                return;
            }
            _ => {
                let error = json!({"code": -32601, "message": "Olivine does not support this request"});
                out.lines.push(json!({"id": id, "error": error}).to_string());
                return;
            }
        };
        self.open.insert(id_text(id), (id.clone(), Open::Approval));
        out.events.push(Event::Asks(Request { id: id_text(id), step, ask }));
    }

    /// The change a file change item asks for: its only file, or every path with its diff.
    fn file_ask(&self, item: &str) -> Ask {
        let files = self.changes.get(item).map(Vec::as_slice).unwrap_or_default();
        if let [file] = files
            && let Some(change) = change(file)
        {
            return Ask::Change(change);
        }
        let one = |file: &File| {
            let moved = file.moved.as_ref().map(|path| format!(" to {}", path.display())).unwrap_or_default();
            format!("{} {}{moved}\n{}", file.kind, file.path.display(), file.diff.trim_end())
        };
        let detail = files.iter().map(one).collect::<Vec<_>>().join("\n\n");
        Ask::Other { name: "Change files".to_owned(), detail }
    }

    fn notification(&mut self, method: &str, params: &Value, file: ReadFile<'_>, out: &mut Out) {
        // What another thread (a helper of the program) does is not ours.
        if let (Some(mine), Some(theirs)) = (self.thread.as_deref(), params.get("threadId").and_then(Value::as_str))
            && mine != theirs
        {
            return;
        }
        let item = params.get("item").unwrap_or(&Value::Null);
        let goes_on = self.retrying && method.starts_with("item/");
        let start = out.events.len();
        match method {
            "turn/started" => {
                let turn = text(params.get("turn").unwrap_or(&Value::Null), "id");
                if self.turn.is_none() && !turn.is_empty() {
                    self.turn_known(&turn, out);
                }
            }
            "item/started" => self.item_started(item, file, out),
            "item/completed" => self.item_completed(item, out),
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" if !self.thinking => {
                self.thinking = true;
                out.events.push(Event::Doing(Doing::Thinking));
            }
            "item/commandExecution/outputDelta" => {
                let id = text(params, "itemId");
                let whole = self.outputs.entry(id.clone()).or_default();
                whole.text.push_str(&text(params, "delta"));
                // Every event holds the whole text: a long one goes out again once a sixteenth is new, the rest at
                // the end of the step.
                if whole.text.len() < WHOLE_EACH_TIME || whole.text.len() - whole.sent >= whole.text.len() / 16 {
                    whole.sent = whole.text.len();
                    out.events.push(Event::Output { id, text: output_text(&whole.text) });
                }
            }
            "error" if params.get("willRetry").and_then(Value::as_bool) == Some(true) => {
                let error = params.get("error").unwrap_or(&Value::Null);
                let message = text(error, "message");
                self.tries += 1;
                let (attempt, of) = counted(&message).unwrap_or((self.tries, 0));
                let details = text(error, "additionalDetails");
                let reason = if details.is_empty() { message } else { details };
                self.retrying = true;
                out.events.push(Event::Doing(Doing::Retry { attempt, of, reason }));
            }
            // The end of a compaction, in the older form.
            "thread/compacted" => out.events.push(Event::Doing(Doing::Waiting)),
            // A message for the user about this thread or the session. `configWarning` is about a file of the
            // computer, not the conversation: it is passed over.
            "warning" => {
                let message = text(params, "message");
                if !message.is_empty() {
                    out.events.push(Event::Notice(message));
                }
            }
            "item/agentMessage/delta" => {
                let piece = text(params, "delta");
                if !piece.is_empty() {
                    self.had_text = true;
                    out.events.push(Event::Text(piece));
                }
            }
            "thread/tokenUsage/updated" => {
                let usage = params.get("tokenUsage").unwrap_or(&Value::Null);
                let used = usage.pointer("/last/totalTokens").and_then(Value::as_f64);
                let window = usage.get("modelContextWindow").and_then(Value::as_f64);
                if let (Some(used), Some(window)) = (used, window)
                    && window > 0.
                {
                    out.events.push(Event::Context { percent: (used / window * 100.).clamp(0., 100.).round() as u8 });
                }
            }
            "turn/completed" => {
                let turn = params.get("turn").unwrap_or(&Value::Null);
                let end = match text(turn, "status").as_str() {
                    "completed" => TurnEnd::Done,
                    "interrupted" => TurnEnd::Stopped,
                    "failed" => {
                        let message = text(turn.get("error").unwrap_or(&Value::Null), "message");
                        TurnEnd::Failed(if message.is_empty() { "The turn failed".to_owned() } else { message })
                    }
                    _ => return,
                };
                self.end_turn(end, out);
                self.start_turn(out);
            }
            "serverRequest/resolved" => {
                let id = params.get("requestId").map(id_text).unwrap_or_default();
                if self.open.remove(&id).is_some() {
                    out.events.push(Event::Withdrawn { id });
                }
            }
            _ => {}
        }
        if goes_on {
            self.retrying = false;
            let named = out.events.iter().skip(start).any(|event| {
                matches!(event, Event::Doing(_) | Event::Text(_) | Event::Step { .. } | Event::TurnEnded(_))
            });
            if !named {
                out.events.insert(start, Event::Doing(Doing::Waiting));
            }
        }
    }

    fn item_started(&mut self, item: &Value, file: ReadFile<'_>, out: &mut Out) {
        let id = text(item, "id");
        let step = match text(item, "type").as_str() {
            "agentMessage" => {
                if self.had_text {
                    out.events.push(Event::TextBreak);
                }
                return;
            }
            "userMessage" | "hookPrompt" => return,
            "reasoning" => {
                self.thinking = true;
                out.events.push(Event::Doing(Doing::Thinking));
                return;
            }
            "contextCompaction" => {
                out.events.push(Event::Doing(Doing::Compacting));
                return;
            }
            "fileChange" => {
                let files = files_of(item, file);
                for (index, file) in files.iter().enumerate() {
                    let path = file.moved.clone().unwrap_or_else(|| file.path.clone());
                    let step = if file.kind == "add" { StepKind::Write(path) } else { StepKind::Edit(path) };
                    out.events.push(Event::Step { id: step_id(&id, index), step });
                }
                self.changes.insert(id, files);
                return;
            }
            _ => match plain_step(item) {
                Some(step) => step,
                None => {
                    out.events.push(Event::Doing(Doing::Working));
                    return;
                }
            },
        };
        out.events.push(Event::Step { id, step });
    }

    fn item_completed(&mut self, item: &Value, out: &mut Out) {
        let id = text(item, "id");
        let ok = !matches!(text(item, "status").as_str(), "declined" | "failed");
        match text(item, "type").as_str() {
            "fileChange" => {
                let files = self.changes.remove(&id).unwrap_or_else(|| files_of(item, &|_: &Path| None));
                for (index, file) in files.iter().enumerate() {
                    let change = if ok { change(file) } else { None };
                    out.events.push(Event::StepDone { id: step_id(&id, index), ok, change });
                }
            }
            "reasoning" => self.thinking = false,
            "contextCompaction" => out.events.push(Event::Doing(Doing::Waiting)),
            _ if plain_step(item).is_some() => {
                // The whole output is the last word; without it, what the pieces gave stays.
                let output = match text(item, "type").as_str() {
                    "commandExecution" => item.get("aggregatedOutput").and_then(Value::as_str).map(str::to_owned),
                    "mcpToolCall" => mcp_output(item),
                    _ => None,
                };
                let rest = self.outputs.remove(&id).and_then(Written::rest);
                if let Some(output) = output.filter(|output| !output.is_empty()).or(rest) {
                    out.events.push(Event::Output { id: id.clone(), text: output_text(&output) });
                }
                out.events.extend(pictures(item, &id));
                out.events.push(Event::StepDone { id, ok, change: None });
            }
            _ => {}
        }
    }
}

impl Driver for Codex {
    fn open(&mut self) -> Vec<String> {
        let info = json!({"name": "olivine", "title": "Olivine", "version": env!("CARGO_PKG_VERSION")});
        vec![self.request("initialize", json!({"clientInfo": info}), Pending::Initialize)]
    }

    fn user(&mut self, text: &str) -> Vec<String> {
        self.user_with(text, &[])
    }

    fn user_with(&mut self, text: &str, images: &[Image]) -> Vec<String> {
        // A path that is already absolute stays as it is.
        let paths = images.iter().map(|image| self.folder.join(&image.path)).collect();
        self.waiting.push_back(Waiting::Message(text.to_owned(), paths));
        self.send_waiting()
    }

    fn answer(&mut self, request: &str, answer: Answer) -> Vec<String> {
        let Some((id, open)) = self.open.remove(request) else { return Vec::new() };
        let result = match (open, answer) {
            (Open::Approval, Answer::Allow) => json!({"decision": "accept"}),
            (Open::Approval, _) => json!({"decision": "decline"}),
            (Open::Questions(ids), Answer::Answers(lists)) => {
                let answers: serde_json::Map<String, Value> =
                    ids.into_iter().zip(lists).map(|(id, labels)| (id, json!({"answers": labels}))).collect();
                json!({"answers": answers})
            }
            (Open::Questions(_), _) => json!({"answers": {}}),
        };
        vec![json!({"id": id, "result": result}).to_string()]
    }

    fn stop(&mut self) -> Vec<String> {
        let mut out = Out::default();
        // Without a turn id yet, the interrupt waits for it.
        self.stop_wanted = self.running || !self.waiting.is_empty();
        if let Some(turn) = self.turn.clone() {
            self.turn_known(&turn, &mut out);
        }
        out.lines
    }

    fn set_rights(&mut self, rights: Rights) -> Vec<String> {
        self.rights = rights;
        Vec::new()
    }

    /// The models are listed again: their answer sends the efforts of the new model.
    fn set_model(&mut self, model: Option<&str>) -> Vec<String> {
        self.model = model.filter(|model| !model.is_empty()).map(str::to_owned);
        if !self.ready {
            return Vec::new();
        }
        vec![self.request("model/list", json!({}), Pending::Models)]
    }

    fn steer(&mut self, text: &str) -> Option<Vec<String>> {
        let (Some(thread), Some(turn), true) = (self.thread.clone(), self.turn.clone(), self.running) else {
            return None;
        };
        let params = json!({"threadId": thread, "input": input(text, &[]), "expectedTurnId": turn});
        Some(vec![self.request("turn/steer", params, Pending::Steer(text.to_owned()))])
    }

    fn set_effort(&mut self, effort: Option<&str>) -> Vec<String> {
        self.effort = effort.filter(|effort| !effort.is_empty()).map(str::to_owned);
        Vec::new()
    }

    /// The view has begun the turn already: it waits like a message until the thread is there.
    fn compact(&mut self) -> Vec<String> {
        self.waiting.push_back(Waiting::Compact);
        self.send_waiting()
    }

    fn files(&self, line: &Value) -> Vec<PathBuf> {
        let item = line.pointer("/params/item").unwrap_or(&Value::Null);
        if line.get("method").and_then(Value::as_str) != Some("item/started") || text(item, "type") != "fileChange" {
            return Vec::new();
        }
        item.get("changes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|change| PathBuf::from(text(change, "path")))
            .collect()
    }

    fn read(&mut self, line: &Value, file: ReadFile<'_>) -> (Vec<Event>, Vec<String>) {
        let mut out = Out::default();
        let params = line.get("params").unwrap_or(&Value::Null);
        match (line.get("method").and_then(Value::as_str), line.get("id")) {
            (Some(method), Some(id)) => self.server_request(method, id, params, &mut out),
            (Some(method), None) => self.notification(method, params, file, &mut out),
            (None, Some(id)) => {
                if let Some(id) = id.as_u64() {
                    self.response(id, line, &mut out);
                }
            }
            (None, None) => {}
        }
        (out.events, out.lines)
    }
}

/// The try and the number of tries when the message names them, as in "Reconnecting... 2/5".
fn counted(message: &str) -> Option<(u32, u32)> {
    message.split_whitespace().find_map(|word| {
        let (attempt, of) = word.trim_matches(|char: char| !char.is_ascii_digit()).split_once('/')?;
        Some((attempt.parse().ok()?, of.parse().ok()?))
    })
}

/// The text of an `mcpToolCall` result, or its error.
fn mcp_output(item: &Value) -> Option<String> {
    if let Some(message) = item.pointer("/error/message").and_then(Value::as_str) {
        return Some(message.to_owned());
    }
    let content = item.pointer("/result/content")?.as_array()?;
    Some(content.iter().filter_map(|part| part.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n"))
}

/// The pictures an item gave: the file of a viewed or generated one, or base64 in a generated one and in the
/// results of tools (MCP: `image` with `data`; dynamic: `inputImage` with `imageUrl`).
fn pictures(item: &Value, id: &str) -> Vec<Event> {
    let given = |key: &str| item.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
    match text(item, "type").as_str() {
        "imageView" => given("path").map(|path| picture::files(id, [PathBuf::from(path)])).unwrap_or_default(),
        "imageGeneration" => match (given("savedPath"), given("result")) {
            (Some(path), _) => picture::files(id, [PathBuf::from(path)]),
            (None, Some(data)) => picture::events(id, [data]),
            (None, None) => Vec::new(),
        },
        "mcpToolCall" => picture::events(id, picture::blocks(item.pointer("/result/content"))),
        "dynamicToolCall" => {
            let items = item.get("contentItems").and_then(Value::as_array).into_iter().flatten();
            let images = items.filter(|part| text(part, "type") == "inputImage");
            picture::events(id, images.filter_map(|part| part.get("imageUrl")?.as_str()))
        }
        _ => Vec::new(),
    }
}

/// The `input` of a turn: the pictures by their paths, then the text.
fn input(text: &str, images: &[PathBuf]) -> Value {
    let mut input: Vec<Value> =
        images.iter().map(|path| json!({"type": "localImage", "path": path.to_string_lossy()})).collect();
    input.push(json!({"type": "text", "text": text}));
    Value::Array(input)
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// The id of a request as the window knows it.
fn id_text(id: &Value) -> String {
    id.as_str().map_or_else(|| id.to_string(), str::to_owned)
}

/// The first file of a change keeps the id of its item, so that the request names a step.
fn step_id(item: &str, index: usize) -> String {
    if index == 0 { item.to_owned() } else { format!("{item}#{index}") }
}

/// The step of an item that is no message and no file change; `None` for what the program does for itself.
fn plain_step(item: &Value) -> Option<StepKind> {
    Some(match text(item, "type").as_str() {
        "commandExecution" => command_step(item),
        "webSearch" => StepKind::Web(text(item, "query")),
        "mcpToolCall" | "dynamicToolCall" => StepKind::Other(text(item, "tool")),
        "imageView" => StepKind::Read(PathBuf::from(text(item, "path"))),
        "imageGeneration" => StepKind::Other("image generation".to_owned()),
        "collabAgentToolCall" => StepKind::Other("a helper".to_owned()),
        _ => return None,
    })
}

fn command_step(item: &Value) -> StepKind {
    let command = text(item, "command");
    let actions: Vec<&Value> = item.get("commandActions").and_then(Value::as_array).into_iter().flatten().collect();
    let kind = |action: &Value| text(action, "type");
    if actions.is_empty() || !actions.iter().all(|action| matches!(kind(action).as_str(), "read" | "search")) {
        return StepKind::Run(unwrapped(&command).to_owned());
    }
    let first = actions.first().copied().unwrap_or(&Value::Null);
    if kind(first) == "read" {
        let path = text(first, "path");
        return StepKind::Read(PathBuf::from(if path.is_empty() { text(first, "name") } else { path }));
    }
    let query = text(first, "query");
    StepKind::Search(if query.is_empty() { text(first, "command") } else { query })
}

/// The shell around a command (`/bin/zsh -lc '…'`) is taken off only when the rest is one single quoted word
/// without a quote inside; else the whole line is shown, because it is what the user allows.
fn unwrapped(command: &str) -> &str {
    let inner = || {
        let (program, rest) = command.split_once(' ')?;
        let (flag, rest) = rest.split_once(' ')?;
        let shell = Path::new(program).file_name()?.to_str()?;
        let word = rest.strip_prefix('\'')?.strip_suffix('\'')?;
        let plain = !program.contains(['\'', '"']) && !word.contains(['\'', '"']);
        (matches!(shell, "sh" | "bash" | "zsh") && matches!(flag, "-c" | "-lc") && plain && !word.is_empty())
            .then_some(word)
    };
    inner().unwrap_or(command)
}

fn files_of(item: &Value, file: ReadFile<'_>) -> Vec<File> {
    item.get("changes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|change| {
            let path = PathBuf::from(text(change, "path"));
            File {
                before: file(&path),
                kind: text(change.get("kind").unwrap_or(&Value::Null), "type"),
                moved: change.pointer("/kind/move_path").and_then(Value::as_str).map(PathBuf::from),
                diff: text(change, "diff"),
                path,
            }
        })
        .collect()
}

/// The change of one file: the text before is the file at `item/started`, the text after the hunks applied to it.
/// A moved file and a hunk that does not fit give no change.
fn change(file: &File) -> Option<Change> {
    if file.moved.is_some() {
        return None;
    }
    let path = file.path.clone();
    match file.kind.as_str() {
        "add" => Some(Change { path, before: file.before.clone(), after: Some(file.diff.clone()) }),
        "delete" => Some(Change { path, before: file.before.clone().or_else(|| Some(file.diff.clone())), after: None }),
        "update" => {
            let before = file.before.as_ref()?;
            Some(Change { path, before: Some(before.clone()), after: Some(apply_hunks(before, &file.diff)?) })
        }
        _ => None,
    }
}

/// `@@ -3,2 +3,4 @@` → (3, 2); a missing count is 1.
fn range(range: &str) -> Option<(usize, usize)> {
    match range.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((range.parse().ok()?, 1)),
    }
}

/// Unified hunks applied to a text: line numbers from the header, context and removed lines checked, line endings
/// of the file kept. A hunk that does not fit gives `None`, never a wrong text.
fn apply_hunks(before: &str, diff: &str) -> Option<String> {
    let ending = if before.contains("\r\n") { "\r\n" } else { "\n" };
    let old: Vec<&str> = before.split_inclusive('\n').collect();
    let same = |line: &str, content: &str| {
        line.trim_end_matches('\n').trim_end_matches('\r') == content.trim_end_matches('\r')
    };
    let mut rows = diff.lines().skip_while(|row| !row.starts_with("@@")).peekable();
    let mut out = String::new();
    let mut at = 0;
    while let Some(header) = rows.next() {
        let spans = header.strip_prefix("@@ -")?.split_once(" +")?;
        let (old_start, old_count) = range(spans.0)?;
        let (_, new_count) = range(spans.1.split_once(" @@")?.0)?;
        let from = if old_count == 0 { old_start } else { old_start.checked_sub(1)? };
        out.extend(old.get(at..from)?.iter().copied());
        at = from;
        let (mut seen_old, mut seen_new, mut last) = (0, 0, ' ');
        let mut added = 0;
        while let Some(row) = rows.next_if(|row| !row.starts_with("@@")) {
            if row.starts_with('\\') {
                // "\ No newline at end of file": about the line before.
                match last {
                    '+' => out.truncate(out.len().checked_sub(added)?),
                    _ if old.get(at.checked_sub(1)?)?.ends_with('\n') => return None,
                    _ => {}
                }
                continue;
            }
            let (tag, content) = match row.chars().next() {
                None => (' ', ""),
                Some(tag @ (' ' | '-' | '+')) => (tag, row.get(1..)?),
                Some(_) => return None,
            };
            last = tag;
            if tag == '+' {
                if !out.is_empty() && !out.ends_with('\n') {
                    return None;
                }
                out.push_str(content);
                out.push_str(ending);
                added = ending.len();
                seen_new += 1;
                continue;
            }
            let line = old.get(at)?;
            if !same(line, content) {
                return None;
            }
            if tag == ' ' {
                out.push_str(line);
                seen_new += 1;
            }
            seen_old += 1;
            at += 1;
        }
        if seen_old != old_count || seen_new != new_count {
            return None;
        }
    }
    out.extend(old.get(at..)?.iter().copied());
    Some(out)
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
