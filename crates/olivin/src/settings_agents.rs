//! The "Agents" section of the settings modal: the API switch and the profiles.
//! Contract: `docs/contracts.md`, "olivin (the app): the settings page \"Agents\"".
//! Look: `docs/design.md`, "Settings", the item "Agents".

use std::path::PathBuf;

use gpui::{
    AnyElement, ClipboardItem, Context, Entity, Focusable, SharedString, Subscription, Window, div, prelude::*, px,
};
use olivin_agent_api::{Agents, Otherwise, Profile, check_rule, new_token};
use olivin_editor::Editor;
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_M, RADIUS_S, icon_button, theme};

use super::{FIELD_WIDTH, SettingsEvent, SettingsView, settings_row};
use crate::named;

const RULE_FIELD_WIDTH: f32 = 180.;
const RULE_HELP: &str = "A rule is a method (files.read), a group (files.*) or a class (@read, @write, @control, @admin). \
Brackets limit it to a path or a command: files.write(Projects/**). Deny wins over Ask, Ask over Allow. \
A command does what it does, also to the open file: allow single commands, commands.run(graph:open).";

/// What the workspace passes into the modal when it has a profiles file.
pub(crate) struct AgentsInitial {
    pub file: PathBuf,
    pub port: Option<u16>,
    pub error: Option<String>,
}

/// Which of the three rule lists of a profile.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RuleList {
    Allow,
    Ask,
    Deny,
}

impl RuleList {
    const ALL: [Self; 3] = [Self::Allow, Self::Ask, Self::Deny];

    fn label(self) -> &'static str {
        match self {
            Self::Allow => "Allow",
            Self::Ask => "Ask",
            Self::Deny => "Deny",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Ask => "ask",
            Self::Deny => "deny",
        }
    }

    fn of(self, profile: &Profile) -> &[String] {
        match self {
            Self::Allow => &profile.allow,
            Self::Ask => &profile.ask,
            Self::Deny => &profile.deny,
        }
    }

    fn of_mut(self, profile: &mut Profile) -> &mut Vec<String> {
        match self {
            Self::Allow => &mut profile.allow,
            Self::Ask => &mut profile.ask,
            Self::Deny => &mut profile.deny,
        }
    }
}

/// The input fields and transient UI state of one profile block.
struct ProfileFields {
    id: u64,
    name: Entity<Editor>,
    name_error: bool,
    allow: Entity<Editor>,
    ask: Entity<Editor>,
    deny: Entity<Editor>,
    allow_error: Option<String>,
    ask_error: Option<String>,
    deny_error: Option<String>,
    confirm_remove: bool,
    _subscriptions: Vec<Subscription>,
}

impl ProfileFields {
    fn rule_editor(&self, list: RuleList) -> &Entity<Editor> {
        match list {
            RuleList::Allow => &self.allow,
            RuleList::Ask => &self.ask,
            RuleList::Deny => &self.deny,
        }
    }

    fn rule_error(&self, list: RuleList) -> Option<&str> {
        match list {
            RuleList::Allow => self.allow_error.as_deref(),
            RuleList::Ask => self.ask_error.as_deref(),
            RuleList::Deny => self.deny_error.as_deref(),
        }
    }

    fn rule_error_mut(&mut self, list: RuleList) -> &mut Option<String> {
        match list {
            RuleList::Allow => &mut self.allow_error,
            RuleList::Ask => &mut self.ask_error,
            RuleList::Deny => &mut self.deny_error,
        }
    }
}

/// The state rendered by the "Agents" section.
/// `shown` is only what was last read or saved; every change loads the file anew.
pub(super) struct AgentsSection {
    file: PathBuf,
    shown: Agents,
    port: Option<u16>,
    server_error: Option<String>,
    save_error: Option<String>,
    fields: Vec<ProfileFields>,
    next_id: u64,
}

