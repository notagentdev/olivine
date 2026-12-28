//! The writing assistant of the editing toolbar: one dialog, one request.
//!
//! Nothing leaves the computer before the user turned the assistant on *and*
//! agreed to send the selection. The selection is captured with the digest of
//! the note it came from, so an answer can never overwrite text that changed
//! while the request was out.
use super::super::base_menus::{field, heading, row};
use super::*;
use gpui::ClipboardItem;
use olivin_core::Edit;
use serde_json::Value;
#[cfg(test)]
use std::collections::VecDeque;

/// Where the answer comes from: a real service, or a fake one in tests.
#[derive(Clone, Default)]
pub(crate) enum Transport {
    #[default]
    Network,
    #[cfg(test)]
    Offline(std::sync::Arc<std::sync::Mutex<Offline>>),
}
/// The prepared answers and the written down questions of a test.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Offline {
    pub replies: VecDeque<Result<String, String>>,
    pub asks: Vec<String>,
}
#[derive(Default)]
pub(crate) struct Assistant {
    pub dialog: Option<Dialog>,
    pub transport: Transport,
    busy: bool,
    generation: u64,
}
/// How the answer changes the note.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Apply {
    /// Put the answer in place of the selection.
    Replace,
    /// Put the answer in a paragraph below the selection.
    Below,
}
pub(crate) struct Dialog {
    /// The name of the action, without its `ai:` prefix.
    pub action: &'static str,
    pub prompt: Entity<Editor>,
    pub snapshot: ai::Snapshot,
    pub note: String,
    pub properties: Vec<(String, String)>,
    pub result: Option<Entity<Editor>>,
    /// The answer as text, for the clipboard and for the note.
    pub text: String,
    pub status: String,
    pub failed: bool,
    /// True while the user has not agreed to send the selection.
    pub consent: bool,
}

impl Assistant {
    pub(in crate::workspace) fn close(&mut self) -> Option<Dialog> {
        let dialog = self.dialog.take()?;
        self.generation = self.generation.wrapping_add(1);
        self.busy = false;
        Some(dialog)
    }
}

