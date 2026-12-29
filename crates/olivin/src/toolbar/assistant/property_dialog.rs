//! The properties of a note, filled in by the writing assistant.
//!
//! The user names the properties — one a line, or the keys the notes beside this one already use (their names
//! only, never their text) — and how each one should read. Nothing leaves the computer before the assistant is
//! on *and* the user agreed to send the note. The whole note goes with the request, because a property such as a
//! date, a place or a topic often follows from its last lines; nothing else about the note does, and no other
//! file of the vault is sent.
//!
//! The answer is only a preview: the note changes when the user asks for it, as one undo step over the smallest
//! range that holds the change, and only while the note still says what the question read. A property the note
//! already has is never touched, and a front matter that cannot be read, a value a property cannot hold or a
//! reply that is not the JSON we asked for is refused instead of guessed at.
//!
//! Known limits: a note in the reading mode takes no properties, and a request whose note, tab or assistant
//! settings changed while it was out is dropped, so the user asks again rather than reading an answer about
//! another text.

use std::collections::BTreeSet;

use olivin_core::Edit;

use super::properties::{self, Field, Typed};
use super::*;

/// What the field for the language says when the user leaves it alone.
const LANGUAGE_NOTE: &str = "the same language as the note";
/// How many notes beside the open one are read for the names of their properties.
const SIBLINGS: usize = 20;
/// How many names the notes beside the open one may offer.
const NAMES: usize = 12;

/// The dialog that fills the properties of a note.
pub(super) struct PropertyDialog {
    /// The note the question is about.
    pub path: VaultPath,
    /// The specific editor the dialog belongs to.
    pub view: Entity<Editor>,
    /// The text of the note when the question left, so a stale answer is told from a fresh one.
    pub note: String,
    /// The properties the question asked for.
    pub sent: Vec<Field>,
    /// The properties one a line: a name, or a name and what it should hold.
    pub names: Entity<Editor>,
    /// The language of the values, empty for the language of the note.
    pub language: Entity<Editor>,
    /// The values the service offered, waiting for the user.
    pub preview: Vec<(String, Typed)>,
    pub status: String,
    pub failed: bool,
    pub consent: bool,
}

