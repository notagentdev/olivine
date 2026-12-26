//! Claude Code: the pure translation between its stream-json lines and our events and actions.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use base64::Engine;
use serde_json::{Map, Value, json};

use crate::picture;
use crate::{
    AgentError, Answer, Ask, Change, Command, Doing, Event, Image, Model, OUTPUT_MAX, Question, QuestionOption,
    Request, Rights, StartOptions, StepKind, TurnEnd,
};

/// The lines the drivers had before the widgets, then the guide to them.
const SYSTEM_LINES: &str = "You work inside an Olivine vault: a folder of Markdown notes. \
Name a note as [[Name]], the file name without .md. \
When the folder has a CLAUDE.md or an AGENTS.md, read it first. \
A message may start with an <olivine-context> block: the note or the widget the user has open, the lines they \
selected, or folders they attached.";

/// The same text in every start, so that the prompt cache holds. What changes goes into the message.
pub(crate) static SYSTEM_PROMPT: LazyLock<String> =
    LazyLock::new(|| format!("{SYSTEM_LINES}\n\n{}", olivin_widgets::GUIDE));

const REFUSED: &str = "The user refused this.";

/// The program's own name of the rights.
fn mode(rights: Rights) -> &'static str {
    match rights {
        Rights::AskFirst => "default",
        Rights::EditFreely => "acceptEdits",
        Rights::Auto => "auto",
    }
}

pub(crate) fn args(options: &StartOptions) -> Vec<String> {
    let mode = mode(options.rights);
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--verbose",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        mode,
        // A security rule: settings and MCP servers inside a vault from somebody else must not start programs.
        "--setting-sources",
        "user",
        "--append-system-prompt",
        SYSTEM_PROMPT.as_str(),
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if let Some(model) = options.model.as_deref().filter(|model| !model.is_empty()) {
        args.push("--model".to_owned());
        args.push(model.to_owned());
    }
    if let Some(effort) = options.effort.as_deref().filter(|effort| !effort.is_empty()) {
        args.push("--effort".to_owned());
        args.push(effort.to_owned());
    }
    if let Some(session) = &options.resume {
        args.push(format!("--resume={session}"));
    }
    args
}

/// A program installed by npm is a batch file on Windows, and `cmd` takes no line end in an argument: there the system
/// prompt goes into a file, and `flag` names it. Every other program gets `args` as they are.
pub(crate) fn prompt_in_file(
    mut args: Vec<String>,
    options: &StartOptions,
    flag: &str,
) -> Result<Vec<String>, AgentError> {
    let batch = |end: &std::ffi::OsStr| end.eq_ignore_ascii_case("cmd") || end.eq_ignore_ascii_case("bat");
    if !options.program.extension().is_some_and(batch) {
        return Ok(args);
    }
    // A security rule: a file in the vault could be changed by whoever the vault came from.
    if options.data.as_os_str().is_empty() || crate::relative(&options.data, &options.folder).is_ok() {
        return Err(AgentError::Start("The folder for the system prompt must be outside the vault".to_owned()));
    }
    let file = options.data.join("system-prompt.md");
    std::fs::create_dir_all(&options.data)
        .and_then(|()| std::fs::write(&file, SYSTEM_PROMPT.as_str()))
        .map_err(|error| AgentError::Io(format!("Cannot write {}: {error}", file.display())))?;
    let file = olivin_core::plain_path(&file).to_string_lossy().into_owned();
    if let Some(at) = args.iter().position(|arg| *arg == *SYSTEM_PROMPT) {
        args.splice(at.saturating_sub(1)..=at, [flag.to_owned(), file]);
    }
    Ok(args)
}