impl Workspace {
    /// Open the assistant for `name` on the selection of the active note.
    pub(crate) fn assistant_open(&mut self, name: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.toolbar_editor() else {
            self.report("Open a note before you ask the writing assistant", cx);
            return;
        };
        let path = self
            .tabs
            .iter()
            .find(|tab| matches!(&tab.kind, TabKind::Note(editor) if editor == &view))
            .and_then(|tab| tab.path());
        let Some(path) = path else {
            self.report("Open a note before you ask the writing assistant", cx);
            return;
        };
        let config = self.toolbar.config.ai.clone();
        if !config.enabled {
            self.report("The writing assistant is off. Turn it on in Settings, Editing toolbar, AI", cx);
            return;
        }
        let text = view.read(cx).text().to_owned();
        let Some(snapshot) = ai::Snapshot::capture(&path, &text, view.read(cx).selection()) else {
            self.report("Select the text the assistant should work on first", cx);
            return;
        };
        let (status, failed, consent) = if !config.consent {
            ("Agree to send the selection to the service before the first request".to_owned(), false, true)
        } else {
            match ai::endpoint_url(&config.endpoint) {
                Ok(_) => (String::new(), false, false),
                Err(error) => (error, true, false),
            }
        };
        let prompt = cx.new(|cx| Editor::new(ai::instruction(name).to_owned(), cx));
        cx.observe(&prompt, |_, _, cx| cx.notify()).detach();
        window.focus(&prompt.focus_handle(cx));
        self.toolbar.assistant.close();
        self.toolbar.assistant.dialog = Some(Dialog {
            action: name,
            prompt,
            snapshot,
            note: path.as_str().to_owned(),
            properties: ai::properties(&text),
            result: None,
            text: String::new(),
            status,
            failed,
            consent,
        });
        cx.notify();
    }
    /// Open the assistant from a menu or a command id such as `ai:improve`.
    pub(crate) fn assistant_action(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = ai::action_of_id(id) else { return };
        self.assistant_open(action.name, window, cx);
    }
    /// Ask the service for the answer of the open dialog.
    pub(crate) fn assistant_send(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.toolbar.assistant.busy || self.toolbar.assistant.dialog.is_none() {
            return;
        }
        let config = self.toolbar.config.ai.clone();
        if !config.on() {
            let status = if config.enabled {
                "Agree to send the selection to the service first".to_owned()
            } else {
                "Turn the writing assistant on in Settings, Editing toolbar, AI".to_owned()
            };
            self.notice(status, true, cx);
            return;
        }
        let endpoint = config.endpoint.trim().to_owned();
        if endpoint.is_empty() {
            self.notice("Name the endpoint of the service in Settings, Editing toolbar, AI".to_owned(), true, cx);
            return;
        }
        if let Err(error) = ai::endpoint_url(&endpoint) {
            self.notice(error, true, cx);
            return;
        }
        let Some(dialog) = self.toolbar.assistant.dialog.as_ref() else { return };
        let typed = dialog.prompt.read(cx).text().trim().to_owned();
        let instruction = if typed.is_empty() { ai::instruction(dialog.action).to_owned() } else { typed };
        let ask = ai::Ask {
            instruction: instruction.clone(),
            note: dialog.note.clone(),
            properties: dialog.properties.clone(),
            snapshot: dialog.snapshot.clone(),
        };
        ai::remember(&mut self.toolbar.config.ai.recent, &instruction);
        self.save_settings(cx);
        let transport = self.toolbar.assistant.transport.clone();
        self.toolbar.assistant.generation = self.toolbar.assistant.generation.wrapping_add(1);
        let generation = self.toolbar.assistant.generation;
        self.toolbar.assistant.busy = true;
        if let Some(dialog) = self.toolbar.assistant.dialog.as_mut() {
            dialog.status = "Asking the service for an answer…".to_owned();
            dialog.failed = false;
        }
        cx.notify();
        let user = ask.user();
        let work = cx.background_spawn(async move {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "The assistant could not start a request".to_owned())?;
            let key = ai::read_key(&endpoint);
            runtime.block_on(complete(transport, config, key, user))
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| this.assistant_reply(generation, answer, cx)).ok();
        })
        .detach();
    }
    /// Take the answer of a request, unless a newer one replaced it.
    fn assistant_reply(&mut self, generation: u64, answer: Result<String, String>, cx: &mut Context<Self>) {
        if generation != self.toolbar.assistant.generation {
            return;
        }
        self.toolbar.assistant.busy = false;
        let Some(dialog) = self.toolbar.assistant.dialog.as_mut() else { return };
        match answer {
            Ok(reply) => {
                let text = ai::clean(&reply);
                if text.is_empty() {
                    dialog.status = "The service answered with nothing".to_owned();
                    dialog.failed = true;
                    dialog.result = None;
                    dialog.text.clear();
                } else {
                    let view = cx.new(|cx| {
                        let mut editor = Editor::new(text.clone(), cx);
                        editor.set_mode(Mode::Reading, cx);
                        editor
                    });
                    dialog.status = "The answer is ready: replace the selection or insert it below".to_owned();
                    dialog.failed = false;
                    dialog.result = Some(view);
                    dialog.text = text;
                }
            }
            Err(error) => {
                dialog.status = error;
                dialog.failed = true;
                dialog.result = None;
                dialog.text.clear();
            }
        }
        cx.notify();
    }
    /// Ask the same question again.
    pub(crate) fn assistant_retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.assistant_send(window, cx);
    }
    /// Agree to send the selection, so the next request may leave the computer.
    pub(crate) fn assistant_consent(&mut self, cx: &mut Context<Self>) {
        self.toolbar.config.ai.consent = true;
        self.save_settings(cx);
        if let Some(dialog) = self.toolbar.assistant.dialog.as_mut() {
            dialog.consent = false;
            dialog.failed = false;
            dialog.status = "The assistant is on: press Enter to ask".to_owned();
        }
        cx.notify();
    }
    /// Put the answer in the note: in place of the selection, or below it.
    pub(crate) fn assistant_apply(&mut self, how: Apply, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.toolbar.assistant.dialog.as_ref() else { return };
        if dialog.result.is_none() || dialog.text.is_empty() {
            return;
        }
        let snapshot = dialog.snapshot.clone();
        let answer = dialog.text.clone();
        let index = self.tabs.iter().position(|tab| tab.path() == Some(&snapshot.path));
        let opened = index.and_then(|index| self.tabs.get(index)).and_then(|tab| match &tab.kind {
            TabKind::Note(view) => Some(view.clone()),
            _ => None,
        });
        let Some(view) = opened else {
            self.report("The note of the answer is no longer open", cx);
            self.dismiss_modal(window, cx);
            return;
        };
        if view.read(cx).mode() == Mode::Reading {
            self.report("Leave the reading mode before the answer changes the note", cx);
            return;
        }
        if snapshot.stale(view.read(cx).text()) {
            self.notice("The note changed since the question. Ask again for this text".to_owned(), true, cx);
            return;
        }
        let edit = match how {
            Apply::Replace => Edit { range: snapshot.range.clone(), text: answer },
            Apply::Below => {
                let at = snapshot.range.end;
                Edit { range: at..at, text: format!("\n\n{answer}") }
            }
        };
        view.update(cx, |editor, cx| editor.edit(&edit, cx));
        self.dismiss_modal(window, cx);
    }
    /// Copy the answer to the clipboard.
    pub(crate) fn assistant_copy(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.toolbar.assistant.dialog.as_mut() else { return };
        if dialog.text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(dialog.text.clone()));
        dialog.status = "The answer is on the clipboard".to_owned();
        cx.notify();
    }
    /// Fill the prompt with the text of a template or of a kept prompt.
    fn assistant_fill(&mut self, template: &str, cx: &mut Context<Self>) {
        if let Some(dialog) = self.toolbar.assistant.dialog.as_mut() {
            let text = ai::fill(template, &dialog.snapshot.selected, &dialog.note);
            dialog.prompt.update(cx, |editor, cx| editor.set_text(text, cx));
        }
    }
    /// Find out whether the configured service answers at all.
    pub(crate) fn assistant_test(&mut self, cx: &mut Context<Self>) {
        let config = self.toolbar.config.ai.clone();
        if !config.on() {
            self.report("Turn on the writing assistant and agree to send text before the test", cx);
            return;
        }
        if ai::Format::of(&config.format).is_none() {
            self.report("Choose the format of the service in Settings, Editing toolbar, AI", cx);
            return;
        }
        let endpoint = config.endpoint.trim().to_owned();
        if let Err(error) = ai::endpoint_url(&endpoint) {
            self.report(error, cx);
            return;
        }
        let transport = self.toolbar.assistant.transport.clone();
        self.report("Asking the service whether it answers…", cx);
        let work = cx.background_spawn(async move {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "The assistant could not start a request".to_owned())?;
            let key = ai::read_key(&endpoint);
            runtime.block_on(complete(transport, config, key, "Reply with the single word OK.".to_owned()))
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| match answer {
                Ok(reply) => this.report(format!("The service answers: {}", beginning(&reply)), cx),
                Err(error) => this.report(error, cx),
            })
            .ok();
        })
        .detach();
    }
    /// Close the assistant, keeping the note as it is.
    pub(crate) fn assistant_dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.toolbar.assistant.close().is_none() {
            return;
        }
        self.focus_active(window, cx);
        cx.notify();
    }
    /// The keys of the assistant: send, apply, copy, retry and close.
    pub(crate) fn assistant_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.toolbar.assistant.dialog.is_none() {
            return false;
        }
        let key = &event.keystroke;
        let secondary = key.modifiers.secondary();
        let shift = key.modifiers.shift;
        let ready = self.toolbar.assistant.dialog.as_ref().is_some_and(|dialog| dialog.result.is_some());
        match key.key.as_str() {
            "escape" => self.assistant_dismiss(window, cx),
            "enter" if secondary && shift => self.assistant_apply(Apply::Below, window, cx),
            "enter" if secondary && ready => self.assistant_apply(Apply::Replace, window, cx),
            "enter" if !shift => self.assistant_send(window, cx),
            "c" if secondary && shift => self.assistant_copy(cx),
            "r" if secondary && shift => self.assistant_retry(window, cx),
            _ => return false,
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
        true
    }
    /// Set the status line of the open dialog and say whether it is a failure.
    fn notice(&mut self, status: String, failed: bool, cx: &mut Context<Self>) {
        if let Some(dialog) = self.toolbar.assistant.dialog.as_mut() {
            dialog.status = status;
            dialog.failed = failed;
        }
        cx.notify();
    }
    /// The dialog of the assistant, drawn over the document.
    pub(in crate::workspace) fn assistant_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.toolbar.assistant.dialog.as_ref()?;
        let colors = theme(cx).clone();
        let config = &self.toolbar.config.ai;
        let title = ai::action(dialog.action).map_or("Writing assistant", |action| action.title);
        let mut templates: Vec<AnyElement> = Vec::new();
        for (index, template) in config.templates.iter().enumerate() {
            let prompt = template.prompt.clone();
            templates.push(
                row(format!("assistant-template-{index}"), template.name.clone(), false, cx, move |this, _, cx| {
                    this.assistant_fill(&prompt, cx)
                })
                .into_any_element(),
            );
        }
        let mut recent: Vec<AnyElement> = Vec::new();
        for (index, kept) in config.recent.iter().enumerate() {
            let prompt = kept.clone();
            recent.push(
                row(format!("assistant-recent-{index}"), kept.clone(), false, cx, move |this, _, cx| {
                    this.assistant_fill(&prompt, cx)
                })
                .into_any_element(),
            );
        }
        let has_history = !templates.is_empty() || !recent.is_empty();
        let history = named(
            div()
                .flex()
                .flex_col()
                .h(px(if has_history { 108. } else { 0. }))
                .when(!templates.is_empty(), |list| list.child(heading("Templates", &colors)).children(templates))
                .when(!recent.is_empty(), |list| list.child(heading("Recent prompts", &colors)).children(recent)),
            "assistant-history",
        )
        .overflow_y_scroll();
        let answer: AnyElement = match &dialog.result {
            Some(view) => div().flex_1().child(view.clone()).into_any_element(),
            None => named(
                div().p_2().text_size(FONT_UI_SMALLER).text_color(colors.text_faint).child(if dialog.failed {
                    "No answer"
                } else if self.toolbar.assistant.busy {
                    "Waiting for the service…"
                } else {
                    "The answer appears here"
                }),
                "assistant-placeholder",
            )
            .into_any_element(),
        };
        let result = named(
            div().h(px(200.)).overflow_hidden().p_2().bg(colors.background).rounded(RADIUS_S).child(answer),
            "assistant-result",
        );
        let status = named(
            div().text_size(FONT_UI_SMALLER).text_color(colors.text_muted).child(dialog.status.clone()),
            "assistant-status",
        );
        let send = div().flex().items_center().gap_2().child(row(
            "assistant-send",
            "Ask the service",
            false,
            cx,
            |this, window, cx| this.assistant_send(window, cx),
        ));
        let buttons = div()
            .flex()
            .items_center()
            .gap_2()
            .child(row("assistant-test", "Test the service", false, cx, |this, _, cx| this.assistant_test(cx)))
            .child(div().flex_1())
            .child(row("assistant-cancel", "Close", false, cx, |this, window, cx| this.assistant_dismiss(window, cx)))
            .child(row("assistant-copy", "Copy", false, cx, |this, _, cx| this.assistant_copy(cx)))
            .child(row("assistant-retry", "Retry", false, cx, |this, window, cx| this.assistant_retry(window, cx)))
            .child(row("assistant-insert", "Insert below", false, cx, |this, window, cx| {
                this.assistant_apply(Apply::Below, window, cx)
            }))
            .child(row("assistant-replace", "Replace", false, cx, |this, window, cx| {
                this.assistant_apply(Apply::Replace, window, cx)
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
                        "Your selection, the note around it and its properties are sent to the service you configured.",
                    )
                    .child(row("assistant-consent", "I agree: send this to the service", false, cx, |this, _, cx| {
                        this.assistant_consent(cx)
                    })),
                "assistant-permission",
            )
        });
        let panel = named(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .w(px(560.))
                .bg(colors.surface)
                .rounded(RADIUS_M)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().text_size(FONT_UI_SMALL).text_color(colors.text).child(title))
                        .child(named(
                            div().text_size(FONT_UI_SMALLER).text_color(colors.text_faint).child(dialog.note.clone()),
                            "assistant-note",
                        )),
                )
                .child(field("assistant-prompt", &dialog.prompt, &colors).flex_none().h(px(56.)))
                .child(history)
                .children(consent)
                .child(status)
                .child(result)
                .child(send)
                .child(buttons),
            "assistant",
        )
        // The multi-line editor binds Enter before raw key listeners see it.
        .capture_action(cx.listener(|this, _: &olivin_editor::Enter, window, cx| {
            cx.stop_propagation();
            this.assistant_send(window, cx);
        }));
        Some(panel.into_any_element())
    }
}