impl Workspace {
    /// Open the dialog that fills the properties of the active note.
    ///
    /// The names come from the notes in the same folder, as names only: what those notes hold is their own
    /// business and is never read out of them.
    pub(crate) fn assistant_properties_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self.active.and_then(|index| self.tabs.get(index)).and_then(|tab| match &tab.kind {
            TabKind::Note(view) => tab.path().cloned().map(|path| (path, view.clone())),
            _ => None,
        });
        let Some((path, view)) = opened else {
            return self.report("Open a note before you ask the writing assistant for its properties", cx);
        };
        let config = self.toolbar.config.ai.clone();
        if !config.enabled {
            return self.report("The writing assistant is off. Turn it on in Settings, Editing toolbar, AI", cx);
        }
        let (status, failed, consent) = if !config.consent {
            ("Agree to send the note to the service before the first request".to_owned(), false, true)
        } else {
            match ai::endpoint_url(&config.endpoint) {
                Ok(_) => (String::new(), false, false),
                Err(error) => (error, true, false),
            }
        };
        let names = sibling_names(&self.session, &path).join("\n");
        let names = cx.new(|cx| Editor::new(names, cx));
        cx.observe(&names, |_, _, cx| cx.notify()).detach();
        let language = cx.new(|cx| Editor::single_line(String::new(), LANGUAGE_NOTE, cx));
        cx.observe(&language, |_, _, cx| cx.notify()).detach();
        window.focus(&names.focus_handle(cx));
        // One question at a time: the other dialogs of the assistant close.
        self.toolbar.assistant.close();
        self.toolbar.assistant.board = None;
        self.toolbar.assistant.properties = Some(PropertyDialog {
            path,
            view,
            note: String::new(),
            sent: Vec::new(),
            names,
            language,
            preview: Vec::new(),
            status,
            failed,
            consent,
        });
        cx.notify();
    }

    /// Ask the service for the properties of the note of the dialog.
    pub(crate) fn assistant_properties_send(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.toolbar.assistant.busy || self.toolbar.assistant.properties.is_none() {
            return;
        }
        let config = self.toolbar.config.ai.clone();
        if !config.on() {
            let status = if config.enabled {
                "Agree to send the note to the service first".to_owned()
            } else {
                "Turn the writing assistant on in Settings, Editing toolbar, AI".to_owned()
            };
            return self.properties_notice(status, true, cx);
        }
        let endpoint = config.endpoint.trim().to_owned();
        if endpoint.is_empty() {
            return self.properties_notice(
                "Name the endpoint of the service in Settings, Editing toolbar, AI".to_owned(),
                true,
                cx,
            );
        }
        if let Err(error) = ai::endpoint_url(&endpoint) {
            return self.properties_notice(error, true, cx);
        }
        let Some(dialog) = self.toolbar.assistant.properties.as_ref() else { return };
        let typed = dialog.names.read(cx).text().to_owned();
        let asked = dialog.language.read(cx).text().trim().to_owned();
        let path = dialog.path.clone();
        let fields = match fields_of(&typed) {
            Ok(fields) if fields.is_empty() => {
                return self.properties_notice("Name at least one property, one a line".to_owned(), true, cx);
            }
            Ok(fields) => fields,
            Err(error) => return self.properties_notice(sentence(error), true, cx),
        };
        let language = (!asked.is_empty()).then_some(asked);
        let opened = self.active.and_then(|index| self.tabs.get(index)).and_then(|tab| match &tab.kind {
            TabKind::Note(view) if tab.path() == Some(&path) && *view == dialog.view => Some(view.clone()),
            _ => None,
        });
        let Some(view) = opened else {
            return self.properties_notice(
                "The note of the dialog is no longer open. Ask again for its properties".to_owned(),
                true,
                cx,
            );
        };
        let note = view.read(cx).text().to_owned();
        let user = properties::prompt(&fields, language.as_deref(), &note);
        if let Some(dialog) = self.toolbar.assistant.properties.as_mut() {
            // The answer belongs to the text this question read.
            dialog.note = note;
            dialog.sent = fields;
            dialog.preview.clear();
            dialog.status = "Asking the service for an answer…".to_owned();
            dialog.failed = false;
        }
        let mut config = config;
        config.model = config.routing.model_for(ai::routing::Task::Reasoning, &config.model).to_owned();
        let transport = self.toolbar.assistant.transport.clone();
        self.toolbar.assistant.generation = self.toolbar.assistant.generation.wrapping_add(1);
        let generation = self.toolbar.assistant.generation;
        self.toolbar.assistant.busy = true;
        cx.notify();
        let work = cx.background_spawn(async move {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "The assistant could not start a request".to_owned())?;
            let key = ai::read_key(&endpoint);
            runtime.block_on(complete(transport, config, key, user, properties::SYSTEM))
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| this.assistant_properties_reply(generation, answer, cx)).ok();
        })
        .detach();
    }

    /// Take the answer of a request for properties, unless the note it is about moved on.
    fn assistant_properties_reply(&mut self, generation: u64, answer: Result<String, String>, cx: &mut Context<Self>) {
        if generation != self.toolbar.assistant.generation {
            return;
        }
        self.toolbar.assistant.busy = false;
        let Some(dialog) = self.toolbar.assistant.properties.as_ref() else { return };
        let current = self.active.and_then(|index| self.tabs.get(index)).and_then(|tab| match &tab.kind {
            TabKind::Note(view) if *view == dialog.view => Some(view.read(cx).text().to_owned()),
            _ => None,
        });
        let Some(dialog) = self.toolbar.assistant.properties.as_mut() else { return };
        let Some(text) = current else {
            dialog.status = "The note of the question is no longer open. Ask again for its properties".to_owned();
            dialog.failed = true;
            dialog.preview.clear();
            return cx.notify();
        };
        if text != dialog.note {
            dialog.status = "The note changed since the question. Ask again for its properties".to_owned();
            dialog.failed = true;
            dialog.preview.clear();
            return cx.notify();
        }
        match answer {
            Ok(reply) => match properties::preview(&dialog.note, &dialog.sent, &reply) {
                Ok(values) if values.is_empty() => {
                    dialog.status = "The service offered no property the note does not have".to_owned();
                    dialog.failed = false;
                    dialog.preview.clear();
                }
                Ok(values) => {
                    dialog.status = "The values are ready: fill in the note".to_owned();
                    dialog.failed = false;
                    dialog.preview = values;
                }
                Err(error) => {
                    dialog.status = sentence(error);
                    dialog.failed = true;
                    dialog.preview.clear();
                }
            },
            Err(error) => {
                dialog.status = error;
                dialog.failed = true;
                dialog.preview.clear();
            }
        }
        cx.notify();
    }

    /// Fill the values of the preview into the note, as one undo step.
    pub(crate) fn assistant_properties_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.toolbar.assistant.properties.as_ref() else { return };
        let (empty, path, expected, values, original) = (
            dialog.preview.is_empty(),
            dialog.path.clone(),
            dialog.note.clone(),
            dialog.preview.clone(),
            dialog.view.clone(),
        );
        if empty {
            return self.properties_notice("Ask the service for the values first".to_owned(), true, cx);
        }
        let opened = self.active.and_then(|index| self.tabs.get(index)).and_then(|tab| match &tab.kind {
            TabKind::Note(view) if tab.path() == Some(&path) && *view == original => Some(view.clone()),
            _ => None,
        });
        let Some(view) = opened else {
            self.assistant_properties_close(window, cx);
            return self.report("The note of the values is no longer open", cx);
        };
        if view.read(cx).mode() == Mode::Reading {
            return self.properties_notice(
                "Leave the reading mode before the properties change the note".to_owned(),
                true,
                cx,
            );
        }
        let text = view.read(cx).text().to_owned();
        if text != expected {
            return self.properties_notice(
                "The note changed since the question. Ask again for its properties".to_owned(),
                true,
                cx,
            );
        }
        let filled = match properties::apply(&text, &values) {
            Ok(filled) => filled,
            Err(error) => return self.properties_notice(sentence(error), true, cx),
        };
        let Some(edit) = between(&text, &filled) else {
            return self.properties_notice("The values are already in the note".to_owned(), false, cx);
        };
        if !view.update(cx, |editor, cx| editor.edit(&edit, cx)) {
            return self.properties_notice("The values do not fit the note".to_owned(), true, cx);
        }
        self.assistant_properties_close(window, cx);
        self.report(format!("Filled in the properties of {}", path.as_str()), cx);
    }

    /// Agree to send the note, so the next request may leave the computer.
    pub(crate) fn assistant_properties_consent(&mut self, cx: &mut Context<Self>) {
        self.toolbar.config.ai.consent = true;
        self.save_settings(cx);
        if let Some(dialog) = self.toolbar.assistant.properties.as_mut() {
            dialog.consent = false;
            dialog.failed = false;
            dialog.status = "The assistant is on: ask the service for the values".to_owned();
        }
        cx.notify();
    }

    /// Close the dialog, keeping the note as it is.
    pub(crate) fn assistant_properties_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.toolbar.assistant.properties.take().is_none() {
            return;
        }
        // An answer that is still out belongs to a dialog that no longer exists.
        self.toolbar.assistant.generation = self.toolbar.assistant.generation.wrapping_add(1);
        self.toolbar.assistant.busy = false;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// The keys of the dialog: fill the note in, and close it.
    ///
    /// Enter stays with the fields of the dialog, which are lines of their own; only the secondary modifier
    /// takes the values.
    pub(super) fn assistant_properties_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(dialog) = self.toolbar.assistant.properties.as_ref() else { return false };
        let ready = !dialog.preview.is_empty();
        let key = &event.keystroke;
        match key.key.as_str() {
            "escape" => self.assistant_properties_close(window, cx),
            "enter" if key.modifiers.secondary() && ready => self.assistant_properties_apply(window, cx),
            _ => return false,
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
        true
    }

    /// Set the status line of the dialog and say whether it is a failure.
    fn properties_notice(&mut self, status: String, failed: bool, cx: &mut Context<Self>) {
        if let Some(dialog) = self.toolbar.assistant.properties.as_mut() {
            dialog.status = status;
            dialog.failed = failed;
        }
        cx.notify();
    }

    /// The dialog that fills the properties of a note, drawn over the document.
    pub(in crate::workspace) fn assistant_properties_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.toolbar.assistant.properties.as_ref()?;
        let colors = theme(cx).clone();
        let fields: AnyElement = match fields_of(dialog.names.read(cx).text()) {
            Ok(fields) if fields.is_empty() => named(
                div().text_size(FONT_UI_SMALLER).text_color(colors.text_faint).child("No property named yet"),
                "assistant-properties-fields",
            )
            .into_any_element(),
            Ok(fields) => {
                let mut list = div().flex().flex_col().gap_1();
                for field in fields {
                    let line = match field.instruction.as_deref() {
                        Some(instruction) => format!("{} — {instruction}", field.name),
                        None => field.name.clone(),
                    };
                    list = list.child(div().text_size(FONT_UI_SMALLER).text_color(colors.text_muted).child(line));
                }
                named(list, "assistant-properties-fields").into_any_element()
            }
            Err(error) => named(
                div().text_size(FONT_UI_SMALLER).text_color(colors.error).child(sentence(error)),
                "assistant-properties-fields",
            )
            .into_any_element(),
        };
        let result: AnyElement = if dialog.preview.is_empty() {
            named(
                div().p_2().text_size(FONT_UI_SMALLER).text_color(colors.text_faint).child(
                    if self.toolbar.assistant.busy { "Waiting for the service…" } else { "The values appear here" },
                ),
                "assistant-properties-result",
            )
            .into_any_element()
        } else {
            let mut list = div().flex().flex_col().gap_1();
            for (name, value) in &dialog.preview {
                list = list.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(FONT_UI_SMALLER)
                        .child(div().w(px(140.)).text_color(colors.text_muted).child(name.clone()))
                        .child(div().flex_1().text_color(colors.text).child(value.shown())),
                );
            }
            named(
                div().h(px(120.)).p_2().bg(colors.background).rounded(RADIUS_S).child(list),
                "assistant-properties-result",
            )
            .overflow_y_scroll()
            .into_any_element()
        };
        let status = named(
            div()
                .text_size(FONT_UI_SMALLER)
                .text_color(if dialog.failed { colors.error } else { colors.text_muted })
                .child(dialog.status.clone()),
            "assistant-properties-status",
        );
        let send = div().flex().items_center().gap_2().child(row(
            "assistant-properties-send",
            "Ask the service",
            false,
            cx,
            |this, window, cx| this.assistant_properties_send(window, cx),
        ));
        let buttons = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1())
            .child(row("assistant-properties-close", "Close", false, cx, |this, window, cx| {
                this.assistant_properties_close(window, cx)
            }))
            .child(row("assistant-properties-apply", "Fill in the note", false, cx, |this, window, cx| {
                this.assistant_properties_apply(window, cx)
            }));
        let consent = dialog.consent.then(|| {
            named(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_size(FONT_UI_SMALLER)
                    .text_color(colors.text_muted)
                    .child(
                        "The whole note is sent to the service you configured, so its values can follow from its \
text. Nothing else leaves this computer: not its folder, and not the other notes in it.",
                    )
                    .child(row(
                        "assistant-properties-consent",
                        "I agree: send this note to the service",
                        false,
                        cx,
                        |this, _, cx| this.assistant_properties_consent(cx),
                    )),
                "assistant-properties-permission",
            )
        });
        let panel = named(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .w(px(620.))
                .bg(colors.surface)
                .rounded(RADIUS_M)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .text_size(FONT_UI_SMALL)
                                .text_color(colors.text)
                                .child("The properties of the note"),
                        )
                        .child(named(
                            div()
                                .text_size(FONT_UI_SMALLER)
                                .text_color(colors.text_faint)
                                .child(dialog.path.as_str().to_owned()),
                            "assistant-properties-name",
                        )),
                )
                .child(heading("One property a line: a name, or a name: what it should hold", &colors))
                .child(field("assistant-properties-names", &dialog.names, &colors).flex_none().h(px(86.)))
                .child(fields)
                .child(heading("The language of the values", &colors))
                .child(field("assistant-properties-language", &dialog.language, &colors).flex_none())
                .children(consent)
                .child(status)
                .child(result)
                .child(send)
                .child(buttons),
            "assistant-properties",
        );
        Some(panel.into_any_element())
    }
}