/// What the translation remembers between lines.
#[derive(Default)]
pub(crate) struct Claude {
    session: Option<String>,
    /// Open `can_use_tool` requests: their input, needed for the answer.
    inputs: HashMap<String, Value>,
    contexts: HashSet<String>,
    interrupted: bool,
    had_text: bool,
    next: u64,
    /// The tool of every step of the turn, by its id: the output of its result depends on it.
    tools: HashMap<String, String>,
    /// A retry was shown: the next line that goes on is `Waiting` unless it names a state.
    retrying: bool,
    compacting: bool,
    /// The chosen model; `None`: the program's default.
    model: Option<String>,
    /// The effort levels of every model by its `value`, from the answer to `initialize`.
    efforts: HashMap<String, Vec<String>>,
    /// `set_model` requests: their answer sends the efforts of the new model.
    model_requests: HashSet<String>,
    /// A turn of ours runs: from a message until its `TurnEnded` went out.
    running: bool,
    /// The `uuid` and the text of steered messages that no `result` named yet.
    steered: Vec<(String, String)>,
    /// The names of the program's commands.
    commands: HashSet<String>,
    /// A `result` came while a steered message was open: the program starts the next turn with it by itself,
    /// and that one ends our turn.
    held: bool,
}

impl Claude {
    pub(crate) fn initialize(&mut self) -> String {
        line(
            json!({"type": "control_request", "request_id": "init", "request": {"subtype": "initialize", "hooks": null}}),
        )
    }

    /// `options`: `None` in a scripted session.
    pub(crate) fn new(options: Option<&StartOptions>) -> Self {
        let model = options.and_then(|options| options.model.clone()).filter(|model| !model.is_empty());
        Claude { model, ..Claude::default() }
    }

    pub(crate) fn user(&mut self, text: &str) -> String {
        self.user_with(text, &[])
    }

    /// The pictures go before the text, as base64 blocks.
    pub(crate) fn user_with(&mut self, text: &str, images: &[Image]) -> String {
        self.interrupted = false;
        self.running = true;
        message(&self.told(text), images, None)
    }

    /// The same line as a message, with a `uuid`: the `result` that names it says it was read in the turn.
    pub(crate) fn steer(&mut self, text: &str) -> Option<String> {
        if !self.running {
            return None;
        }
        let id = uuid();
        self.steered.push((id.clone(), text.to_owned()));
        Some(message(&self.told(text), &[], Some(id)))
    }

    /// A message that begins with `/` and no known command gets a space in front, so it is text.
    fn told(&self, text: &str) -> String {
        let name = text.strip_prefix('/').map(|rest| rest.split_whitespace().next().unwrap_or_default());
        if name.is_some_and(|name| !self.commands.contains(name)) { format!(" {text}") } else { text.to_owned() }
    }

    /// The steered messages the program will not read.
    fn not_delivered(&mut self, events: &mut Vec<Event>) {
        let lost = self.steered.drain(..);
        events.extend(lost.map(|(_, text)| Event::Notice(format!("Not delivered (stopped): {text}"))));
    }

