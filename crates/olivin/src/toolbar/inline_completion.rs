//! The words the writing assistant offers at the caret, and where they come from.
//!
//! Nothing leaves the computer before the assistant is on *and* the user agreed
//! to send text ([`Ai::on`]). A request carries the name of the note and the few
//! lines before the caret, never the whole note and never a selection.
//!
//! The answer does not change the note. It becomes the muted suffix of the
//! editor, which Tab takes as one undoable edit and Escape drops; an edit or a
//! move of the caret drops it too (`olivin_editor::Completion`).
//!
//! Two ways ask: the command asks at once, and every edit asks after the typing
//! rests, so a pause in the typing costs one request and not one per key. An
//! answer is thrown away when the note, the caret or the settings of the
//! assistant changed while it was out. Nothing is asked in the reading mode, with
//! a selection, on a note without text before the caret, or while the assistant
//! is off; there is no setting of its own here.

use super::*;
use gpui::WeakEntity;
use sha2::{Digest, Sha256};

/// How long the typing rests before a request goes out.
const DEBOUNCE: Duration = Duration::from_millis(500);
/// How many lines before the caret a request carries.
const CONTEXT_LINES: usize = 8;
/// How many characters before the caret a request carries, at most.
const CONTEXT_CHARS: usize = 600;
/// How many characters of an answer the suffix shows, at most.
const SUFFIX_CHARS: usize = 200;
/// What the service is asked for, before the note it is asked about.
const INSTRUCTION: &str = "Continue the note where its text stops. Answer with the words that \
come next only: no repeat of the text, no explanation, no quotes, and no line break.";

/// The one request that may be out, and the count that tells the answers apart.
#[derive(Default)]
pub(crate) struct Inline {
    /// Counts the requests, so that only the newest answer is taken.
    generation: u64,
    /// The request that is out, if any.
    asked: Option<Asked>,
}

/// What a request was made for: the note, the caret and the service of that moment.
struct Asked {
    /// The note the request was made on.
    view: WeakEntity<Editor>,
    /// The caret the answer belongs behind.
    at: usize,
    /// The text of that moment, so that an answer to other text is dropped.
    digest: Vec<u8>,
    /// The settings of the assistant, so that a changed service drops the answer.
    service: Ai,
}

impl Asked {
    /// Whether this answer still belongs to what the user is looking at.
    fn stands(&self, in_front: bool, text: &str, cursor: usize, service: &Ai) -> bool {
        in_front && self.at == cursor && self.service == *service && self.digest == digest(text)
    }
}

impl Workspace {
    /// Ask for the words after the caret at once: the command of the user.
    pub(crate) fn inline_now(&mut self, cx: &mut Context<Self>) {
        self.inline_ask(true, cx);
    }

    /// Ask for the words after the caret once the typing rests: the path of every edit.
    pub(crate) fn inline_typed(&mut self, cx: &mut Context<Self>) {
        self.inline_ask(false, cx);
    }