/// The properties of the lines of a field: one a line, the blank ones skipped.
fn fields_of(text: &str) -> Result<Vec<Field>, String> {
    let mut fields = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let field = Field::of(line)
            .ok_or_else(|| format!("a line is no property: \"{line}\" — a name, or a name: what it should hold"))?;
        fields.push(field);
    }
    Ok(fields)
}

/// The names of the properties the notes beside `path`, in its folder, already have.
///
/// Only the keys are kept: what those notes say stays in them, and the text is dropped as soon as its keys are.
fn sibling_names(session: &Session, path: &VaultPath) -> Vec<String> {
    let folder = path.as_str().rsplit_once('/').map(|(folder, _)| folder);
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut read = 0;
    for entry in session.entries() {
        if entry.is_dir || entry.path == *path || entry.path.extension() != Some("md") {
            continue;
        }
        if entry.path.as_str().rsplit_once('/').map(|(folder, _)| folder) != folder {
            continue;
        }
        if read >= SIBLINGS || names.len() >= NAMES {
            break;
        }
        read += 1;
        let Ok(text) = session.read_note(&entry.path) else { continue };
        for property in olivin_markdown::properties(&text) {
            let name = property.key.trim().to_owned();
            if !name.is_empty() {
                names.insert(name);
            }
        }
    }
    names.into_iter().take(NAMES).collect()
}