    pub(crate) fn set_effort(&mut self, effort: Option<&str>) -> String {
        self.control(json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": effort}})).1
    }

    /// The efforts of the chosen model; `default` stands for the program's default.
    fn efforts_now(&self) -> Event {
        let model = self.model.as_deref().unwrap_or("default");
        Event::Efforts(self.efforts.get(model).cloned().unwrap_or_default())
    }

    fn control(&mut self, request: Value) -> (String, String) {
        self.next += 1;
        let id = format!("olivine-{}", self.next);
        (id.clone(), line(json!({"type": "control_request", "request_id": id, "request": request})))
    }

    pub(crate) fn compact(&mut self) -> String {
        self.interrupted = false;
        self.running = true;
        message("/compact", &[], None)
    }

    /// `cancel_queued`: a steered message that was not read yet does not start a turn after the stop.
    pub(crate) fn interrupt(&mut self) -> String {
        self.interrupted = true;
        self.control(json!({"subtype": "interrupt", "cancel_queued": true})).1
    }

    pub(crate) fn set_rights(&mut self, rights: Rights) -> String {
        self.control(json!({"subtype": "set_permission_mode", "mode": mode(rights)})).1
    }

    pub(crate) fn set_model(&mut self, model: Option<&str>) -> String {
        self.model = model.filter(|model| !model.is_empty()).map(str::to_owned);
        let (id, line) = self.control(json!({"subtype": "set_model", "model": model.unwrap_or("default")}));
        self.model_requests.insert(id);
        line
    }

    pub(crate) fn context(&mut self) -> String {
        let (id, line) = self.control(json!({"subtype": "get_context_usage"}));
        self.contexts.insert(id);
        line
    }

    pub(crate) fn answer(&mut self, request: &str, answer: Answer) -> String {
        let input = self.inputs.remove(request).unwrap_or_else(|| json!({}));
        let response = match answer {
            Answer::Allow => json!({"behavior": "allow", "updatedInput": input}),
            Answer::Deny => json!({"behavior": "deny", "message": REFUSED}),
            Answer::Answers(lists) => {
                let mut input = input;
                let texts: Vec<String> = input
                    .get("questions")
                    .and_then(Value::as_array)
                    .map(|questions| questions.iter().map(|q| text(q, "question")).collect())
                    .unwrap_or_default();
                let answers: Map<String, Value> =
                    texts.into_iter().zip(lists).map(|(text, labels)| (text, Value::from(labels.join(", ")))).collect();
                if let Some(object) = input.as_object_mut() {
                    object.insert("answers".to_owned(), Value::Object(answers));
                }
                json!({"behavior": "allow", "updatedInput": input})
            }
        };
        line(json!({
            "type": "control_response",
            "response": {"subtype": "success", "request_id": request, "response": response},
        }))
    }

    /// One line from the program: the events it means, and a line to write back.
    #[cfg(test)]
    pub(crate) fn read(&mut self, line: &str, read: &dyn Fn(&Path) -> Option<String>) -> (Vec<Event>, Option<String>) {
        let Ok(object) = serde_json::from_str(line) else { return (Vec::new(), None) };
        self.read_value(&object, read)
    }

    /// A parsed line: the events it means, and a line to write back. `read` gives a file the line names.
    pub(crate) fn read_value(
        &mut self,
        object: &Value,
        read: &dyn Fn(&Path) -> Option<String>,
    ) -> (Vec<Event>, Option<String>) {
        let helper = !object.get("parent_tool_use_id").is_none_or(Value::is_null);
        let mut events = Vec::new();
        let mut write = None;
        let kind = object.get("type").and_then(Value::as_str);
        let goes_on = !helper && matches!(kind, Some("stream_event" | "assistant"));
        match kind {
            Some("system") => match object.get("subtype").and_then(Value::as_str) {
                Some("init") => {
                    let session = text(object, "session_id");
                    if !session.is_empty() && self.session.as_deref() != Some(session.as_str()) {
                        self.session = Some(session.clone());
                        events.push(Event::Started { session });
                    }
                }
                Some("thinking_tokens") if !helper => events.push(Event::Doing(Doing::Thinking)),
                Some("api_retry") if !helper => {
                    let number = |key: &str| {
                        object.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or_default()
                    };
                    self.retrying = true;
                    events.push(Event::Doing(Doing::Retry {
                        attempt: number("attempt"),
                        of: number("max_retries"),
                        reason: retry_reason(object),
                    }));
                }
                // `requesting` (the model is asked) says only what a new turn says already.
                Some("status") if !helper => match object.get("status").and_then(Value::as_str) {
                    Some("compacting") => {
                        self.compacting = true;
                        events.push(Event::Doing(Doing::Compacting));
                    }
                    None if self.compacting => {
                        self.compacting = false;
                        events.push(Event::Doing(Doing::Waiting));
                    }
                    _ => {}
                },
                _ => {}
            },
            Some("stream_event") if !helper => {
                let event = object.get("event").unwrap_or(&Value::Null);
                match event.get("type").and_then(Value::as_str) {
                    Some("content_block_start") => match event.pointer("/content_block/type").and_then(Value::as_str) {
                        Some("text") if self.had_text => events.push(Event::TextBreak),
                        Some("thinking" | "redacted_thinking") => events.push(Event::Doing(Doing::Thinking)),
                        Some("tool_use" | "server_tool_use") => events.push(Event::Doing(Doing::Working)),
                        _ => {}
                    },
                    Some("content_block_delta")
                        if event.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta") =>
                    {
                        let piece = event.pointer("/delta/text").and_then(Value::as_str).unwrap_or_default();
                        if !piece.is_empty() {
                            self.had_text = true;
                            events.push(Event::Text(piece.to_owned()));
                        }
                    }
                    _ => {}
                }
            }
            Some("assistant") => {
                for block in blocks(object) {
                    if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                        let input = block.get("input").unwrap_or(&Value::Null);
                        let (id, name) = (text(block, "id"), text(block, "name"));
                        events.push(Event::Step { id: id.clone(), step: step(&name, input) });
                        self.tools.insert(id, name);
                    }
                }
            }
            Some("user") => {
                for block in blocks(object) {
                    if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                        let ok = !block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                        let change = ok.then(|| done_change(object.get("tool_use_result"), read)).flatten();
                        let id = text(block, "tool_use_id");
                        let output = match self.tools.remove(&id).as_deref() {
                            _ if !ok => result_text(block),
                            Some("Bash") => {
                                bash_output(object.get("tool_use_result")).unwrap_or_else(|| result_text(block))
                            }
                            Some(name) if matches!(step(name, &Value::Null), StepKind::Other(_)) => result_text(block),
                            _ => String::new(),
                        };
                        if !output.is_empty() {
                            events.push(Event::Output { id: id.clone(), text: output_text(&output) });
                        }
                        events.extend(picture::events(&id, image_data(block)));
                        events.push(Event::StepDone { id, ok, change });
                    }
                }
            }
            Some("control_request") => {
                let request = object.get("request").unwrap_or(&Value::Null);
                if request.get("subtype").and_then(Value::as_str) == Some("can_use_tool") {
                    let id = text(object, "request_id");
                    let tool = text(request, "tool_name");
                    let input = request.get("input").cloned().unwrap_or_else(|| json!({}));
                    let ask = ask(&tool, &input, request, read);
                    let step = request.get("tool_use_id").and_then(Value::as_str).map(str::to_owned);
                    self.inputs.insert(id.clone(), input);
                    events.push(Event::Asks(Request { id, step, ask }));
                }
            }
            Some("control_cancel_request") => {
                let id = text(object, "request_id");
                if self.inputs.remove(&id).is_some() {
                    events.push(Event::Withdrawn { id });
                }
            }
            Some("control_response") => {
                let response = object.get("response").unwrap_or(&Value::Null);
                let id = text(response, "request_id");
                let body = response.get("response").unwrap_or(&Value::Null);
                if id == "init" {
                    let listed = body.get("models").and_then(Value::as_array).into_iter().flatten();
                    let mut models = Vec::new();
                    for model in listed {
                        let id = text(model, "value");
                        let efforts = if model.get("supportsEffort").and_then(Value::as_bool) == Some(true) {
                            strings(model.get("supportedEffortLevels"))
                        } else {
                            Vec::new()
                        };
                        self.efforts.insert(id.clone(), efforts);
                        if !id.is_empty() {
                            models.push(Model { id, name: text(model, "displayName") });
                        }
                    }
                    let commands = body.get("commands").and_then(Value::as_array).into_iter().flatten();
                    let commands: Vec<Command> = commands
                        .map(|command| Command {
                            name: text(command, "name"),
                            description: text(command, "description"),
                        })
                        .filter(|command| !command.name.is_empty())
                        .collect();
                    events.push(Event::Models(models));
                    events.push(self.efforts_now());
                    self.commands = commands.iter().map(|command| command.name.clone()).collect();
                    events.push(Event::Commands(commands));
                } else if self.model_requests.remove(&id) {
                    events.push(self.efforts_now());
                } else if let Some(cancelled) = body.get("cancelled").and_then(Value::as_array) {
                    // The receipt of a stop: steered messages that will not run.
                    let gone = |id: &str| cancelled.iter().any(|done| done.as_str() == Some(id));
                    if self.held && self.steered.iter().all(|(id, _)| gone(id)) {
                        self.not_delivered(&mut events);
                        self.held = false;
                        self.running = false;
                        self.interrupted = false;
                        events.push(Event::TurnEnded(TurnEnd::Stopped));
                    }
                } else if self.contexts.remove(&id)
                    && let Some(percent) = body.get("percentage").and_then(Value::as_f64)
                {
                    events.push(Event::Context { percent: percent.clamp(0., 100.).round() as u8 });
                }
            }
            Some("result") => {
                let error = object.get("is_error").and_then(Value::as_bool).unwrap_or(false)
                    || text(object, "subtype") != "success";
                let aborted = object.get("terminal_reason").and_then(Value::as_str) == Some("aborted_streaming");
                let end = if aborted || (error && self.interrupted) {
                    TurnEnd::Stopped
                } else if error {
                    TurnEnd::Failed(failure(object))
                } else {
                    TurnEnd::Done
                };
                let mut answered = strings(object.get("user_message_uuids"));
                answered.push(text(object, "user_message_uuid"));
                self.steered.retain(|(id, _)| !answered.contains(id));
                self.interrupted = false;
                self.had_text = false;
                self.retrying = false;
                self.compacting = false;
                self.inputs.clear();
                self.tools.clear();
                if self.steered.is_empty() || end == TurnEnd::Stopped {
                    self.not_delivered(&mut events);
                    self.held = false;
                    self.running = false;
                    events.push(Event::TurnEnded(end));
                } else {
                    // A steered message came too late for this turn: the program answers it in the next one, which
                    // the window shows as this turn going on.
                    self.held = true;
                    if let TurnEnd::Failed(message) = end {
                        events.push(Event::Notice(message));
                    }
                }
                write = Some(self.context());
            }
            _ => {}
        }
        if goes_on && self.retrying {
            self.retrying = false;
            if !events.iter().any(|event| matches!(event, Event::Doing(_) | Event::Text(_) | Event::Step { .. })) {
                events.insert(0, Event::Doing(Doing::Waiting));
            }
        }
        (events, write)
    }
}

