//! The agent window in the app: which agents are on, the panel and the tab, the commands, saving
//! before sending, Undo of a turn and the history.
//! Contract: `docs/contracts.md`, "olivin (the app): the agent window". Look: `docs/design.md`,
//! "Agent window".

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, Entity, EntityId, Focusable, FontWeight, Window, div, prelude::*, px};
use olivin_agent_view::{AgentView, AgentViewEvent, Host, StartFn};
use olivin_agents::{AgentKind, Attached, Conversation, Entry, History, Program, StepKind};
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_M, RADIUS_S, icon, icon_button, theme};
use olivin_vault::VaultEvent;

use super::panels::PanelKind;
use super::{SaveState, Tab, TabKind, Target, Workspace};
use crate::named;
use crate::settings_view::Section;
use crate::settings_view::agent_window::{Found, agent_on, agent_program};

/// The menu below the head of the panel.
pub(super) enum Menu {
    Conversations,
    History(Vec<Entry>),
    More,
}

/// The open conversations of the window and what they need.
#[derive(Default)]
pub(super) struct Agents {
    /// In the order they were opened. A conversation in a tab is here too.
    open: Vec<Entity<AgentView>>,
    /// The conversation the panel shows.
    shown: Option<EntityId>,
    /// What the program search gave; `None` until it ran.
    found: Option<Found>,
    /// Bumped by every search, so an overtaken one is dropped.
    finding: u64,
    /// How a session starts; `None`: the real program (tests put a script here).
    start: Option<StartFn>,
    history: Option<History>,
    menu: Option<Menu>,
    next_tab: u32,
    /// Whether the panel was opened in this window, and the dock made 440 wide.
    widened: bool,
}

/// The width of the panel when it is first opened.
const PANEL_WIDTH: f32 = 440.;

impl Agents {
    pub(super) fn new(root: &Path) -> Self {
        let history = if cfg!(test) { None } else { history_folder(root).map(History::open) };
        Self { history, ..Self::default() }
    }
}

/// The conversations of a vault: beside its snapshots below the app's data folder, never in the vault.
fn history_folder(root: &Path) -> Option<PathBuf> {
    let snapshots = super::recovery::snapshot_folder(root)?;
    let id = snapshots.file_name()?.to_owned();
    Some(snapshots.parent()?.parent()?.join("agent-history").join(id))
}

/// Looks for the program of `kind`. Off the main thread: it starts the program for its version.
#[cfg(not(test))]
fn find_program(kind: AgentKind, configured: &str) -> Result<Program, String> {
    olivin_agents::find(kind, configured).map_err(|error| error.to_string())
}

/// No test starts an agent, not even for its version: the "found" program is never run (the
/// tests start scripted sessions).
#[cfg(test)]
fn find_program(_: AgentKind, configured: &str) -> Result<Program, String> {
    let path = if configured.is_empty() { "claude" } else { configured };
    Ok(Program { path: PathBuf::from(path), version: "1.0.0".into() })
}

impl Workspace {
    fn agent_setting(&self) -> serde_json::Map<String, serde_json::Value> {
        self.settings.as_ref().map(|(_, settings)| settings.agent_window.clone()).unwrap_or_default()
    }

    /// The first agent that is on.
    fn agent_kind(&self) -> Option<AgentKind> {
        let stored = self.agent_setting();
        AgentKind::ALL.into_iter().find(|kind| agent_on(&stored, *kind))
    }

    /// Whether any agent is on: only then are the panel, the tab, the ribbon button and the commands there.
    pub(super) fn agents_on(&self) -> bool {
        self.agent_kind().is_some()
    }

    /// What the settings page starts from.
    pub(super) fn agent_settings_initial(&self) -> (serde_json::Map<String, serde_json::Value>, Option<Found>) {
        (self.agent_setting(), self.agents.found.clone())
    }