/// The change that turns `old` into `new`, or `None` when they say the same.
///
/// The range is as small as the two texts allow, so a note keeps its folds and its caret.
fn between(old: &str, new: &str) -> Option<Edit> {
    if old == new {
        return None;
    }
    let mut front = 0;
    for (left, right) in old.chars().zip(new.chars()) {
        if left != right {
            break;
        }
        front += left.len_utf8();
    }
    let mut back = 0;
    let rest_old = old.get(front..)?;
    let rest_new = new.get(front..)?;
    for (left, right) in rest_old.chars().rev().zip(rest_new.chars().rev()) {
        if left != right {
            break;
        }
        back += left.len_utf8();
    }
    let range = front..old.len().checked_sub(back)?;
    let text = new.get(front..new.len().checked_sub(back)?)?.to_owned();
    Some(Edit { range, text })
}

/// A message of a failure as a sentence, with its first letter as a capital.
fn sentence(text: String) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
        None => text,
    }
}

#[cfg(test)]
impl Workspace {
    /// The status line of the open property dialog, and whether it failed.
    pub(crate) fn assistant_properties_state_for_test(&self) -> Option<(String, bool)> {
        self.toolbar.assistant.properties.as_ref().map(|dialog| (dialog.status.clone(), dialog.failed))
    }