    /// Count a request and either send it now or when the typing has stopped.
    fn inline_ask(&mut self, now: bool, cx: &mut Context<Self>) {
        self.toolbar.inline.generation = self.toolbar.inline.generation.wrapping_add(1);
        let generation = self.toolbar.inline.generation;
        self.toolbar.inline.asked = None;
        if now {
            self.inline_send(generation, true, cx);
            return;
        }
        if !self.toolbar.config.ai.on() || !self.toolbar.config.ai.inline_after_pause {
            // No timer at all while the assistant is off: this runs on every key.
            return;
        }
        // A pause belongs to the editor and caret that produced the edit, not
        // whichever note happens to be active when the timer fires.
        let Some(view) = self.toolbar_editor() else { return };
        let editor = view.read(cx);
        let at = editor.cursor();
        let version = editor.text_version();
        let service = self.toolbar.config.ai.clone();
        let view = view.downgrade();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if this.toolbar.inline.generation != generation || this.toolbar.config.ai != service {
                    return;
                }
                let Some(view) = view.upgrade() else { return };
                let editor = view.read(cx);
                if this.toolbar_editor().as_ref() == Some(&view)
                    && editor.text_version() == version
                    && editor.cursor() == at
                    && editor.mode() != Mode::Reading
                    && editor.selection().is_empty()
                {
                    this.inline_send(generation, false, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Ask the service for the words after the caret, when everything says yes.
    ///
    /// `manual` says whether the user asked, and only then is a refusal explained.
    fn inline_send(&mut self, generation: u64, manual: bool, cx: &mut Context<Self>) {
        let config = self.toolbar.config.ai.clone();
        if !config.on() || (!manual && !config.inline_after_pause) {
            if manual {
                let status = if config.enabled {
                    "Agree to send the note to the service first"
                } else {
                    "Turn the writing assistant on in Settings, Editing toolbar, AI"
                };
                self.report(status, cx);
            }
            return;
        }
        let endpoint = config.endpoint.trim().to_owned();
        if endpoint.is_empty() {
            if manual {
                self.report("Name the endpoint of the service in Settings, Editing toolbar, AI", cx);
            }
            return;
        }
        if let Err(error) = ai::endpoint_url(&endpoint) {
            if manual {
                self.report(error, cx);
            }
            return;
        }
        let Some(view) = self.toolbar_editor() else {
            if manual {
                self.report("Open a note before you ask for a completion", cx);
            }
            return;
        };
        let path = self
            .tabs
            .iter()
            .find(|tab| matches!(&tab.kind, TabKind::Note(editor) if editor == &view))
            .and_then(|tab| tab.path());
        let Some(path) = path else {
            if manual {
                self.report("Open a note before you ask for a completion", cx);
            }
            return;
        };
        let (text, cursor, mode, selection) = {
            let editor = view.read(cx);
            (editor.text().to_owned(), editor.cursor(), editor.mode(), editor.selection())
        };
        if mode == Mode::Reading {
            if manual {
                self.report("A note in the reading mode has no completion to offer", cx);
            }
            return;
        }
        if selection.start != selection.end {
            if manual {
                self.report("Take the selection away to ask for a completion", cx);
            }
            return;
        }
        let Some(prefix) = text.get(..cursor) else {
            if manual {
                self.report("The caret does not stand between two characters of the note", cx);
            }
            return;
        };
        let context = context(prefix);
        if context.trim().is_empty() {
            if manual {
                self.report("Put the caret after some text to ask for a completion", cx);
            }
            return;
        }
        let asked = Asked { view: view.downgrade(), at: cursor, digest: digest(&text), service: config.clone() };
        self.toolbar.inline.asked = Some(asked);
        let user = prompt(&path, &context);
        let mut request = config.clone();
        let model = request.routing.model_for(ai::routing::Task::Completion, &request.model).to_owned();
        request.model = model;
        let transport = self.toolbar.assistant.transport.clone();
        let work = cx.background_spawn(async move {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "The assistant could not start a request".to_owned())?;
            let key = ai::read_key(&endpoint);
            runtime.block_on(assistant::complete(transport, request, key, user, INSTRUCTION))
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| this.inline_reply(generation, answer, cx)).ok();
        })
        .detach();
    }

    /// Offer the answer as the suffix of the note, when it still belongs to it.
    fn inline_reply(&mut self, generation: u64, answer: Result<String, String>, cx: &mut Context<Self>) {
        if generation != self.toolbar.inline.generation {
            return;
        }
        let Some(asked) = self.toolbar.inline.asked.take() else {
            return;
        };
        let Some(view) = asked.view.upgrade() else {
            return;
        };
        let in_front = self.toolbar_editor().as_ref() == Some(&view);
        let stands = {
            let editor = view.read(cx);
            let selection = editor.selection();
            editor.mode() != Mode::Reading
                && selection.start == selection.end
                && asked.stands(in_front, editor.text(), editor.cursor(), &self.toolbar.config.ai)
        };
        if !stands {
            return;
        }
        let reply = match answer {
            Ok(reply) => reply,
            Err(error) => {
                self.report(format!("The service could not answer: {error}"), cx);
                return;
            }
        };
        let words = suffix(&reply);
        if words.is_empty() {
            return;
        }
        view.update(cx, move |editor, cx| editor.set_completion(asked.at, words, cx));
    }
}

/// The digest of the text of a note, to recognise what a request was made for.
fn digest(text: &str) -> Vec<u8> {
    Sha256::digest(text.as_bytes()).to_vec()
}

/// The end of `prefix`: its last few lines, and of those its last few characters.
fn context(prefix: &str) -> String {
    let mut lines: Vec<&str> = prefix.lines().rev().take(CONTEXT_LINES).collect();
    lines.reverse();
    tail(&lines.join("\n"), CONTEXT_CHARS)
}

/// The last `max` characters of `text`, cut between two characters.
fn tail(text: &str, max: usize) -> String {
    let count = text.chars().count();
    match count.checked_sub(max).filter(|skip| *skip > 0) {
        None => text.to_owned(),
        Some(skip) => {
            text.char_indices().nth(skip).and_then(|(at, _)| text.get(at..)).map_or_else(String::new, str::to_owned)
        }
    }
}

/// The question of a request: what to do, for which note, on which text.
fn prompt(path: &VaultPath, context: &str) -> String {
    format!(
        "Instruction: {INSTRUCTION}\n\nThe note is {}\n\nThe text before the caret ends with:\n{context}",
        path.as_str()
    )
}

/// The words of an answer that a suffix can show: its first line, trimmed and short.
fn suffix(reply: &str) -> String {
    ai::clean(reply).lines().next().unwrap_or_default().trim().chars().take(SUFFIX_CHARS).collect()
}

#[cfg(test)]
#[path = "inline_completion_tests.rs"]
mod inline_completion_tests;
