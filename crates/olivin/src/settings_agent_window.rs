//! The card "Agent window" at the top of the settings page "Agents": per agent a switch, the
//! program that was found, and while it is on the field "Program".
//! Contract: `docs/contracts.md`, "olivin (the app): the agent window", item "Settings".

use gpui::{AnyElement, Context, Entity, Focusable, FontWeight, Subscription, Window, div, prelude::*, px};
use olivin_agents::{AgentKind, Program};
use olivin_editor::Editor;
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_M, RADIUS_S, theme};
use serde_json::{Map, Value, json};

use super::{FIELD_WIDTH, SettingsEvent, SettingsView};
use crate::named;

/// What the program search gave per agent; `Err` holds why it was not found.
pub(crate) type Found = Vec<(AgentKind, Result<Program, String>)>;

/// The state of the card.
pub(crate) struct Page {
    /// The setting `agent_window` as stored.
    stored: Map<String, Value>,
    /// `None` while the workspace is still looking.
    found: Option<Found>,
    fields: Vec<(AgentKind, Entity<Editor>)>,
    _subscriptions: Vec<Subscription>,
}

/// Whether `kind` is on in the stored setting.
pub(crate) fn agent_on(stored: &Map<String, Value>, kind: AgentKind) -> bool {
    stored.get(kind.id()).and_then(|agent| agent.get("on")).and_then(Value::as_bool).unwrap_or(false)
}