/// The question and the answer of one request, over the real network or the fake one.
async fn complete(transport: Transport, config: Ai, key: Option<String>, user: String) -> Result<String, String> {
    match transport {
        #[cfg(test)]
        Transport::Offline(state) => {
            let Ok(mut state) = state.lock() else { return Err("The prepared service is unavailable".to_owned()) };
            state.asks.push(user);
            match state.replies.pop_front() {
                Some(reply) => reply,
                None => Err("No answer was prepared for this request".to_owned()),
            }
        }
        Transport::Network => {
            let Some(format) = ai::Format::of(&config.format) else {
                return Err("Choose the format of the service in Settings, Editing toolbar, AI".to_owned());
            };
            let request = ai::request(
                format,
                &config.endpoint,
                &config.model,
                config.temperature,
                key.as_deref(),
                ai::SYSTEM,
                &user,
            )?;
            let body = serde_json::to_string(&request.body)
                .map_err(|error| format!("The request could not be written: {error}"))?;
            let client = reqwest::Client::builder()
                // A redirect would carry the note to an address the user never named.
                .redirect_policy(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(90))
                .build()
                .map_err(|error| format!("The service could not be prepared: {}", error.without_url()))?;
            let mut builder =
                client.post(&request.url).header(reqwest::header::CONTENT_TYPE, "application/json").body(body);
            if let Some(authorization) = request.authorization {
                builder = builder.header(reqwest::header::AUTHORIZATION, authorization);
            }
            if let Some((name, key)) = request.key_header {
                builder = builder.header(name, key);
            }
            let response = builder
                .send()
                .await
                .map_err(|error| format!("The service could not be reached: {}", error.without_url()))?;
            let status = response.status();
            if !status.is_success() {
                return Err(format!("The service answered {status}"));
            }
            let body = response
                .text()
                .await
                .map_err(|error| format!("The answer could not be read: {}", error.without_url()))?;
            let reply: Value =
                serde_json::from_str(&body).map_err(|_| "The service returned invalid JSON".to_owned())?;
            ai::parse(format, &reply)
        }
    }
}
/// The first line of a reply, at most, for the status line.
fn beginning(text: &str) -> String {
    text.lines().next().unwrap_or_default().chars().take(120).collect()
}

