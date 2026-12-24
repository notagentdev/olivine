//! Claude Code: the pure translation between its stream-json lines and our events and actions.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::{
    Answer, Ask, Change, Doing, Event, Model, OUTPUT_MAX, Question, QuestionOption, Request, Rights, StartOptions,
    StepKind, TurnEnd,
};

/// The same text in every start, so that the prompt cache holds. What changes goes into the message.
pub(crate) const SYSTEM_PROMPT: &str = "You work inside an Olivine vault: a folder of Markdown notes. \
Name a note as [[Name]], the file name without .md. \
When the folder has a CLAUDE.md or an AGENTS.md, read it first. \
A message may start with an <olivine-context> block: the note the user has open, the lines they selected, or folders they attached.";

const REFUSED: &str = "The user refused this.";

pub(crate) fn args(options: &StartOptions) -> Vec<String> {
    let mode = match options.rights {
        Rights::AskFirst => "default",
        Rights::EditFreely => "acceptEdits",
    };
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
        SYSTEM_PROMPT,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if let Some(model) = options.model.as_deref().filter(|model| !model.is_empty()) {
        args.push("--model".to_owned());
        args.push(model.to_owned());
    }
    if let Some(session) = &options.resume {
        args.push(format!("--resume={session}"));
    }
    args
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
}

impl Claude {
    pub(crate) fn initialize(&mut self) -> String {
        line(
            json!({"type": "control_request", "request_id": "init", "request": {"subtype": "initialize", "hooks": null}}),
        )
    }

    pub(crate) fn user(&mut self, text: &str) -> String {
        self.interrupted = false;
        line(json!({
            "type": "user",
            "message": {"role": "user", "content": [{"type": "text", "text": text}]},
            "parent_tool_use_id": null,
        }))
    }

    fn control(&mut self, request: Value) -> (String, String) {
        self.next += 1;
        let id = format!("olivine-{}", self.next);
        (id.clone(), line(json!({"type": "control_request", "request_id": id, "request": request})))
    }

    pub(crate) fn interrupt(&mut self) -> String {
        self.interrupted = true;
        self.control(json!({"subtype": "interrupt"})).1
    }

    pub(crate) fn set_rights(&mut self, rights: Rights) -> String {
        let mode = match rights {
            Rights::AskFirst => "default",
            Rights::EditFreely => "acceptEdits",
        };
        self.control(json!({"subtype": "set_permission_mode", "mode": mode})).1
    }

    pub(crate) fn set_model(&mut self, model: Option<&str>) -> String {
        self.control(json!({"subtype": "set_model", "model": model.unwrap_or("default")})).1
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
                    let models = body
                        .get("models")
                        .and_then(Value::as_array)
                        .map(|models| {
                            models
                                .iter()
                                .map(|model| Model { id: text(model, "value"), name: text(model, "displayName") })
                                .filter(|model| !model.id.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    events.push(Event::Models(models));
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
                self.interrupted = false;
                self.had_text = false;
                self.retrying = false;
                self.compacting = false;
                self.inputs.clear();
                self.tools.clear();
                events.push(Event::TurnEnded(end));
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