impl AgentsSection {
    pub(super) fn new(initial: AgentsInitial, window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let shown = Agents::load_from(&initial.file);
        let mut section = Self {
            file: initial.file,
            shown,
            port: initial.port,
            server_error: initial.error,
            save_error: None,
            fields: Vec::new(),
            next_id: 0,
        };
        section.sync_fields(window, cx);
        section
    }

    fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<SettingsView>) {
        self.fields.truncate(self.shown.profiles.len());
        for (index, profile) in self.shown.profiles.iter().enumerate() {
            if let Some(fields) = self.fields.get(index) {
                if !fields.name_error && fields.name.read(cx).text() != profile.name {
                    let name = profile.name.clone();
                    fields.name.update(cx, |editor, cx| editor.set_text(name, cx));
                }
            } else {
                let id = self.next_id;
                self.next_id = self.next_id.saturating_add(1);
                self.fields.push(make_profile_fields(id, &profile.name, window, cx));
            }
        }
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.fields.iter().position(|fields| fields.id == id)
    }

    /// Saves `agents` to the file; on failure records the error and reloads the file as it is.
    fn save(&mut self, agents: Agents, window: &mut Window, cx: &mut Context<SettingsView>) -> bool {
        match agents.save_to(&self.file) {
            Ok(()) => {
                self.save_error = None;
                self.shown = agents;
                self.sync_fields(window, cx);
                true
            }
            Err(error) => {
                self.save_error = Some(error.to_string());
                self.shown = Agents::load_from(&self.file);
                self.sync_fields(window, cx);
                false
            }
        }
    }
}

fn make_profile_fields(id: u64, name: &str, window: &mut Window, cx: &mut Context<SettingsView>) -> ProfileFields {
    let mut subscriptions = Vec::new();
    let name_editor = cx.new(|cx| Editor::single_line(name.to_owned(), "Profile name", cx));
    let name_handle = name_editor.read(cx).focus_handle(cx);
    subscriptions.push(cx.observe(&name_editor, |_, _, cx| cx.notify()));
    subscriptions.push(cx.on_focus(&name_handle, window, |_, _, cx| cx.notify()));
    subscriptions.push(cx.on_blur(&name_handle, window, move |this, window, cx| {
        this.commit_agent_name(id, window, cx);
    }));

    let mut rule_editor = || {
        let editor = cx.new(|cx| Editor::single_line(String::new(), "Add a rule…", cx));
        let handle = editor.read(cx).focus_handle(cx);
        subscriptions.push(cx.observe(&editor, |_, _, cx| cx.notify()));
        subscriptions.push(cx.on_focus(&handle, window, |_, _, cx| cx.notify()));
        subscriptions.push(cx.on_blur(&handle, window, |_, _, cx| cx.notify()));
        editor
    };

    ProfileFields {
        id,
        name: name_editor,
        name_error: false,
        allow: rule_editor(),
        ask: rule_editor(),
        deny: rule_editor(),
        allow_error: None,
        ask_error: None,
        deny_error: None,
        confirm_remove: false,
        _subscriptions: subscriptions,
    }
}

/// Finds the profile on disk matching the one shown, even if another writer modified the file.
fn find_profile_index(profiles: &[Profile], target: &Profile, fallback: usize) -> Option<usize> {
    profiles
        .iter()
        .position(|profile| profile.token == target.token && profile.name == target.name)
        .or_else(|| profiles.iter().position(|profile| profile.token == target.token))
        .or_else(|| profiles.iter().position(|profile| profile.name == target.name))
        .or_else(|| (fallback < profiles.len()).then_some(fallback))
}

