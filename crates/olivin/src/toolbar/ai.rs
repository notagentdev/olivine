//! What the writing assistant of the toolbar says and how it asks for it.
//!
//! The requests are plain data so the assistant can be tested without a
//! network: only [`complete`](super::assistant) touches `reqwest`.
mod model_list;
pub(crate) mod model_request;
pub(crate) mod pkmer;
pub(crate) mod routing;

use olivin_core::VaultPath;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ops::Range;

use super::config::Button;
use olivin_ui::IconName;

/// The name of the credential store entry of one endpoint.
const KEYRING: &str = "olivin-ai";
/// How many bytes of the note on each side of the selection go with a request.
const CONTEXT: usize = 600;

/// The wire format of a service the user configured.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    /// The `chat/completions` route of an OpenAI-compatible service.
    OpenAi,
    /// A local Ollama server.
    Ollama,
    /// The Google Gemini API.
    Gemini,
}
/// The names the settings show for the formats.
pub const FORMATS: [&str; 3] = ["OpenAI", "Ollama", "Gemini"];
impl Format {
    pub fn of(name: &str) -> Option<Self> {
        FORMATS.iter().position(|f| f.eq_ignore_ascii_case(name.trim())).and_then(|index| match index {
            0 => Some(Self::OpenAi),
            1 => Some(Self::Ollama),
            2 => Some(Self::Gemini),
            _ => None,
        })
    }
    /// The model to suggest when the user has not named one.
    pub fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi => "gpt-4o-mini",
            Self::Ollama => "llama3.1",
            Self::Gemini => "gemini-2.0-flash",
        }
    }
}

/// One action of the assistant menu.
pub struct Action {
    pub name: &'static str,
    pub title: &'static str,
    /// What the model is told to do; it also fills the prompt field.
    pub hint: &'static str,
}
impl Action {
    pub fn id(&self) -> String {
        format!("ai:{}", self.name)
    }
}
/// Every action, in the order the menus show them.
pub const ACTIONS: [Action; 19] = [
    Action {
        name: "improve",
        title: "Improve writing",
        hint: "Improve the writing of the selection without changing what it says.",
    },
    Action {
        name: "correct",
        title: "Correct spelling and grammar",
        hint: "Correct the spelling and grammar of the selection. Change nothing else.",
    },
    Action { name: "shorten", title: "Shorten", hint: "Shorten the selection and keep every fact it states." },
    Action {
        name: "expand",
        title: "Expand",
        hint: "Expand the selection with the details it implies, without inventing facts.",
    },
    Action {
        name: "simplify",
        title: "Simplify",
        hint: "Simplify the selection so a reader new to the subject follows it.",
    },
    Action { name: "professional", title: "Professional tone", hint: "Rewrite the selection in a professional tone." },
    Action { name: "casual", title: "Casual tone", hint: "Rewrite the selection in a casual tone." },
    Action { name: "translate-en", title: "Translate to English", hint: "Translate the selection into English." },
    Action {
        name: "translate-zh",
        title: "Translate to Chinese",
        hint: "Translate the selection into Simplified Chinese.",
    },
    Action { name: "translate-ja", title: "Translate to Japanese", hint: "Translate the selection into Japanese." },
    Action { name: "translate-de", title: "Translate to German", hint: "Translate the selection into German." },
    Action { name: "translate-fr", title: "Translate to French", hint: "Translate the selection into French." },
    Action { name: "translate-es", title: "Translate to Spanish", hint: "Translate the selection into Spanish." },
    Action { name: "explain", title: "Explain", hint: "Explain the selection in plain words, in one short paragraph." },
    Action { name: "summarise", title: "Summarise", hint: "Summarise the selection in a few sentences." },
    Action {
        name: "continue",
        title: "Continue writing",
        hint: "Continue writing from the end of the selection in the same voice.",
    },
    Action { name: "to-list", title: "Turn into a list", hint: "Turn the selection into a Markdown bullet list." },
    Action { name: "to-table", title: "Turn into a table", hint: "Turn the selection into a Markdown table." },
    Action { name: "custom", title: "Custom instruction", hint: "Follow my instruction for the selection." },
];
/// The action with this name, without its `ai:` prefix.
pub fn action(name: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.name == name)
}
/// The action of a command or menu id such as `ai:improve`.
pub fn action_of_id(id: &str) -> Option<&'static Action> {
    action(id.strip_prefix("ai:").unwrap_or_default())
}
/// The default instruction of an action.
pub fn instruction(name: &str) -> &'static str {
    action(name).map_or("Rewrite the selection.", |a| a.hint)
}

/// The system message every request carries.
pub const SYSTEM: &str = "You are the writing assistant of Olivine, a Markdown note editor. \
Answer with the replacement text only: no preamble, no explanation, no quotes, and no surrounding \
code fence unless the text is code. Keep the Markdown the selection already uses.";