#[cfg(test)]
impl Workspace {
    /// Answer the assistant without a network: each request takes the next reply.
    pub(crate) fn assistant_offline_for_test(
        &mut self,
        replies: Vec<Result<String, String>>,
    ) -> std::sync::Arc<std::sync::Mutex<Offline>> {
        let offline = std::sync::Arc::new(std::sync::Mutex::new(Offline { replies: replies.into(), asks: Vec::new() }));
        self.toolbar.assistant.transport = Transport::Offline(offline.clone());
        offline
    }

    /// Put an endpoint into the settings that the settings file itself would refuse,
    /// so that the dialog can be seen turning it away.
    pub(crate) fn assistant_endpoint_for_test(&mut self, endpoint: &str) {
        self.toolbar.config.ai.endpoint = endpoint.to_owned();
    }

    /// The status line of the open dialog, and whether it holds an answer.
    pub(crate) fn assistant_state_for_test(&self) -> Option<(String, bool)> {
        self.toolbar.assistant.dialog.as_ref().map(|dialog| (dialog.status.clone(), dialog.result.is_some()))
    }

    pub(crate) fn assistant_has_consent_for_test(&self) -> bool {
        self.toolbar.assistant.dialog.as_ref().is_some_and(|dialog| !dialog.consent)
    }

    /// The prompt of the open dialog, as the user reads it.
    pub(crate) fn assistant_prompt_for_test(&self, cx: &App) -> Option<String> {
        self.toolbar.assistant.dialog.as_ref().map(|dialog| dialog.prompt.read(cx).text().to_owned())
    }
}