/// First unused name in the sequence `agent`, `agent-2`, `agent-3`, …
fn next_agent_name(profiles: &[Profile]) -> String {
    let taken = |candidate: &str| profiles.iter().any(|profile| profile.name == candidate);
    if !taken("agent") {
        return "agent".to_owned();
    }
    for number in 2u64.. {
        let candidate = format!("agent-{number}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    "agent".to_owned()
}

impl SettingsView {
    /// Refreshes the displayed port, server error and file state after a switch change.
    pub(crate) fn refresh_agents(
        &mut self,
        port: Option<u16>,
        error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(section) = &mut self.agents else { return };
        section.port = port;
        section.server_error = error;
        section.shown = Agents::load_from(&section.file);
        section.sync_fields(window, cx);
        cx.notify();
    }

    pub(super) fn reload_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(section) = &mut self.agents else { return };
        section.shown = Agents::load_from(&section.file);
        section.sync_fields(window, cx);
    }

    pub(super) fn clear_agent_confirm_remove(&mut self) {
        if let Some(section) = &mut self.agents {
            for fields in &mut section.fields {
                fields.confirm_remove = false;
            }
        }
    }

    pub(super) fn commit_focused_agent_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.agents.as_ref().and_then(|section| {
            section
                .fields
                .iter()
                .find(|fields| fields.name.read(cx).focus_handle(cx).is_focused(window))
                .map(|fields| fields.id)
        });
        if let Some(id) = focused {
            self.commit_agent_name(id, window, cx);
        }
    }

    pub(super) fn commit_focused_agent_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused_name = self.agents.as_ref().and_then(|section| {
            section
                .fields
                .iter()
                .find(|fields| fields.name.read(cx).focus_handle(cx).is_focused(window))
                .map(|fields| fields.id)
        });
        if let Some(id) = focused_name {
            self.commit_agent_name(id, window, cx);
            return;
        }
        let focused_rule = self.agents.as_ref().and_then(|section| {
            for fields in &section.fields {
                for list in RuleList::ALL {
                    if fields.rule_editor(list).read(cx).focus_handle(cx).is_focused(window) {
                        return Some((fields.id, list));
                    }
                }
            }
            None
        });
        if let Some((id, list)) = focused_rule {
            self.add_agent_rule(id, list, window, cx);
        }
    }

    fn toggle_agents_enabled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(section) = &mut self.agents else { return };
        let mut agents = Agents::load_from(&section.file);
        agents.enabled = !agents.enabled;
        if agents.enabled && agents.profiles.is_empty() {
            match Agents::starter() {
                Ok(starter) => agents.profiles = starter.profiles,
                Err(error) => {
                    section.save_error = Some(error.to_string());
                    cx.notify();
                    return;
                }
            }
        }
        let saved = section.save(agents, window, cx);
        if saved {
            cx.emit(SettingsEvent::AgentsToggled);
        }
        cx.notify();
    }

    fn add_agent_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(section) = &mut self.agents else { return };
        let starter = match Agents::starter() {
            Ok(starter) => starter,
            Err(error) => {
                section.save_error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let Some(mut profile) = starter.profiles.into_iter().next() else { return };
        let mut agents = Agents::load_from(&section.file);
        profile.name = next_agent_name(&agents.profiles);
        agents.profiles.push(profile);
        section.save(agents, window, cx);
        cx.notify();
    }

    fn commit_agent_name(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(section) = &mut self.agents else { return };
        let Some(index) = section.index_of(id) else { return };
        let Some(fields) = section.fields.get(index) else { return };
        let typed = fields.name.read(cx).text().trim().to_owned();
        let had_error = fields.name_error;
        let Some(shown_profile) = section.shown.profiles.get(index).cloned() else { return };
        if !had_error && typed == shown_profile.name {
            return;
        }

        let mut agents = Agents::load_from(&section.file);
        let Some(disk_index) = find_profile_index(&agents.profiles, &shown_profile, index) else {
            section.shown = agents;
            section.sync_fields(window, cx);
            cx.notify();
            return;
        };
        let duplicate =
            agents.profiles.iter().enumerate().any(|(other, profile)| other != disk_index && profile.name == typed);
        if typed.is_empty() || duplicate {
            if let Some(fields) = section.fields.get_mut(index) {
                fields.name_error = true;
            }
            cx.notify();
            return;
        }
        if let Some(fields) = section.fields.get_mut(index) {
            fields.name_error = false;
        }
        if let Some(profile) = agents.profiles.get_mut(disk_index) {
            if profile.name != typed {
                profile.name = typed;
                section.save(agents, window, cx);
            } else {
                section.shown = agents;
                section.sync_fields(window, cx);
            }
        }
        cx.notify();
    }

    fn copy_agent_token(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(section) = &self.agents else { return };
        let Some(index) = section.index_of(id) else { return };
        let Some(shown_profile) = section.shown.profiles.get(index) else { return };
        let agents = Agents::load_from(&section.file);
        let token = find_profile_index(&agents.profiles, shown_profile, index)
            .and_then(|disk_index| agents.profiles.get(disk_index))
            .map(|profile| profile.token.clone())
            .unwrap_or_else(|| shown_profile.token.clone());
        cx.write_to_clipboard(ClipboardItem::new_string(token));
    }

    fn rotate_agent_token(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(section) = &mut self.agents else { return };
        let Some(index) = section.index_of(id) else { return };
        let Some(shown_profile) = section.shown.profiles.get(index).cloned() else { return };
        let token = match new_token() {
            Ok(token) => token,
            Err(error) => {
                section.save_error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let mut agents = Agents::load_from(&section.file);
        if let Some(disk_index) = find_profile_index(&agents.profiles, &shown_profile, index)
            && let Some(profile) = agents.profiles.get_mut(disk_index)
        {
            profile.token = token;
            section.save(agents, window, cx);
        }
        cx.notify();
    }

    fn click_agent_remove(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(section) = &mut self.agents else { return };
        let Some(index) = section.index_of(id) else { return };
        let confirming = section.fields.get(index).is_some_and(|fields| fields.confirm_remove);
        if !confirming {
            if let Some(fields) = section.fields.get_mut(index) {
                fields.confirm_remove = true;
            }
            cx.notify();
            return;
        }
        let Some(shown_profile) = section.shown.profiles.get(index).cloned() else { return };
        let mut agents = Agents::load_from(&section.file);
        if let Some(disk_index) = find_profile_index(&agents.profiles, &shown_profile, index) {
            agents.profiles.remove(disk_index);
            match agents.save_to(&section.file) {
                Ok(()) => {
                    section.save_error = None;
                    section.fields.remove(index);
                    section.shown = agents;
                    section.sync_fields(window, cx);
                }
                Err(error) => {
                    section.save_error = Some(error.to_string());
                    section.shown = Agents::load_from(&section.file);
                    section.sync_fields(window, cx);
                }
            }
        }
        cx.notify();
    }

    fn cancel_agent_remove(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(section) = &mut self.agents else { return };
        if let Some(index) = section.index_of(id)
            && let Some(fields) = section.fields.get_mut(index)
            && fields.confirm_remove
        {
            fields.confirm_remove = false;
            cx.notify();
        }
    }

    fn set_agent_otherwise(&mut self, id: u64, otherwise: Otherwise, window: &mut Window, cx: &mut Context<Self>) {
        let Some(section) = &mut self.agents else { return };
        let Some(index) = section.index_of(id) else { return };
        let Some(shown_profile) = section.shown.profiles.get(index).cloned() else { return };
        let mut agents = Agents::load_from(&section.file);
        if let Some(disk_index) = find_profile_index(&agents.profiles, &shown_profile, index)
            && let Some(profile) = agents.profiles.get_mut(disk_index)
        {
            profile.otherwise = otherwise;
            section.save(agents, window, cx);
        }
        cx.notify();
    }

    fn add_agent_rule(&mut self, id: u64, list: RuleList, window: &mut Window, cx: &mut Context<Self>) {
        let Some(section) = &mut self.agents else { return };
        let Some(index) = section.index_of(id) else { return };
        let Some(editor) = section.fields.get(index).map(|fields| fields.rule_editor(list).clone()) else { return };
        let rule = editor.read(cx).text().trim().to_owned();
        if rule.is_empty() {
            if let Some(fields) = section.fields.get_mut(index) {
                *fields.rule_error_mut(list) = None;
            }
            cx.notify();
            return;
        }
        if let Err(reason) = check_rule(&rule) {
            if let Some(fields) = section.fields.get_mut(index) {
                *fields.rule_error_mut(list) = Some(reason);
            }
            cx.notify();
            return;
        }
        if let Some(fields) = section.fields.get_mut(index) {
            *fields.rule_error_mut(list) = None;
        }
        let Some(shown_profile) = section.shown.profiles.get(index).cloned() else { return };
        let mut agents = Agents::load_from(&section.file);
        if let Some(disk_index) = find_profile_index(&agents.profiles, &shown_profile, index)
            && let Some(profile) = agents.profiles.get_mut(disk_index)
        {
            let rules = list.of_mut(profile);
            if rules.contains(&rule) {
                editor.update(cx, |editor, cx| editor.set_text(String::new(), cx));
                section.shown = agents;
                section.sync_fields(window, cx);
            } else {
                rules.push(rule);
                if section.save(agents, window, cx) {
                    editor.update(cx, |editor, cx| editor.set_text(String::new(), cx));
                }
            }
        }
        cx.notify();
    }

    fn remove_agent_rule(
        &mut self,
        id: u64,
        list: RuleList,
        rule: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(section) = &mut self.agents else { return };
        let Some(index) = section.index_of(id) else { return };
        let Some(shown_profile) = section.shown.profiles.get(index).cloned() else { return };
        let mut agents = Agents::load_from(&section.file);
        if let Some(disk_index) = find_profile_index(&agents.profiles, &shown_profile, index)
            && let Some(profile) = agents.profiles.get_mut(disk_index)
        {
            let rules = list.of_mut(profile);
            if let Some(pos) = rules.iter().position(|existing| existing == &rule) {
                rules.remove(pos);
                section.save(agents, window, cx);
            } else {
                section.shown = agents;
                section.sync_fields(window, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn agent_rows(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(section) = &self.agents else { return Vec::new() };
        let theme = theme(cx).clone();
        let mut rows = Vec::new();

        if let Some(error) = &section.save_error {
            rows.push(
                named(div(), "settings-agents-error")
                    .mb(px(8.))
                    .text_size(FONT_UI_SMALLER)
                    .text_color(theme.error)
                    .child(error.clone())
                    .into_any_element(),
            );
        }

        let status_line = match (section.port, &section.server_error) {
            (Some(port), _) => Some(
                named(div(), "settings-agents-status")
                    .text_size(FONT_UI_SMALLER)
                    .text_color(theme.text_faint)
                    .child(format!("Listening on 127.0.0.1:{port}")),
            ),
            (None, Some(error)) => Some(
                named(div(), "settings-agents-status")
                    .text_size(FONT_UI_SMALLER)
                    .text_color(theme.error)
                    .child(error.clone()),
            ),
            (None, None) => None,
        };
        let switch = self
            .switch(
                "settings-agents-enabled",
                section.shown.enabled,
                |this, window, cx| this.toggle_agents_enabled(window, cx),
                cx,
            )
            .into_any_element();
        rows.push(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .min_h(px(44.))
                .py(px(8.))
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .child(div().text_size(FONT_UI_SMALL).text_color(theme.text).child("Agent API"))
                        .child(
                            div()
                                .text_size(FONT_UI_SMALLER)
                                .text_color(theme.text_muted)
                                .child("Programs on this computer can steer Olivine. Off: no port is open."),
                        )
                        .children(status_line),
                )
                .child(div().flex_none().child(switch))
                .into_any_element(),
        );

        let mut blocks = Vec::new();
        for (index, profile) in section.shown.profiles.iter().enumerate() {
            let Some(fields) = section.fields.get(index) else { continue };
            let profile_id = fields.id;
            let name_focused = fields.name.read(cx).focus_handle(cx).is_focused(window);
            let name_border = if fields.name_error {
                theme.error
            } else if name_focused {
                theme.accent
            } else {
                theme.border
            };
            let name_field = named(div(), format!("settings-field-agent-name-{index}"))
                .flex()
                .items_center()
                .w(px(FIELD_WIDTH))
                .h(px(28.))
                .px(px(8.))
                .rounded(RADIUS_S)
                .bg(theme.background)
                .border_1()
                .border_color(name_border)
                .child(fields.name.clone());

            let head = div().flex().items_center().justify_between().gap(px(8.)).child(name_field).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(self.button(
                        &format!("settings-agent-copy-{index}"),
                        "Copy token",
                        false,
                        move |this, _, cx| this.copy_agent_token(profile_id, cx),
                        cx,
                    ))
                    .child(self.button(
                        &format!("settings-agent-rotate-{index}"),
                        "New token",
                        false,
                        move |this, window, cx| this.rotate_agent_token(profile_id, window, cx),
                        cx,
                    ))
                    .child(
                        self.button(
                            &format!("settings-agent-remove-{index}"),
                            if fields.confirm_remove { "Really remove?" } else { "Remove" },
                            false,
                            move |this, window, cx| this.click_agent_remove(profile_id, window, cx),
                            cx,
                        )
                        .text_color(theme.error),
                    ),
            );

            let otherwise_buttons = div()
                .flex()
                .gap_1()
                .child(self.button(
                    &format!("settings-agent-otherwise-deny-{index}"),
                    "Deny",
                    profile.otherwise == Otherwise::Deny,
                    move |this, window, cx| this.set_agent_otherwise(profile_id, Otherwise::Deny, window, cx),
                    cx,
                ))
                .child(self.button(
                    &format!("settings-agent-otherwise-ask-{index}"),
                    "Ask",
                    profile.otherwise == Otherwise::Ask,
                    move |this, window, cx| this.set_agent_otherwise(profile_id, Otherwise::Ask, window, cx),
                    cx,
                ))
                .into_any_element();
            let otherwise_row = settings_row("Otherwise", "A call that no rule names.", otherwise_buttons, &theme);

            let mut rule_rows = Vec::new();
            for list in RuleList::ALL {
                let list_key = list.key();
                let editor = fields.rule_editor(list).clone();
                let focused = editor.read(cx).focus_handle(cx).is_focused(window);
                let rule_error = fields.rule_error(list).map(str::to_owned);
                let border = if rule_error.is_some() {
                    theme.error
                } else if focused {
                    theme.accent
                } else {
                    theme.border
                };

                let chips = list.of(profile).iter().enumerate().map(|(rule_index, rule)| {
                    let rule_value = rule.clone();
                    let remove_key = format!("settings-agent-rule-remove-{index}-{list_key}-{rule_index}");
                    named(div(), format!("settings-agent-rule-{index}-{list_key}-{rule_index}"))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .bg(theme.control)
                        .rounded(RADIUS_S)
                        .py(px(2.))
                        .px(px(6.))
                        .text_size(FONT_UI_SMALLER)
                        .text_color(theme.text)
                        .child(rule.clone())
                        .child(
                            icon_button(SharedString::from(remove_key.clone()), IconName::Close, cx)
                                .debug_selector(move || remove_key.clone())
                                .size(px(16.))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.remove_agent_rule(profile_id, list, rule_value.clone(), window, cx);
                                })),
                        )
                });

                let rule_input = named(div(), format!("settings-field-agent-rule-{index}-{list_key}"))
                    .flex()
                    .items_center()
                    .w(px(RULE_FIELD_WIDTH))
                    .h(px(26.))
                    .px(px(8.))
                    .rounded(RADIUS_S)
                    .bg(theme.background)
                    .border_1()
                    .border_color(border)
                    .child(editor);

                let row = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(64.))
                                    .pt(px(4.))
                                    .text_size(FONT_UI_SMALL)
                                    .text_color(theme.text_muted)
                                    .child(list.label()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.))
                                    .children(chips)
                                    .child(rule_input),
                            ),
                    )
                    .when_some(rule_error, |this, reason| {
                        this.child(
                            named(div(), format!("settings-agent-rule-error-{index}-{list_key}"))
                                .pl(px(72.))
                                .text_size(FONT_UI_SMALLER)
                                .text_color(theme.error)
                                .child(reason),
                        )
                    });
                rule_rows.push(row);
            }

            let block = named(div(), format!("settings-agent-profile-{index}"))
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .bg(theme.background)
                .border_1()
                .border_color(theme.border)
                .rounded(RADIUS_M)
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if !*hovered {
                        this.cancel_agent_remove(profile_id, cx);
                    }
                }))
                .child(head)
                .child(otherwise_row)
                .children(rule_rows);
            blocks.push(block);
        }

        if !blocks.is_empty() {
            rows.push(div().mt(px(16.)).flex().flex_col().gap(px(16.)).children(blocks).into_any_element());
        }

        rows.push(
            div()
                .mt(px(16.))
                .flex()
                .child(self.button(
                    "settings-agents-add",
                    "Add profile",
                    false,
                    |this, window, cx| this.add_agent_profile(window, cx),
                    cx,
                ))
                .into_any_element(),
        );

        rows.push(
            div()
                .mt(px(12.))
                .text_size(FONT_UI_SMALLER)
                .text_color(theme.text_faint)
                .child(RULE_HELP)
                .into_any_element(),
        );

        rows
    }
}