/// One prepared HTTP request.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub url: String,
    pub authorization: Option<String>,
    /// A credential in its own header, such as `x-goog-api-key`.
    pub key_header: Option<(&'static str, String)>,
    pub body: Value,
}
/// The request that asks `format` at `endpoint` to rewrite `user` as `system` says.
pub fn request(
    format: Format,
    endpoint: &str,
    model: &str,
    temperature: f32,
    key: Option<&str>,
    system: &str,
    user: &str,
) -> Result<Request, String> {
    let base = endpoint_url(endpoint)?.as_str().trim_end_matches('/').to_owned();
    let model = if model.trim().is_empty() { format.default_model() } else { model.trim() };
    let key = key.map(str::trim).filter(|k| !k.is_empty());
    Ok(match format {
        Format::OpenAi => Request {
            url: format!("{base}/chat/completions"),
            authorization: key.map(|k| format!("Bearer {k}")),
            key_header: None,
            body: json!({
                "model": model,
                "temperature": temperature,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": user},
                ],
            }),
        },
        Format::Ollama => Request {
            url: format!("{base}/api/chat"),
            authorization: None,
            key_header: None,
            body: json!({
                "model": model,
                "stream": false,
                "options": {"temperature": temperature},
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": user},
                ],
            }),
        },
        Format::Gemini => {
            // The model stands in the path, so it is checked before it is written there.
            let model = model_segment(model)?;
            let url = reqwest::Url::parse(&format!("{base}/v1beta/models/{model}:generateContent"))
                .map_err(|_| "The address of the service could not be built".to_owned())?;
            Request {
                url: url.to_string(),
                authorization: None,
                // The key is a header: an address may be logged, a header is not.
                key_header: key.map(|k| (GEMINI_KEY, k.to_owned())),
                body: json!({
                    "systemInstruction": {"parts": [{"text": system}]},
                    "contents": [{"role": "user", "parts": [{"text": user}]}],
                    "generationConfig": {"temperature": temperature},
                }),
            }
        }
    })
}

/// The submenu of the writing assistant for the right click menu.
pub fn menu() -> Button {
    let items = ACTIONS
        .iter()
        .map(|action| {
            let mut button = Button::new(&action.id(), IconName::Robot);
            button.name = action.title.to_owned();
            button
        })
        .collect();
    Button::menu("AI tools", IconName::Robot, items)
}

/// The text of a reply of `format`.
pub fn parse(format: Format, reply: &Value) -> Result<String, String> {
    let path = match format {
        Format::OpenAi => "/choices/0/message/content",
        Format::Ollama => "/message/content",
        Format::Gemini => "/candidates/0/content/parts/0/text",
    };
    let text = reply.pointer(path).and_then(Value::as_str).unwrap_or_default();
    if text.trim().is_empty() { Err("The service answered without text".to_owned()) } else { Ok(text.to_owned()) }
}

/// The header the Gemini API takes its key in.
pub const GEMINI_KEY: &str = "x-goog-api-key";

/// The endpoint as a URL: any HTTPS address, or plain HTTP only on this machine.
///
/// An address carries no user name, no password, no query and no fragment: the
/// key belongs in the credential store, and a query would travel into logs and
/// error messages on its own.
pub fn endpoint_url(endpoint: &str) -> Result<reqwest::Url, String> {
    let trimmed = endpoint.trim();
    if trimmed.is_empty() {
        return Err("Name the endpoint of the service first".to_owned());
    }
    let url = reqwest::Url::parse(trimmed).map_err(|error| format!("That endpoint is not a web address: {error}"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("The endpoint must not carry a user name or a password; the key goes in the field above".to_owned());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("The endpoint must not carry a query or a fragment".to_owned());
    }
    match url.scheme() {
        "https" if url.host_str().is_some() => Ok(url),
        // The URL parser writes an IPv6 loopback with its brackets and without them.
        "http" => match url.host_str() {
            Some(host) if matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]") => Ok(url),
            _ => Err("Plain HTTP only works for a service on this computer; use HTTPS".to_owned()),
        },
        _ => Err("The endpoint must be an https:// address".to_owned()),
    }
}

/// A model name that can fill one path segment of a URL, and nothing else: no
/// slash, no dot that climbs, no query and no blank.
pub fn model_segment(model: &str) -> Result<&str, String> {
    let model = model.trim();
    let safe = !model.is_empty()
        && model != "."
        && model != ".."
        && model.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'));
    if safe {
        Ok(model)
    } else {
        Err("The model must be one name: letters, digits, dot, dash, underscore or colon, and no path".to_owned())
    }
}