    /// The settings changed the setting `agent_window`.
    pub(super) fn set_agent_window(
        &mut self,
        stored: serde_json::Map<String, serde_json::Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, settings)) = &mut self.settings {
            settings.agent_window = stored;
        }
        self.agents_changed(window, cx);
    }

    /// Closes the conversations of agents that are off and looks for the programs again.
    pub(super) fn agents_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stored = self.agent_setting();
        let off: Vec<_> = self
            .agents
            .open
            .iter()
            .filter(|view| !agent_on(&stored, view.read(cx).conversation().kind))
            .cloned()
            .collect();
        for view in off {
            self.close_agent(&view, window, cx);
        }
        self.find_agents(cx);
        cx.notify();
    }

    /// Looks for every agent's program off the main thread, then hands the result to the views.
    pub(super) fn find_agents(&mut self, cx: &mut Context<Self>) {
        let stored = self.agent_setting();
        let wanted: Vec<_> = AgentKind::ALL.into_iter().map(|kind| (kind, agent_program(&stored, kind))).collect();
        self.agents.finding = self.agents.finding.wrapping_add(1);
        let generation = self.agents.finding;
        let search = cx.background_executor().spawn(async move {
            wanted.into_iter().map(|(kind, program)| (kind, find_program(kind, &program))).collect::<Found>()
        });
        cx.spawn(async move |this, cx| {
            let found = search.await;
            this.update(cx, |this, cx| {
                if this.agents.finding == generation {
                    this.agents_found(found, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn agents_found(&mut self, found: Found, cx: &mut Context<Self>) {
        self.agents.found = Some(found.clone());
        let host = self.agent_host();
        for view in self.agents.open.clone() {
            view.update(cx, |view, cx| view.set_host(host.clone(), cx));
        }
        if let Some(settings) = self.settings_view.clone() {
            settings.update(cx, |settings, cx| settings.set_agent_programs(found, cx));
        }
        cx.notify();
    }

    fn agent_host(&self) -> Host {
        let stored = self.agent_setting();
        let agents = self
            .agents
            .found
            .iter()
            .flatten()
            .filter(|(kind, _)| agent_on(&stored, *kind))
            .filter_map(|(kind, found)| found.as_ref().ok().map(|program| (*kind, program.path.clone())))
            .collect();
        let mut host = Host::new(self.vault_root().to_owned(), agents);
        if let Some(start) = &self.agents.start {
            host.start = start.clone();
        }
        host
    }

    fn new_agent_view(
        &mut self,
        conversation: Conversation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<AgentView> {
        let host = self.agent_host();
        let view = cx.new(|cx| AgentView::new(conversation, host, window, cx));
        cx.subscribe_in(&view, window, |this, view, event: &AgentViewEvent, window, cx| {
            this.agent_event(view, event, window, cx);
        })
        .detach();
        self.agents.open.push(view.clone());
        self.agents.shown = Some(view.entity_id());
        view
    }

    fn agent_tab(&self, view: &Entity<AgentView>) -> Option<usize> {
        self.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Agent(other) if other == view))
    }

    /// The conversation the panel shows: the chosen one, unless it is in a tab, else the last opened one.
    fn panel_agent(&self) -> Option<Entity<AgentView>> {
        let free: Vec<_> = self.agents.open.iter().filter(|view| self.agent_tab(view).is_none()).collect();
        free.iter()
            .find(|view| Some(view.entity_id()) == self.agents.shown)
            .or_else(|| free.last())
            .map(|view| (*view).clone())
    }

    /// The conversation of the active tab, or else the panel's.
    fn current_agent(&self) -> Option<Entity<AgentView>> {
        match self.active.and_then(|index| self.tabs.get(index)) {
            Some(Tab { kind: TabKind::Agent(view), .. }) => Some(view.clone()),
            _ => self.panel_agent(),
        }
    }

    /// The open note as a chip, and with `selection` the selected lines as a second one.
    fn attach_active(&self, view: &Entity<AgentView>, selection: bool, cx: &mut Context<Self>) {
        let mut attached = Vec::new();
        if let Some(Tab { target: Target::File(path), kind: TabKind::Note(editor), .. }) =
            self.active.and_then(|index| self.tabs.get(index))
        {
            attached.push(Attached::Note(path.clone()));
            let editor = editor.read(cx);
            let range = editor.selection();
            let text = editor.text().to_string();
            if selection
                && range.start < range.end
                && let (Some(chosen), Some(before)) = (text.get(range.clone()), text.get(..range.start))
            {
                let first = before.matches('\n').count() + 1;
                let last = first + chosen.trim_end_matches('\n').matches('\n').count();
                attached.push(Attached::Lines { path: path.clone(), first, last, text: chosen.to_owned() });
            }
        }
        view.update(cx, |view, cx| view.attach(attached, cx));
    }

    fn focus_agent(&self, view: &Entity<AgentView>, window: &mut Window, cx: &mut Context<Self>) {
        let handle = view.read(cx).input().read(cx).focus_handle(cx);
        window.focus(&handle);
    }

    /// The panel was shown: the first time the dock gets the panel's width; the input takes the keys.
    pub(super) fn agent_panel_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents.widened {
            self.agents.widened = true;
            // shortcut: the right dock has one width for all its panels, so this widens the others too.
            self.links_width = self.links_width.clamp(PANEL_WIDTH, crate::settings::MAX_PANEL_WIDTH);
        }
        if let Some(view) = self.panel_agent() {
            self.focus_agent(&view, window, cx);
        }
    }

    /// `agent:open`: the panel with its conversation, a new one when there is none; with no agent on,
    /// the settings page "Agents".
    pub(super) fn open_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.agent_kind() else {
            if self.settings_view.is_none() {
                self.open_settings(window, cx);
            }
            if let Some(view) = &self.settings_view {
                view.update(cx, |view, cx| view.open(Section::Agents, window, cx));
            }
            return;
        };
        let view = match self.panel_agent() {
            Some(view) => view,
            None => self.new_agent_view(Conversation::new(kind), window, cx),
        };
        self.agents.shown = Some(view.entity_id());
        self.attach_active(&view, false, cx);
        self.show_panel(PanelKind::Agent, window, cx);
    }

    /// `agent:new`: a new conversation in the panel; the others stay open.
    pub(super) fn new_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.agent_kind() else { return self.open_agent(window, cx) };
        self.agents.menu = None;
        let view = self.new_agent_view(Conversation::new(kind), window, cx);
        self.attach_active(&view, false, cx);
        self.show_panel(PanelKind::Agent, window, cx);
    }

    /// `agent:open-tab`: the panel's conversation (or a new one) moves into a tab.
    pub(super) fn open_agent_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.agent_kind() else { return self.open_agent(window, cx) };
        self.agents.menu = None;
        let view = match self.panel_agent() {
            Some(view) => view,
            None => self.new_agent_view(Conversation::new(kind), window, cx),
        };
        view.update(cx, |view, cx| view.set_tab(true, cx));
        let target = Target::Agent(self.agents.next_tab);
        self.agents.next_tab = self.agents.next_tab.wrapping_add(1);
        self.push_tab(target, TabKind::Agent(view.clone()), SaveState::default(), self.groups.focused(), window, cx);
        self.focus_agent(&view, window, cx);
    }

    /// `agent:ask-selection`: the panel with the open note and the selected lines as chips.
    pub(super) fn ask_agent_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.active;
        self.open_agent(window, cx);
        if let Some(view) = self.panel_agent().filter(|_| self.active == note) {
            self.attach_active(&view, true, cx);
        }
    }

    /// `agent:stop`.
    pub(super) fn stop_agent(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.current_agent() {
            view.update(cx, |view, cx| view.stop(cx));
        }
    }

    /// Ends the process of one conversation and keeps its history.
    pub(super) fn close_agent(&mut self, view: &Entity<AgentView>, window: &mut Window, cx: &mut Context<Self>) {
        view.update(cx, |view, cx| view.close(cx));
        self.save_agent_history(view, cx);
        self.agents.open.retain(|other| other != view);
        if self.agents.shown == Some(view.entity_id()) {
            self.agents.shown = None;
        }
        self.agents.menu = None;
        if let Some(index) = self.agent_tab(view) {
            self.close(index, window, cx);
        }
        cx.notify();
    }

    /// Ends every conversation of the window: the vault or the app closes.
    pub(crate) fn close_agents(&mut self, cx: &mut Context<Self>) {
        for view in std::mem::take(&mut self.agents.open) {
            view.update(cx, |view, cx| view.close(cx));
            self.save_agent_history(&view, cx);
        }
        self.agents.shown = None;
    }

    fn save_agent_history(&mut self, view: &Entity<AgentView>, cx: &mut Context<Self>) {
        let Some(history) = &self.agents.history else { return };
        let conversation = view.read(cx).conversation();
        if conversation.turns.is_empty() {
            return;
        }
        // shortcut: a synchronous write of one small JSON file per turn; move it off the main
        // thread when long conversations make it noticeable.
        if let Err(error) = history.save(conversation) {
            self.report(format!("cannot save the conversation: {error}"), cx);
        }
    }

    fn agent_event(
        &mut self,
        view: &Entity<AgentView>,
        event: &AgentViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // The agent reads what the user sees.
            AgentViewEvent::BeforeSend => self.save_all(cx),
            AgentViewEvent::Changed => {
                self.save_agent_history(view, cx);
                cx.notify();
            }
            AgentViewEvent::Undo { turn } => self.undo_agent_turn(view, *turn, window, cx),
            AgentViewEvent::OpenLink { target, new_tab } => {
                let from = self.active_file().or_else(|| VaultPath::new("Untitled.md"));
                let path = from.and_then(|from| self.session.index().resolve(target.trim(), &from).cloned());
                if let Some(path) = path {
                    self.open_file(&path, *new_tab, window, cx);
                }
            }
            AgentViewEvent::OpenUrl(url) => self.open_note_url(url, window, cx),
        }
    }

    /// Puts back every file of the turn inside the vault, last change first, and only while the file
    /// still holds what the agent wrote.
    fn undo_agent_turn(&mut self, view: &Entity<AgentView>, turn: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(turn) = view.read(cx).conversation().turns.get(turn).cloned() else { return };
        let root = self.vault_root().to_owned();
        let mut kept = Vec::new();
        let mut outside = turn.steps.iter().any(|step| matches!(step.step, StepKind::Run(_)));
        for change in turn.changes.iter().rev() {
            let Some(path) = VaultPath::from_fs(&root, &change.path) else {
                outside = true;
                continue;
            };
            let undone = match &change.before {
                Some(before) => {
                    let written = self.session.vault().replace(&path, &change.after, before).is_ok();
                    if written {
                        self.apply_events(vec![VaultEvent::Changed(path.clone())], cx);
                    }
                    written
                }
                None => {
                    let unchanged = self.session.vault().read(&path).is_ok_and(|text| text == change.after);
                    // The session learns of the new file first, in case the watcher has not told it yet.
                    unchanged && {
                        self.apply_events(vec![VaultEvent::Changed(path.clone())], cx);
                        let trash = self.deleted_files();
                        self.delete_with_result(&path, trash, window, cx).is_ok()
                    }
                }
            };
            if !undone {
                kept.push(path.as_str().to_owned());
            }
        }
        let mut notice = if kept.is_empty() {
            "Undid the changes of the agent".to_owned()
        } else {
            format!("Changed since, so not undone: {}", kept.join(", "))
        };
        if outside {
            notice.push_str(". Files outside the vault and what commands changed are not undone");
        }
        self.report(notice, cx);
    }

    fn open_agent_from_history(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.agents.menu = None;
        let open = self.agents.open.iter().find(|view| view.read(cx).conversation().id == id).cloned();
        let view = match open {
            Some(view) => view,
            None => {
                let Some(history) = &self.agents.history else { return };
                match history.load(id) {
                    Ok(conversation) if agent_on(&self.agent_setting(), conversation.kind) => {
                        // Opening starts no process: the view starts one at the next message.
                        self.new_agent_view(conversation, window, cx)
                    }
                    Ok(_) => return self.report("The agent of this conversation is off", cx),
                    Err(error) => return self.report(format!("cannot open the conversation: {error}"), cx),
                }
            }
        };
        self.show_agent(&view, window, cx);
    }

    /// Shows one open conversation: its tab, or the panel.
    fn show_agent(&mut self, view: &Entity<AgentView>, window: &mut Window, cx: &mut Context<Self>) {
        self.agents.menu = None;
        if let Some(index) = self.agent_tab(view) {
            self.activate(index, window, cx);
            return;
        }
        view.update(cx, |view, cx| view.set_tab(false, cx));
        self.agents.shown = Some(view.entity_id());
        self.show_panel(PanelKind::Agent, window, cx);
    }

    fn toggle_agent_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        let same = matches!(
            (&self.agents.menu, &menu),
            (Some(Menu::Conversations), Menu::Conversations)
                | (Some(Menu::History(_)), Menu::History(_))
                | (Some(Menu::More), Menu::More)
        );
        self.agents.menu = if same { None } else { Some(menu) };
        cx.notify();
    }

    /// The panel: the head with the title and its buttons, the conversation, and the open menu.
    pub(super) fn agent_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme(cx).clone();
        let view = self.panel_agent();
        let title = view.as_ref().map_or_else(
            || "Agent".to_owned(),
            |view| {
                let title = &view.read(cx).conversation().title;
                if title.is_empty() { "New conversation".to_owned() } else { title.clone() }
            },
        );
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(40.))
            .px(px(10.))
            .border_b_1()
            .border_color(colors.border)
            .child(icon(IconName::Lightbulb).text_color(colors.accent_text))
            .child(
                named(div(), "agent-head-title")
                    .flex()
                    .flex_1()
                    .min_w(px(0.))
                    .items_center()
                    .gap_1()
                    .px(px(4.))
                    .cursor_pointer()
                    .child(
                        div()
                            .truncate()
                            .text_size(FONT_UI_SMALL)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text)
                            .child(title),
                    )
                    .child(icon(IconName::ChevronDown).text_color(colors.text_muted))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_agent_menu(Menu::Conversations, cx))),
            )
            .child(
                icon_button("agent-head-history", IconName::History, cx)
                    .debug_selector(|| "agent-head-history".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        let entries = this.agents.history.as_ref().map(History::list).unwrap_or_default();
                        this.toggle_agent_menu(Menu::History(entries), cx);
                    })),
            )
            .child(
                icon_button("agent-head-new", IconName::Add, cx)
                    .debug_selector(|| "agent-head-new".into())
                    .on_click(cx.listener(|this, _, window, cx| this.new_agent(window, cx))),
            )
            .child(
                icon_button("agent-head-more", IconName::Ellipsis, cx)
                    .debug_selector(|| "agent-head-more".into())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_agent_menu(Menu::More, cx))),
            );
        let body = match &view {
            Some(view) => view.clone().into_any_element(),
            None => div()
                .p(px(16.))
                .text_size(FONT_UI_SMALL)
                .text_color(colors.text_faint)
                .child("No conversation")
                .into_any_element(),
        };
        named(div(), "agent-panel")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.background)
            .child(head)
            .child(div().flex_1().min_h(px(0.)).child(body))
            .children(self.agents.menu.as_ref().map(|menu| self.agent_menu(menu, cx)))
            .into_any_element()
    }

    fn agent_menu(&self, menu: &Menu, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme(cx).clone();
        let row = |id: String, label: String| {
            named(div(), id)
                .px(px(10.))
                .py(px(6.))
                .rounded(RADIUS_S)
                .cursor_pointer()
                .truncate()
                .text_size(FONT_UI_SMALL)
                .text_color(colors.text)
                .hover(|row| row.bg(colors.surface_hover))
                .child(label)
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        match menu {
            Menu::Conversations => {
                for (index, view) in self.agents.open.iter().enumerate() {
                    let conversation = view.read(cx).conversation();
                    let label = if conversation.title.is_empty() {
                        "New conversation".to_owned()
                    } else {
                        conversation.title.clone()
                    };
                    let view = view.clone();
                    rows.push(
                        row(format!("agent-menu-conversation-{index}"), label)
                            .on_click(cx.listener(move |this, _, window, cx| this.show_agent(&view, window, cx)))
                            .into_any_element(),
                    );
                }
            }
            Menu::History(entries) => {
                for (index, entry) in entries.iter().enumerate() {
                    let id = entry.id.clone();
                    rows.push(
                        row(format!("agent-menu-history-{index}"), entry.title.clone())
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.open_agent_from_history(&id, window, cx)),
                            )
                            .into_any_element(),
                    );
                }
            }
            Menu::More => {
                rows.push(
                    row("agent-menu-tab".into(), "Open in a tab".into())
                        .on_click(cx.listener(|this, _, window, cx| this.open_agent_tab(window, cx)))
                        .into_any_element(),
                );
                rows.push(
                    row("agent-menu-close".into(), "Close conversation".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(view) = this.panel_agent() {
                                this.close_agent(&view, window, cx);
                            }
                        }))
                        .into_any_element(),
                );
            }
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .text_size(FONT_UI_SMALLER)
                    .text_color(colors.text_faint)
                    .child("No conversations yet")
                    .into_any_element(),
            );
        }
        named(div(), "agent-menu")
            .absolute()
            .top(px(40.))
            .left(px(8.))
            .right(px(8.))
            .p(px(4.))
            .flex()
            .flex_col()
            .rounded(RADIUS_M)
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .shadow_md()
            .children(rows)
            .into_any_element()
    }
}

#[cfg(test)]
impl Workspace {
    /// Sessions start from `start` instead of the program, and conversations are kept in `history`.
    pub(crate) fn set_agent_start_for_test(&mut self, start: StartFn, history: Option<PathBuf>) {
        self.agents.start = Some(start);
        self.agents.history = history.map(History::open);
    }

    pub(crate) fn agent_views_for_test(&self) -> Vec<Entity<AgentView>> {
        self.agents.open.clone()
    }

    pub(crate) fn agents_on_for_test(&self) -> bool {
        self.agents_on()
    }
}