#[cfg(test)]
impl SettingsView {
    pub(crate) fn has_agents_section_for_test(&self) -> bool {
        self.agents.is_some()
    }

    pub(crate) fn agent_status_for_test(&self) -> (Option<u16>, Option<String>) {
        self.agents.as_ref().map_or((None, None), |section| (section.port, section.server_error.clone()))
    }

    pub(crate) fn agent_save_error_for_test(&self) -> Option<String> {
        self.agents.as_ref().and_then(|section| section.save_error.clone())
    }

    pub(crate) fn agent_name_error_for_test(&self, index: usize) -> bool {
        self.agents.as_ref().and_then(|section| section.fields.get(index)).is_some_and(|fields| fields.name_error)
    }

    pub(crate) fn agent_rule_error_for_test(&self, index: usize, list: RuleList) -> Option<String> {
        self.agents
            .as_ref()
            .and_then(|section| section.fields.get(index))
            .and_then(|fields| fields.rule_error(list))
            .map(str::to_owned)
    }

    pub(crate) fn agent_confirm_remove_for_test(&self, index: usize) -> bool {
        self.agents.as_ref().and_then(|section| section.fields.get(index)).is_some_and(|fields| fields.confirm_remove)
    }

    /// Every string the Agents section draws, to prove a token is never among them.
    pub(crate) fn agent_drawn_texts_for_test(&self, cx: &gpui::App) -> Vec<String> {
        let Some(section) = &self.agents else { return Vec::new() };
        let mut texts = vec![
            "Agent API".to_owned(),
            "Programs on this computer can steer Olivine. Off: no port is open.".to_owned(),
            "Add profile".to_owned(),
            RULE_HELP.to_owned(),
        ];
        if let Some(error) = &section.save_error {
            texts.push(error.clone());
        }
        if let Some(port) = section.port {
            texts.push(format!("Listening on 127.0.0.1:{port}"));
        } else if let Some(error) = &section.server_error {
            texts.push(error.clone());
        }
        for (index, profile) in section.shown.profiles.iter().enumerate() {
            texts.push(profile.name.clone());
            texts.extend(profile.allow.iter().cloned());
            texts.extend(profile.ask.iter().cloned());
            texts.extend(profile.deny.iter().cloned());
            if let Some(fields) = section.fields.get(index) {
                texts.push(fields.name.read(cx).text().to_owned());
                for list in RuleList::ALL {
                    texts.push(fields.rule_editor(list).read(cx).text().to_owned());
                    if let Some(err) = fields.rule_error(list) {
                        texts.push(err.to_owned());
                    }
                }
            }
        }
        texts
    }
}