/// Whether a nonempty model name can be used as a discovered or configured model.
pub(crate) fn valid_model_name(format: Format, model: &str) -> bool {
    let model = model.trim();
    if model.is_empty() || model.len() > 256 {
        return false;
    }
    if format == Format::Gemini {
        return model_segment(model).is_ok();
    }
    model.split('/').all(|part| {
        !part.is_empty() && part != "." && part != ".." && !part.chars().any(|c| c.is_whitespace() || c.is_control())
    })
}

/// The digest of a note, to tell whether it changed while a request was out.
fn revision(text: &str) -> Vec<u8> {
    Sha256::digest(text.as_bytes()).to_vec()
}

/// The selection a request was made for, and the note it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub path: VaultPath,
    pub range: Range<usize>,
    pub selected: String,
    pub context: String,
    digest: Vec<u8>,
}
impl Snapshot {
    /// The selection of `text`, or nothing when it is empty or only blanks.
    pub fn capture(path: &VaultPath, text: &str, range: Range<usize>) -> Option<Self> {
        let selected = text.get(range.clone())?;
        if selected.trim().is_empty() {
            return None;
        }
        Some(Self {
            path: path.clone(),
            context: around(text, &range),
            range,
            selected: selected.to_owned(),
            digest: revision(text),
        })
    }
    /// True when `text` is no longer the note the request was made for.
    pub fn stale(&self, text: &str) -> bool {
        revision(text) != self.digest || text.get(self.range.clone()) != Some(self.selected.as_str())
    }
}

/// The text of `text` from `at` or the next character boundary, at most.
fn boundary(text: &str, at: usize) -> usize {
    let end = text.len();
    let mut at = at.min(end);
    while at < end && !text.is_char_boundary(at) {
        at += 1;
    }
    at
}
/// The text of `text` at `at` or the previous character boundary, at least.
fn boundary_before(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}
/// What surrounds the selection, for the model to keep its voice and its facts.
fn around(text: &str, range: &Range<usize>) -> String {
    // Metadata is offered separately. Omitting it must also remove it from nearby text.
    let mut lines = text.split_inclusive('\n');
    let body = if lines.next().is_some_and(|first| first.trim_start_matches('\u{feff}').trim() == "---") {
        let mut offset = 0;
        for (index, line) in text.split_inclusive('\n').enumerate() {
            offset += line.len();
            if index > 0 && matches!(line.trim(), "---" | "...") {
                break;
            }
        }
        offset
    } else {
        0
    };
    let start = boundary_before(text, range.start.saturating_sub(CONTEXT)).max(body);
    let end = boundary(text, range.end.saturating_add(CONTEXT));
    text.get(start..end).unwrap_or_default().trim().to_owned()
}

/// One question of the assistant, kept so a test can see what was asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub instruction: String,
    pub note: String,
    pub properties: Vec<(String, String)>,
    pub snapshot: Snapshot,
}
impl Ask {
    /// The user message of the request.
    pub fn user(&self) -> String {
        let mut parts = vec![format!("Instruction: {}", self.instruction.trim())];
        if !self.note.is_empty() {
            parts.push(format!("The note is {}", self.note));
        }
        if !self.properties.is_empty() {
            let list: Vec<String> = self.properties.iter().map(|(key, value)| format!("{key}: {value}")).collect();
            parts.push(format!("Its properties:\n{}", list.join("\n")));
        }
        if !self.snapshot.context.is_empty() {
            parts.push(format!("The note around the selection:\n{}", self.snapshot.context));
        }
        parts.push(format!("The selection:\n{}", self.snapshot.selected));
        parts.join("\n\n")
    }
}

/// The front matter of the note as key and value, for the request.
pub fn properties(text: &str) -> Vec<(String, String)> {
    olivin_markdown::properties(text).into_iter().map(|p| (p.key, value(&p.value))).collect()
}
/// The value of a property as one line.
fn value(value: &olivin_markdown::PropertyValue) -> String {
    use olivin_markdown::PropertyValue as V;
    match value {
        V::Text(text) | V::Date(text) | V::DateTime(text) | V::Other(text) => text.clone(),
        V::List(items) => items.join(", "),
        V::Number(number) => number.to_string(),
        V::Checkbox(on) => on.to_string(),
    }
}

/// The reply without surrounding blanks and without a code fence around it.
pub fn clean(reply: &str) -> String {
    let trimmed = reply.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed.to_owned();
    };
    let body = rest.split_once('\n').map_or("", |(_, body)| body).trim_end();
    body.strip_suffix("```").unwrap_or(body).trim().to_owned()
}

/// The date `{{date}}` becomes: today in the local calendar, as `YYYY-MM-DD`.
pub fn today() -> String {
    olivin_vault::format(&olivin_vault::now(), "YYYY-MM-DD")
}