    /// The values of the open property dialog, as the user reads them.
    pub(crate) fn assistant_properties_preview_for_test(&self) -> Option<Vec<(String, String)>> {
        self.toolbar
            .assistant
            .properties
            .as_ref()
            .map(|dialog| dialog.preview.iter().map(|(name, value)| (name.clone(), value.shown())).collect())
    }

    /// The properties the open dialog asks for, as the user typed them.
    pub(crate) fn assistant_properties_names_for_test(&self, cx: &App) -> Option<Vec<String>> {
        let dialog = self.toolbar.assistant.properties.as_ref()?;
        fields_of(dialog.names.read(cx).text()).ok().map(|fields| fields.into_iter().map(|field| field.name).collect())
    }

    /// The language of the values, as the user typed it.
    pub(crate) fn assistant_properties_language_for_test(&self, cx: &App) -> Option<String> {
        let dialog = self.toolbar.assistant.properties.as_ref()?;
        Some(dialog.language.read(cx).text().to_owned())
    }

    /// The note the open dialog would fill in.
    pub(crate) fn assistant_properties_for_test(&self) -> Option<String> {
        self.toolbar.assistant.properties.as_ref().map(|dialog| dialog.path.as_str().to_owned())
    }

    /// The request of the dialog that is still out, or the last one.
    pub(crate) fn assistant_properties_generation_for_test(&self) -> u64 {
        self.toolbar.assistant.generation
    }

    /// Hands the open property dialog an answer, and the text the question read.
    pub(crate) fn assistant_properties_note_for_test(&mut self, note: &str) {
        if let Some(dialog) = self.toolbar.assistant.properties.as_mut() {
            dialog.note = note.to_owned();
        }
    }

    /// Hands the open property dialog an answer, as one that arrives out of order does.
    pub(crate) fn assistant_properties_reply_for_test(
        &mut self,
        generation: u64,
        answer: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        self.assistant_properties_reply(generation, answer, cx);
    }
}

#[cfg(test)]
#[path = "property_dialog_tests.rs"]
mod property_dialog_tests;