/// The program the user named for `kind`; empty: found automatically.
pub(crate) fn agent_program(stored: &Map<String, Value>, kind: AgentKind) -> String {
    stored
        .get(kind.id())
        .and_then(|agent| agent.get("program"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .into()
}

/// Sets one value of the object of `kind`, making the object when it is missing or no object.
fn set_value(stored: &mut Map<String, Value>, kind: AgentKind, key: &str, value: Value) {
    let entry = stored.entry(kind.id()).or_insert_with(|| json!({"on": false, "program": ""}));
    if !entry.is_object() {
        *entry = json!({"on": false, "program": ""});
    }
    if let Some(object) = entry.as_object_mut() {
        object.insert(key.to_owned(), value);
    }
}

impl Page {
    pub(crate) fn new(
        stored: Map<String, Value>,
        found: Option<Found>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        let fields = AgentKind::ALL
            .into_iter()
            .map(|kind| {
                let text = agent_program(&stored, kind);
                let editor = cx.new(|cx| Editor::single_line(text, "Found automatically", cx));
                let handle = editor.read(cx).focus_handle(cx);
                subscriptions.push(cx.on_blur(&handle, window, move |this, _, cx| this.commit_agent_program(kind, cx)));
                subscriptions.push(cx.on_focus(&handle, window, |_, _, cx| cx.notify()));
                (kind, editor)
            })
            .collect();
        Self { stored, found, fields, _subscriptions: subscriptions }
    }
}

impl SettingsView {
    /// The programs the workspace found, after it looked again.
    pub(crate) fn set_agent_programs(&mut self, found: Found, cx: &mut Context<Self>) {
        self.agent_window.found = Some(found);
        cx.notify();
    }

    fn toggle_agent_window(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        let on = !agent_on(&self.agent_window.stored, kind);
        set_value(&mut self.agent_window.stored, kind, "on", on.into());
        cx.emit(SettingsEvent::AgentWindow(self.agent_window.stored.clone()));
        cx.notify();
    }

    fn commit_agent_program(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        let Some((_, editor)) = self.agent_window.fields.iter().find(|(other, _)| *other == kind) else { return };
        let text = editor.read(cx).text().to_string().trim().to_owned();
        if text == agent_program(&self.agent_window.stored, kind) {
            return;
        }
        set_value(&mut self.agent_window.stored, kind, "program", text.into());
        self.agent_window.found = None;
        cx.emit(SettingsEvent::AgentWindow(self.agent_window.stored.clone()));
        cx.notify();
    }

    /// The card, one element: its rows carry a found program, which no static row can.
    pub(super) fn agent_window_card(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme(cx).clone();
        let mut rows = Vec::new();
        for kind in AgentKind::ALL {
            let id = kind.id();
            let on = agent_on(&self.agent_window.stored, kind);
            let found = self.agent_window.found.as_ref().and_then(|found| found.iter().find(|(k, _)| *k == kind));
            let (line, color) = match found {
                Some((_, Ok(program))) => {
                    (format!("{} {}", program.path.display(), program.version).trim().to_owned(), colors.text_faint)
                }
                Some((_, Err(_))) => ("Not found on this computer".to_owned(), colors.error),
                None => ("Looking for the program…".to_owned(), colors.text_faint),
            };
            let switch = self.switch(
                &format!("settings-agent-{id}-on"),
                on,
                move |this, _, cx| this.toggle_agent_window(kind, cx),
                cx,
            );
            rows.push(
                named(div(), format!("settings-row-agent-{id}"))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .min_h(px(44.))
                    .py(px(8.))
                    .px(px(12.))
                    .when(!rows.is_empty(), |row| row.border_t_1().border_color(colors.border))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .child(div().text_size(FONT_UI_SMALL).text_color(colors.text).child(kind.name()))
                            .child(
                                named(div(), format!("settings-agent-{id}-found"))
                                    .text_size(FONT_UI_SMALLER)
                                    .text_color(color)
                                    .truncate()
                                    .child(line),
                            ),
                    )
                    .child(switch)
                    .into_any_element(),
            );
            let editor = self.agent_window.fields.iter().find(|(other, _)| *other == kind).map(|(_, e)| e.clone());
            if let Some(editor) = editor.filter(|_| on) {
                let focused = editor.read(cx).focus_handle(cx).is_focused(window);
                rows.push(
                    named(div(), format!("settings-row-agent-{id}-program"))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .min_h(px(44.))
                        .py(px(8.))
                        .px(px(12.))
                        .border_t_1()
                        .border_color(colors.border)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .child(div().text_size(FONT_UI_SMALL).text_color(colors.text).child("Program"))
                                .child(
                                    div()
                                        .text_size(FONT_UI_SMALLER)
                                        .text_color(colors.text_muted)
                                        .child("Empty: found automatically."),
                                ),
                        )
                        .child(
                            named(div(), format!("settings-field-agent-{id}-program"))
                                .flex()
                                .items_center()
                                .w(px(FIELD_WIDTH))
                                .h(px(28.))
                                .px(px(8.))
                                .rounded(RADIUS_S)
                                .bg(colors.background)
                                .border_1()
                                .border_color(if focused { colors.accent } else { colors.border })
                                .child(div().flex_1().min_w(px(0.)).child(editor)),
                        )
                        .into_any_element(),
                );
            }
        }
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .mb(px(8.))
                    .text_size(FONT_UI_SMALL)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child("Agent window"),
            )
            .child(div().rounded(RADIUS_M).bg(colors.background).border_1().border_color(colors.border).children(rows))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_is_off_and_found_automatically_without_a_setting() {
        let stored = Map::new();
        assert!(!agent_on(&stored, AgentKind::ClaudeCode));
        assert_eq!(agent_program(&stored, AgentKind::ClaudeCode), "");
    }

    #[test]
    fn a_value_replaces_a_broken_object() {
        let mut stored = Map::new();
        stored.insert("claude-code".into(), json!(3));
        set_value(&mut stored, AgentKind::ClaudeCode, "on", true.into());
        assert_eq!(stored["claude-code"], json!({"on": true, "program": ""}));
        set_value(&mut stored, AgentKind::ClaudeCode, "program", " /bin/claude ".into());
        assert_eq!(agent_program(&stored, AgentKind::ClaudeCode), "/bin/claude");
    }
}