/// The prompt of a template with the placeholders of the selection filled in,
/// dated today; [`fill_on`] names the day instead.
pub fn fill(template: &str, selection: &str, note: &str) -> String {
    fill_on(template, selection, note, &today())
}

/// The same, on `date`: the one place a test can inject the day, so a check of
/// `{{date}}` does not depend on the day it runs.
pub fn fill_on(template: &str, selection: &str, note: &str, date: &str) -> String {
    let path = VaultPath::new(note);
    let title = path.as_ref().map_or(note, |path| match path.extension() {
        Some(ext) if ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown") => path.stem(),
        _ => path.file_name(),
    });
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let filled = after.split_once("}}").and_then(|(inner, tail)| {
            let value = match inner.trim() {
                "selection" => selection,
                "note" => note,
                "title" => title,
                "date" => date,
                _ => return None,
            };
            Some((value, tail))
        });
        match filled {
            // One pass: the value goes in as text, so a placeholder the selection
            // or the note itself carries is not filled in turn.
            Some((value, tail)) => {
                out.push_str(value);
                rest = tail;
            }
            // A placeholder of another tool, or a typo, stays byte for byte.
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Keep `prompt` as the newest of `list`, without repeats and at most ten.
pub fn remember(list: &mut Vec<String>, prompt: &str) {
    let prompt = prompt.trim();
    if prompt.is_empty() || list.first().is_some_and(|first| first == prompt) {
        return;
    }
    list.retain(|entry| entry != prompt);
    list.insert(0, prompt.to_owned());
    list.truncate(super::config::RECENT);
}

/// The credential store account of an endpoint, so a trailing slash loses nothing.
///
/// The URL parser lowercases the scheme and the host, which are case insensitive,
/// and keeps the case of the path, which is not: two notes are not one because a
/// capital letter went missing.
pub(crate) fn account(endpoint: &str) -> String {
    let trimmed = endpoint.trim();
    match reqwest::Url::parse(trimmed) {
        Ok(url) => url.as_str().trim_end_matches('/').to_owned(),
        Err(_) => trimmed.trim_end_matches('/').to_owned(),
    }
}
/// PKMer credentials belong only to these exact HTTPS service endpoints.
fn is_pkmer_endpoint(endpoint: &str) -> bool {
    matches!(
        endpoint.trim(),
        "https://newapi.pkmer.cn"
            | "https://newapi.pkmer.cn/"
            | "https://newapi.pkmer.cn/v1"
            | "https://newapi.pkmer.cn/v1/"
    )
}

#[cfg(test)]
mod pkmer_endpoint_tests {
    use super::is_pkmer_endpoint;

    #[test]
    fn pkmer_token_is_limited_to_exact_service_endpoint() {
        for endpoint in [
            "https://newapi.pkmer.cn",
            "https://newapi.pkmer.cn/",
            "https://newapi.pkmer.cn/v1",
            "https://newapi.pkmer.cn/v1/",
        ] {
            assert!(is_pkmer_endpoint(endpoint), "{endpoint}");
        }
        for endpoint in [
            "http://newapi.pkmer.cn",
            "https://newapi.pkmer.cn.evil.test",
            "https://newapi.pkmer.cn@evil.test",
            "https://user@newapi.pkmer.cn",
            "https://newapi.pkmer.cn:443",
            "https://newapi.pkmer.cn:444",
            "https://newapi.pkmer.cn/v1?x=y",
            "https://newapi.pkmer.cn/v1#x",
            "https://newapi.pkmer.cn/v1/../other",
            "https://newapi.pkmer.cn/other",
        ] {
            assert!(!is_pkmer_endpoint(endpoint), "{endpoint}");
        }
    }
}

/// The key of an endpoint, from the system credential store only.
pub fn read_key(endpoint: &str) -> Option<String> {
    if cfg!(test) {
        return None;
    }
    if is_pkmer_endpoint(endpoint)
        && let Some(token) = pkmer::token()
    {
        return Some(token);
    }
    keyring::Entry::new(KEYRING, &account(endpoint)).ok()?.get_password().ok().filter(|key| !key.trim().is_empty())
}
/// Keep `key` in the system credential store; an empty key forgets it.
pub fn write_key(endpoint: &str, key: &str) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let entry = keyring::Entry::new(KEYRING, &account(endpoint))
        .map_err(|error| format!("The credential store is unavailable: {error}"))?;
    if key.trim().is_empty() {
        let _ = entry.delete_credential();
        return Ok(());
    }
    entry.set_password(key.trim()).map_err(|error| format!("The key was not saved: {error}"))
}
/// Forget the key of an endpoint.
pub fn clear_key(endpoint: &str) -> Result<(), String> {
    write_key(endpoint, "")
}