/// What a step has written, for `Event::Output`: without the control sequences of a terminal, its last
/// `OUTPUT_MAX` bytes at most, cut at a character boundary.
pub(crate) fn output_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        match char {
            '\u{1b}' => match chars.next() {
                // CSI: parameters up to a final byte.
                Some('[') => {
                    for char in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&char) {
                            break;
                        }
                    }
                }
                // OSC and the other strings: up to BEL or ESC \.
                Some(']' | 'P' | '_' | '^' | 'X') => {
                    while let Some(char) = chars.next() {
                        if char == '\u{7}' {
                            break;
                        }
                        if char == '\u{1b}' {
                            chars.next_if_eq(&'\\');
                            break;
                        }
                    }
                }
                // A character set: one more character.
                Some('(' | ')' | '*' | '+') => {
                    chars.next();
                }
                _ => {}
            },
            '\n' | '\t' => out.push(char),
            char if char.is_control() => {}
            char => out.push(char),
        }
    }
    let mut start = out.len().saturating_sub(OUTPUT_MAX);
    while !out.is_char_boundary(start) {
        start += 1;
    }
    out.split_off(start)
}

/// The text of a `tool_result` block: a string, or text blocks.
fn result_text(block: &Value) -> String {
    match block.get("content") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => {
            items.iter().filter_map(|item| item.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

/// The base64 data of the `image` blocks in the `content` of a `tool_result`.
fn image_data(block: &Value) -> impl Iterator<Item = &str> {
    let items = block.get("content").and_then(Value::as_array).into_iter().flatten();
    let images = items.filter(|item| item.get("type").and_then(Value::as_str) == Some("image"));
    images
        .filter_map(|item| item.get("source"))
        .filter(|source| source.get("type").and_then(Value::as_str) == Some("base64"))
        .filter_map(|source| source.get("data")?.as_str())
}

/// `stdout` and `stderr` of the `tool_use_result` of `Bash`; `None` when it has neither.
fn bash_output(result: Option<&Value>) -> Option<String> {
    let result = result?;
    let field = |key: &str| result.get(key).and_then(Value::as_str);
    let (stdout, stderr) = (field("stdout"), field("stderr"));
    if stdout.is_none() && stderr.is_none() {
        return None;
    }
    let (stdout, stderr) = (stdout.unwrap_or_default(), stderr.unwrap_or_default());
    let gap = if stdout.is_empty() || stderr.is_empty() || stdout.ends_with('\n') { "" } else { "\n" };
    Some(format!("{stdout}{gap}{stderr}"))
}

/// The sentence of a `system/api_retry`: its `error` in words, and the HTTP status.
fn retry_reason(object: &Value) -> String {
    let error = text(object, "error");
    let sentence = match error.as_str() {
        "authentication_failed" => "The sign-in failed",
        "oauth_org_not_allowed" => "The organization is not allowed",
        "account_on_hold" => "The account is on hold",
        "billing_error" => "A billing error",
        "rate_limit" => "The rate limit is reached",
        "overloaded" => "The model is overloaded",
        "invalid_request" => "The request is invalid",
        "model_not_found" => "The model was not found",
        "server_error" => "An error of the server",
        "max_output_tokens" => "The answer was too long",
        "cloud_credential_error" => "The cloud credentials failed",
        "unknown" => "An unknown error",
        other => other,
    };
    match object.get("error_status").and_then(Value::as_u64) {
        Some(status) if !sentence.is_empty() => format!("{sentence} ({status})"),
        Some(status) => status.to_string(),
        None => sentence.to_owned(),
    }
}

/// The files a line names whose text a `Change` needs: read them before the translation, outside its lock.
pub(crate) fn files(object: &Value) -> Vec<PathBuf> {
    [object.pointer("/request/input/file_path"), object.pointer("/tool_use_result/filePath")]
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(PathBuf::from)
        .collect()
}

fn line(value: Value) -> String {
    value.to_string()
}

/// A `user` line: the pictures as base64 blocks, then the text.
fn message(text: &str, images: &[Image], uuid: Option<String>) -> String {
    let mut content: Vec<Value> = images
        .iter()
        .map(|image| {
            let data = base64::engine::general_purpose::STANDARD.encode(&image.bytes);
            json!({"type": "image", "source": {"type": "base64", "media_type": image.mime, "data": data}})
        })
        .collect();
    content.push(json!({"type": "text", "text": text}));
    let mut message = json!({
        "type": "user",
        "message": {"role": "user", "content": content},
        "parent_tool_use_id": null,
    });
    if let (Some(uuid), Some(object)) = (uuid, message.as_object_mut()) {
        object.insert("uuid".to_owned(), json!(uuid));
    }
    line(message)
}

/// A random version 4 UUID, from the random keys the standard library gives every hasher.
fn uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let random = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    let (high, low) = (random(), random());
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        high >> 32,
        (high >> 16) & 0xffff,
        high & 0xfff,
        0x8000 | ((low >> 48) & 0x3fff),
        low & 0xffff_ffff_ffff
    )
}

/// The strings of a JSON array; empty when it is none.
fn strings(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn blocks(object: &Value) -> impl Iterator<Item = &Value> {
    object.pointer("/message/content").and_then(Value::as_array).into_iter().flatten()
}

fn failure(object: &Value) -> String {
    let result = text(object, "result");
    if !result.trim().is_empty() {
        return result.trim().to_owned();
    }
    object
        .get("errors")
        .and_then(Value::as_array)
        .and_then(|errors| errors.first())
        .and_then(Value::as_str)
        .map_or_else(|| "The turn failed".to_owned(), str::to_owned)
}

fn step(name: &str, input: &Value) -> StepKind {
    let field = |key: &str| text(input, key);
    match name {
        "Read" => StepKind::Read(PathBuf::from(field("file_path"))),
        "Edit" | "MultiEdit" => StepKind::Edit(PathBuf::from(field("file_path"))),
        "NotebookEdit" => StepKind::Edit(PathBuf::from(field("notebook_path"))),
        "Write" => StepKind::Write(PathBuf::from(field("file_path"))),
        "Grep" | "Glob" => StepKind::Search(field("pattern")),
        "Bash" => StepKind::Run(field("command")),
        "WebFetch" => StepKind::Web(field("url")),
        "WebSearch" => StepKind::Web(field("query")),
        _ => StepKind::Other(name.to_owned()),
    }
}

fn ask(tool: &str, input: &Value, request: &Value, read: &dyn Fn(&Path) -> Option<String>) -> Ask {
    if tool == "AskUserQuestion" {
        let questions = input.get("questions").and_then(Value::as_array).into_iter().flatten();
        return Ask::Questions(
            questions
                .map(|question| Question {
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
                    many: question.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
                })
                .collect(),
        );
    }
    if tool == "Bash" {
        return Ask::Run { command: text(input, "command"), note: text(input, "description") };
    }
    if let Some(change) = proposed(tool, input, read) {
        return Ask::Change(change);
    }
    let detail = text(request, "description");
    let detail = if detail.is_empty() { text(input, "file_path") } else { detail };
    Ask::Other { name: tool.to_owned(), detail }
}

/// The file as it would be after an `Edit`, `MultiEdit` or `Write`.
fn proposed(tool: &str, input: &Value, read: &dyn Fn(&Path) -> Option<String>) -> Option<Change> {
    let path = PathBuf::from(input.get("file_path")?.as_str()?);
    let before = read(&path);
    let after = match tool {
        "Write" => text(input, "content"),
        "Edit" => apply(before.clone().unwrap_or_default(), input)?,
        "MultiEdit" => {
            let edits = input.get("edits")?.as_array()?;
            edits.iter().try_fold(before.clone().unwrap_or_default(), apply)?
        }
        _ => return None,
    };
    Some(Change { path, before, after: Some(after) })
}

fn apply(text: String, edit: &Value) -> Option<String> {
    let old = edit.get("old_string")?.as_str()?;
    let new = edit.get("new_string")?.as_str()?;
    if old.is_empty() {
        return text.is_empty().then(|| new.to_owned());
    }
    let all = edit.get("replace_all").and_then(Value::as_bool).unwrap_or(false);
    let replace = |old: &str, new: &str| {
        text.contains(old).then(|| if all { text.replace(old, new) } else { text.replacen(old, new, 1) })
    };
    replace(old, new).or_else(|| replace(&old.replace('\n', "\r\n"), &new.replace('\n', "\r\n")))
}

/// The change a finished tool made: `filePath`, `originalFile` (`null`: new) and the file as it is now.
fn done_change(result: Option<&Value>, read: &dyn Fn(&Path) -> Option<String>) -> Option<Change> {
    let result = result?.as_object()?;
    let path = PathBuf::from(result.get("filePath")?.as_str()?);
    let original = result.get("originalFile")?;
    let after = read(&path)?;
    let before = original.as_str().map(|before| {
        // The text before keeps the line endings of the file on disk.
        if after.contains("\r\n") && !before.contains('\r') { before.replace('\n', "\r\n") } else { before.to_owned() }
    });
    Some(Change { path, before, after: Some(after) })
}
