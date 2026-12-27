//! The agent window in the app: which agents are on, the panel and the tab, the commands, saving
//! before sending, Undo of a turn and the history.
//! Contract: `docs/contracts.md`, "olivin (the app): the agent window". Look: `docs/design.md`,
//! "Agent window".

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnyElement, Context, Entity, EntityId, Focusable, FontWeight, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};
use olivin_agent_view::{AgentView, AgentViewEvent, Chosen, Host, MENU_HEIGHT, StartFn};
use olivin_agents::{AgentKind, Attached, Conversation, Entry, History, Model, Program, Rights, StartOptions};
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
    /// The open menu, and the conversation whose head opened it (`None`: the panel's empty head).
    menu: Option<(Option<EntityId>, Menu)>,
    /// What goes along: the open note and its selected lines, and what they were worked out from.
    context: Option<(ContextKey, Vec<Attached>)>,
    /// The models each program named last, as kept beside the history; new conversations offer them before
    /// they start.
    models: Vec<(AgentKind, Vec<Model>)>,
    /// The agents whose program is being asked for its models.
    asking: Vec<AgentKind>,
    /// The setting changed in another window: close the conversations of agents that are off at the next frame.
    check_off: bool,
    /// Whether the panel was opened in this window, and the dock made 440 wide.
    widened: bool,
}

/// The key of the rights chosen last, beside the agents in the setting `agent_window`.
const RIGHTS: &str = "rights";
/// In the setting `agent_window`: the agent chosen last (`AGENT`), and by its id the model and the level of each.
const CHOSEN: &str = "chosen";
const AGENT: &str = "agent";

/// The width of the panel when it is first opened.
const PANEL_WIDTH: f32 = 440.;

/// The open note, its selection and the length of its text: the chips are worked out again when one changes.
type ContextKey = (Option<VaultPath>, std::ops::Range<usize>, usize);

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

/// Where a file goes that a program needs at its start; `None` when the app has no data folder.
fn data_folder(root: &Path) -> Option<PathBuf> {
    let snapshots = super::recovery::snapshot_folder(root)?;
    Some(snapshots.parent()?.parent()?.join("agent-window"))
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

/// Asks a program for its models, off the main thread; no message is sent.
#[cfg(not(test))]
fn ask_models(kind: AgentKind, options: StartOptions) -> Vec<Model> {
    olivin_agents::models(kind, options)
}

#[cfg(test)]
fn ask_models(kind: AgentKind, _: StartOptions) -> Vec<Model> {
    vec![Model { id: format!("{}-one", kind.id()), name: "One".into() }]
}

impl Workspace {
    fn agent_setting(&self) -> serde_json::Map<String, serde_json::Value> {
        self.settings.as_ref().map(|(_, settings)| settings.agent_window.clone()).unwrap_or_default()
    }

    /// The agent the user chose last, while it is on and its program was found; else the first agent that is on and
    /// whose program was found, else the first that is on.
    fn agent_kind(&self) -> Option<AgentKind> {
        let stored = self.agent_setting();
        let found = |kind| self.agents.found.iter().flatten().any(|(other, found)| *other == kind && found.is_ok());
        let on = || AgentKind::ALL.into_iter().filter(|kind| agent_on(&stored, *kind));
        let last = stored.get(CHOSEN).and_then(|chosen| chosen.get(AGENT)?.as_str());
        on().find(|kind| found(*kind) && Some(kind.id()) == last)
            .or_else(|| on().find(|kind| found(*kind)))
            .or_else(|| on().next())
    }

    /// Whether any agent is on: only then are the panel, the tab, the ribbon button and the commands there.
    pub(super) fn agents_on(&self) -> bool {
        self.agent_kind().is_some()
    }

    /// Whether an agent is on and its program is on this computer: only then widgets are made and changed.
    pub(super) fn agents_ready(&self) -> bool {
        let stored = self.agent_setting();
        self.agents.found.iter().flatten().any(|(kind, found)| found.is_ok() && agent_on(&stored, *kind))
    }

    /// Whether the panel of the widgets is there: an agent can make one, or the vault has one.
    pub(super) fn widgets_on(&self) -> bool {
        self.agents_ready()
            || self.session.entries().iter().any(|entry| !entry.is_dir && olivin_widgets::is_widget(&entry.path))
    }

    /// What the settings page starts from.
    pub(super) fn agent_settings_initial(&self) -> (serde_json::Map<String, serde_json::Value>, Option<Found>) {
        (self.agent_setting(), self.agents.found.clone())
    }

    /// The settings changed the setting `agent_window`.
    pub(super) fn set_agent_window(
        &mut self,
        mut stored: serde_json::Map<String, serde_json::Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, settings)) = &mut self.settings {
            // The settings page does not know the rights and the model: they stay as chosen in the agent window.
            for key in [RIGHTS, CHOSEN] {
                stored.remove(key);
                if let Some(value) = settings.agent_window.get(key) {
                    stored.insert(key.into(), value.clone());
                }
            }
            settings.agent_window = stored;
        }
        self.agents_changed(window, cx);
    }

    /// Closes the conversations of agents that are off and looks for the programs again.
    pub(super) fn agents_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_off_agents(window, cx);
        self.find_agents(cx);
        cx.notify();
    }

    /// The setting was changed in another window: its agents that are off are closed here at the next frame.
    pub(super) fn agent_setting_changed_elsewhere(&mut self) {
        self.agents.check_off = true;
    }

    /// Work of every frame: conversations of agents turned off elsewhere close, an open panel has a conversation, and
    /// the chips follow the active tab.
    pub(super) fn agent_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.agents.check_off) {
            self.close_off_agents(window, cx);
        }
        // An open panel always has an input: after a start of the app, and when its conversation was closed.
        if self.panel_shown(PanelKind::Agent)
            && self.panel_agent().is_none()
            && let Some(kind) = self.agent_kind()
        {
            self.new_agent_view(Conversation::new(kind), window, cx);
        }
        self.sync_agent_context(cx);
    }

    fn close_off_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.share_agent_host(cx);
        self.ask_agent_models(cx);
        if let Some(settings) = self.settings_view.clone() {
            settings.update(cx, |settings, cx| settings.set_agent_programs(found, cx));
        }
        cx.notify();
    }

    fn share_agent_host(&mut self, cx: &mut Context<Self>) {
        let host = self.agent_host(cx);
        for view in self.agents.open.clone() {
            view.update(cx, |view, cx| view.set_host(host.clone(), cx));
        }
    }

    /// An agent that is on and never ran here has no list of models yet: its program is asked once, so that a
    /// model can be chosen before the first message.
    fn ask_agent_models(&mut self, cx: &mut Context<Self>) {
        let host = self.agent_host(cx);
        for (kind, program) in host.agents {
            if !self.agent_models(kind).is_empty() || self.agents.asking.contains(&kind) {
                continue;
            }
            self.agents.asking.push(kind);
            let options = StartOptions {
                program,
                folder: host.folder.clone(),
                data: host.data.clone(),
                model: None,
                effort: None,
                rights: Rights::AskFirst,
                resume: None,
            };
            let answer = cx.background_executor().spawn(async move { ask_models(kind, options) });
            cx.spawn(async move |this, cx| {
                let models = answer.await;
                this.update(cx, |this, cx| {
                    this.agents.asking.retain(|asked| *asked != kind);
                    if !models.is_empty() && this.agent_models(kind).is_empty() {
                        this.keep_agent_models(kind, models, cx);
                        this.share_agent_host(cx);
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    fn agent_host(&mut self, cx: &Context<Self>) -> Host {
        let stored = self.agent_setting();
        let agents = self
            .agents
            .found
            .iter()
            .flatten()
            .filter(|(kind, _)| agent_on(&stored, *kind))
            .filter_map(|(kind, found)| found.as_ref().ok().map(|program| (*kind, program.path.clone())))
            .collect::<Vec<_>>();
        let root = self.vault_root().to_owned();
        let mut host = Host::new(root.clone(), data_folder(&root).unwrap_or_default(), agents);
        host.models = AgentKind::ALL.into_iter().map(|kind| (kind, self.agent_models(kind))).collect();
        host.rights = stored.get(RIGHTS).and_then(|rights| rights.as_str()).and_then(Rights::from_id);
        host.chosen = AgentKind::ALL
            .into_iter()
            .filter_map(|kind| {
                let of = stored.get(CHOSEN)?.get(kind.id())?;
                let text = |key| Some(of.get(key)?.as_str()?.to_owned());
                Some((kind, Chosen { model: text("model"), effort: text("effort") }))
            })
            .collect();
        let workspace = cx.weak_entity();
        host.find = Rc::new(move |target, cx| {
            let workspace = workspace.upgrade()?;
            let session = &workspace.read(cx).session;
            let found = session.index().resolve(target, &VaultPath::new("answer.md")?)?;
            Some(found.to_fs(session.vault().root()))
        });
        if let Some(start) = &self.agents.start {
            host.start = start.clone();
        }
        host
    }

    fn new_agent_view(
        &mut self,
        mut conversation: Conversation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<AgentView> {
        if conversation.turns.is_empty() {
            conversation.models = self.agent_models(conversation.kind);
        }
        let host = self.agent_host(cx);
        if conversation.turns.is_empty() {
            conversation.rights = host.rights.unwrap_or_else(|| Rights::start(conversation.kind));
            let chosen = host.chosen(conversation.kind);
            (conversation.model, conversation.effort) = (chosen.model, chosen.effort);
        }
        let view = cx.new(|cx| AgentView::new(conversation, host, window, cx));
        cx.subscribe_in(&view, window, |this, view, event: &AgentViewEvent, window, cx| {
            this.agent_event(view, event, window, cx);
        })
        .detach();
        self.agents.open.push(view.clone());
        self.agents.shown = Some(view.entity_id());
        view
    }

    /// Conversations of the panel in which nothing was sent or typed do not pile up when another one takes the place.
    fn drop_empty_agents(&mut self, cx: &mut Context<Self>) {
        let empty = |view: &Entity<AgentView>| {
            let view = view.read(cx);
            view.conversation().turns.is_empty() && view.input().read(cx).text().is_empty()
        };
        let kept = self.agents.open.iter().filter(|view| self.agent_tab(view).is_some() || !empty(view));
        self.agents.open = kept.cloned().collect();
    }

    fn agent_tab(&self, view: &Entity<AgentView>) -> Option<usize> {
        self.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Agent(other) if other == view))
    }

    /// The conversation the panel shows: the chosen one, unless it is in a tab, else the last opened one.
    pub(super) fn panel_agent(&self) -> Option<Entity<AgentView>> {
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

    /// The chips of every conversation follow the active tab: its note, and its selected lines when there are any.
    fn sync_agent_context(&mut self, cx: &mut Context<Self>) {
        if self.agents.open.is_empty() {
            return;
        }
        let Some(attached) = self.active_context(cx) else { return };
        for view in &self.agents.open {
            view.update(cx, |view, cx| view.attach(attached.clone(), cx));
        }
    }

    /// What goes along from the active tab; `None` while the agent window itself is the active tab: then what
    /// went along before stays.
    fn active_context(&mut self, cx: &mut Context<Self>) -> Option<Vec<Attached>> {
        let tab = self.active.and_then(|index| self.tabs.get(index));
        if matches!(tab, Some(Tab { kind: TabKind::Agent(_) | TabKind::Panel(PanelKind::Agent), .. })) {
            return None;
        }
        if let Some(Tab { target: Target::File(path), kind: TabKind::Widget(_), .. }) = tab {
            let errors = self.widget_errors(path);
            let widget = Attached::Widget { path: path.clone(), errors };
            self.agents.context = None;
            return Some(vec![widget]);
        }
        let Some(Tab { target: Target::File(path), kind: TabKind::Note(editor), .. }) = tab else {
            self.agents.context = None;
            return Some(Vec::new());
        };
        let editor = editor.read(cx);
        let range = editor.selection();
        let text = editor.text();
        // shortcut: an edit that keeps the length and the selection keeps the old lines; worked out per frame
        // otherwise, which costs a count of the lines before the selection.
        let key = (Some(path.clone()), range.clone(), text.len());
        if let Some((known, attached)) = &self.agents.context
            && *known == key
        {
            return Some(attached.clone());
        }
        let mut attached = vec![Attached::Note(path.clone())];
        if range.start < range.end
            && let (Some(chosen), Some(before)) = (text.get(range.clone()), text.get(..range.start))
        {
            let first = before.matches('\n').count() + 1;
            let last = first + chosen.trim_end_matches('\n').matches('\n').count();
            attached.push(Attached::Lines { path: path.clone(), first, last, text: chosen.to_owned() });
        }
        self.agents.context = Some((key, attached.clone()));
        Some(attached)
    }

    pub(super) fn focus_agent(&self, view: &Entity<AgentView>, window: &mut Window, cx: &mut Context<Self>) {
        let handle = view.read(cx).input().read(cx).focus_handle(cx);
        window.focus(&handle);
    }

    /// The panel was shown: the first time the dock gets the panel's width; the input takes the keys.
    pub(super) fn agent_panel_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents.widened {
            self.agents.widened = true;
            // shortcut: the right dock has one width for all its panels, so this widens the others too.
            self.links_width = self.links_width.max(PANEL_WIDTH);
        }
        if let Some(view) = self.panel_agent() {
            self.focus_agent(&view, window, cx);
        }
    }

    /// The settings page "Agents".
    pub(super) fn open_agent_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_view.is_none() {
            self.open_settings(window, cx);
        }
        if let Some(view) = &self.settings_view {
            view.update(cx, |view, cx| view.open(Section::Agents, window, cx));
        }
    }

    /// `agent:open`: the panel with its conversation, a new one when there is none; with no agent on,
    /// the settings page "Agents".
    pub(super) fn open_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.agent_kind() else { return self.open_agent_settings(window, cx) };
        let view = match self.panel_agent() {
            Some(view) => view,
            None => self.new_agent_view(Conversation::new(kind), window, cx),
        };
        self.agents.shown = Some(view.entity_id());
        self.sync_agent_context(cx);
        self.show_panel(PanelKind::Agent, window, cx);
    }

    /// `agent:new`: a new conversation in the panel; the others stay open.
    pub(super) fn new_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.agent_kind() else { return self.open_agent(window, cx) };
        self.agents.menu = None;
        self.drop_empty_agents(cx);
        self.new_agent_view(Conversation::new(kind), window, cx);
        self.sync_agent_context(cx);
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
        let target = Target::Agent(view.read(cx).conversation().id.clone());
        self.push_tab(target, TabKind::Agent(view.clone()), SaveState::default(), self.groups.focused(), window, cx);
        self.title_agent_tab(&view, cx);
        self.focus_agent(&view, window, cx);
    }

    /// Restore the local conversation only. A session starts on the next message.
    pub(super) fn restore_agent_tab(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(TabKind, String)> {
        let open = self.agents.open.iter().find(|view| view.read(cx).conversation().id == id).cloned();
        let view = if let Some(view) = open {
            if !agent_on(&self.agent_setting(), view.read(cx).conversation().kind) {
                return None;
            }
            view
        } else {
            let conversation = self.agents.history.as_ref()?.load(id).ok()?;
            if conversation.id != id || !agent_on(&self.agent_setting(), conversation.kind) {
                return None;
            }
            let shown = self.agents.shown;
            let view = self.new_agent_view(conversation, window, cx);
            self.agents.shown = shown;
            view
        };
        view.update(cx, |view, cx| view.set_tab(true, cx));
        let title = agent_title(Some(&view), cx);
        Some((TabKind::Agent(view), title))
    }

    /// The tab of a conversation is called by its title.
    fn title_agent_tab(&mut self, view: &Entity<AgentView>, cx: &mut Context<Self>) {
        let title = agent_title(Some(view), cx);
        if let Some(tab) = self.agent_tab(view).and_then(|index| self.tabs.get_mut(index)) {
            // The tab's own title, which a terminal also sets.
            tab.terminal_title = Some(title);
        }
    }

    /// `agent:ask-selection`: the panel with the open note and the selected lines as chips (they follow the
    /// selection anyway).
    pub(super) fn ask_agent_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_agent(window, cx);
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

    /// The models the program of `kind` named last: from this window, else from beside the history.
    fn agent_models(&mut self, kind: AgentKind) -> Vec<Model> {
        if let Some((_, models)) = self.agents.models.iter().find(|(known, _)| *known == kind) {
            return models.clone();
        }
        let models = self.agents.history.as_ref().map(|history| history.models(kind)).unwrap_or_default();
        self.agents.models.push((kind, models.clone()));
        models
    }

    fn keep_agent_models(&mut self, kind: AgentKind, models: Vec<Model>, cx: &mut Context<Self>) {
        if let Some(history) = &self.agents.history
            && let Err(error) = history.save_models(kind, &models)
        {
            self.report(format!("cannot keep the models of the agent: {error}"), cx);
        }
        self.agents.models.retain(|(known, _)| *known != kind);
        self.agents.models.push((kind, models));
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
                let conversation = view.read(cx).conversation();
                let (kind, models) = (conversation.kind, conversation.models.clone());
                if !models.is_empty() && self.agent_models(kind) != models {
                    self.keep_agent_models(kind, models, cx);
                }
                self.title_agent_tab(view, cx);
                self.show_new_widgets(view, window, cx);
                cx.notify();
            }
            AgentViewEvent::Edited => self.show_new_widgets(view, window, cx),
            AgentViewEvent::Rights(rights) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.agent_window.insert(RIGHTS.into(), rights.id().into());
                }
                self.save_settings(cx);
                // The view that sent this is told too, once its own update is over.
                self.share_agent_host(cx);
            }
            AgentViewEvent::Chosen(kind, chosen) => {
                if let Some((_, settings)) = &mut self.settings {
                    let mut all =
                        settings.agent_window.get(CHOSEN).and_then(|all| all.as_object()).cloned().unwrap_or_default();
                    all.insert(AGENT.into(), kind.id().into());
                    all.insert(kind.id().into(), serde_json::json!({ "model": chosen.model, "effort": chosen.effort }));
                    settings.agent_window.insert(CHOSEN.into(), all.into());
                }
                self.save_settings(cx);
                self.share_agent_host(cx);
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

    /// Olivine wrote a text file of the vault: every open conversation is told, so that Undo leaves the user's
    /// own writes alone. Returns what it told, one path per conversation: a scripted session records nothing.
    pub(super) fn tell_saved(&self, path: &VaultPath, text: &str, cx: &Context<Self>) -> Vec<PathBuf> {
        let path = self.vault_root().join(path.as_str());
        for view in &self.agents.open {
            view.read(cx).saved(&path, text);
        }
        vec![path; self.agents.open.len()]
    }

    /// Puts back every file of the turn inside the vault, last change first, and only while the file
    /// still holds what the agent wrote. The view says "Undone" only when a file was put back.
    fn undo_agent_turn(&mut self, view: &Entity<AgentView>, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(turn) = view.read(cx).conversation().turns.get(index).cloned() else { return };
        let root = self.vault_root().to_owned();
        let mut kept = Vec::new();
        let mut put_back = 0;
        let mut outside = false;
        for change in turn.changes.iter().rev() {
            // Compared after following links: the program may name the vault by another path than the app.
            let Some(path) = olivin_agents::relative(&change.path, &root)
                .ok()
                .and_then(|inside| VaultPath::from_fs(&root, &root.join(inside)))
            else {
                outside = true;
                continue;
            };
            let undone = match (&change.before, &change.after) {
                (Some(before), after) => {
                    let vault = self.session.vault();
                    let written = match after {
                        Some(after) => vault.replace(&path, after, before).is_ok(),
                        None => vault.create_new(&path, before).is_ok(),
                    };
                    if written {
                        self.apply_events(vec![VaultEvent::Changed(path.clone())], cx);
                        self.tell_saved(&path, before, cx);
                    }
                    written
                }
                (None, None) => true,
                (None, Some(after)) => {
                    let unchanged = self.session.vault().read(&path).is_ok_and(|text| text == *after);
                    // The session learns of the new file first, in case the watcher has not told it yet.
                    unchanged && {
                        self.apply_events(vec![VaultEvent::Changed(path.clone())], cx);
                        let trash = self.deleted_files();
                        self.delete_with_result(&path, trash, window, cx).is_ok()
                    }
                }
            };
            if undone {
                put_back += 1;
            } else {
                kept.push(path.as_str().to_owned());
            }
        }
        if put_back > 0 {
            view.update(cx, |view, cx| view.undone(index, cx));
        }
        let mut notice = if kept.is_empty() {
            "Undid the changes of the agent".to_owned()
        } else {
            format!("Changed since, so not undone: {}", kept.join(", "))
        };
        if outside {
            notice.push_str(". Files outside the vault are not undone");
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
                        self.drop_empty_agents(cx);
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

    fn toggle_agent_menu(&mut self, owner: Option<EntityId>, menu: Menu, cx: &mut Context<Self>) {
        let same = matches!(
            (&self.agents.menu, &menu),
            (Some((_, Menu::Conversations)), Menu::Conversations)
                | (Some((_, Menu::History(_))), Menu::History(_))
                | (Some((_, Menu::More)), Menu::More)
        ) && self.agents.menu.as_ref().is_some_and(|(known, _)| *known == owner);
        self.agents.menu = if same { None } else { Some((owner, menu)) };
        cx.notify();
    }

    /// The panel: the head, the conversation and the open menu, on `surface`.
    pub(super) fn agent_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme(cx).clone();
        let view = self.panel_agent();
        let body = match &view {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        };
        named(div(), "agent-panel")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.surface)
            .child(self.agent_head("agent-head", view.as_ref(), cx))
            .child(div().flex_1().min_h(px(0.)).child(body))
            .children(self.agent_menu(view.as_ref(), cx))
            .into_any_element()
    }

    /// A conversation in a tab: the same head as the panel's, on `background`.
    pub(super) fn agent_tab_document(&self, view: &Entity<AgentView>, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme(cx).clone();
        named(div(), "agent-tab")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.background)
            .child(self.agent_head("agent-tab-head", Some(view), cx))
            .child(div().flex_1().min_h(px(0.)).child(view.clone()))
            .children(self.agent_menu(Some(view), cx))
            .into_any_element()
    }

    /// The head of the panel and of a tab: the icon, the title with the list of open conversations, History,
    /// Add and Ellipsis. `key` starts the names of its parts.
    fn agent_head(&self, key: &str, view: Option<&Entity<AgentView>>, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme(cx).clone();
        let owner = view.map(Entity::entity_id);
        let title = agent_title(view, cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(40.))
            .px(px(10.))
            .border_b_1()
            .border_color(colors.border)
            .child(icon(IconName::Robot).text_color(colors.accent_text))
            .child(
                named(div(), format!("{key}-title"))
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
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.toggle_agent_menu(owner, Menu::Conversations, cx)),
                    ),
            )
            .child({
                let id = format!("{key}-history");
                icon_button(SharedString::from(id.clone()), IconName::History, cx).debug_selector(move || id).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let entries = this.agents.history.as_ref().map(History::list).unwrap_or_default();
                        this.toggle_agent_menu(owner, Menu::History(entries), cx);
                    }),
                )
            })
            .child({
                let id = format!("{key}-new");
                icon_button(SharedString::from(id.clone()), IconName::Add, cx)
                    .debug_selector(move || id)
                    .on_click(cx.listener(|this, _, window, cx| this.new_agent(window, cx)))
            })
            .child({
                let id = format!("{key}-more");
                icon_button(SharedString::from(id.clone()), IconName::Ellipsis, cx)
                    .debug_selector(move || id)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_agent_menu(owner, Menu::More, cx)))
            })
            .into_any_element()
    }

    /// The open menu, when the head of `view` opened it: 320 high at most, then it scrolls.
    fn agent_menu(&self, view: Option<&Entity<AgentView>>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let owner = view.map(Entity::entity_id);
        let (_, menu) = self.agents.menu.as_ref().filter(|(known, _)| *known == owner)?;
        let in_tab = view.is_some_and(|view| self.agent_tab(view).is_some());
        let colors = theme(cx).clone();
        let row = |id: String, label: String| {
            named(div(), id)
                .flex_none()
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
                    let label = agent_title(Some(view), cx);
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
                if !in_tab {
                    rows.push(
                        row("agent-menu-tab".into(), "Open in a tab".into())
                            .on_click(cx.listener(|this, _, window, cx| this.open_agent_tab(window, cx)))
                            .into_any_element(),
                    );
                }
                if let Some(view) = view.filter(|view| view.read(cx).can_compact()).cloned() {
                    rows.push(
                        row("agent-menu-summarize".into(), "Summarize conversation".into())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.agents.menu = None;
                                view.update(cx, |view, cx| view.compact(cx));
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                if let Some(view) = view.cloned() {
                    rows.push(
                        row("agent-menu-close".into(), "Close conversation".into())
                            .on_click(cx.listener(move |this, _, window, cx| this.close_agent(&view, window, cx)))
                            .into_any_element(),
                    );
                }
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
        let menu = named(div(), "agent-menu")
            .absolute()
            .top(px(40.))
            .left(px(8.))
            .right(px(8.))
            .max_h(px(MENU_HEIGHT))
            .overflow_y_scroll()
            .p(px(4.))
            .flex()
            .flex_col()
            .rounded(RADIUS_M)
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .shadow_md()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.agents.menu = None;
                cx.notify();
            }))
            .children(rows);
        // It lies over the whole place: a press beside the menu only closes it.
        Some(div().absolute().inset_0().occlude().child(menu).into_any_element())
    }
}

/// The title of a conversation, "New conversation" before its first message, "Agent" without one.
fn agent_title(view: Option<&Entity<AgentView>>, cx: &gpui::App) -> String {
    match view.map(|view| view.read(cx).conversation().title.as_str()) {
        None => "Agent".to_owned(),
        Some("") => "New conversation".to_owned(),
        Some(title) => title.to_owned(),
    }
}

#[cfg(test)]
impl Workspace {
    /// Sessions start from `start` instead of the program, and conversations are kept in `history`.
    pub(crate) fn set_agent_start_for_test(&mut self, start: StartFn, history: Option<PathBuf>) {
        self.agents.start = Some(start);
        self.agents.history = history.map(History::open);
    }

    /// The agents that are on with their programs, as a session would get them.
    pub(crate) fn agent_host_for_test(&mut self, cx: &Context<Self>) -> Host {
        self.agent_host(cx)
    }

    /// A conversation of `kind`: the window always takes the first agent that is on, so a test that needs two
    /// kinds opens the second one here.
    pub(crate) fn new_agent_of_for_test(&mut self, kind: AgentKind, window: &mut Window, cx: &mut Context<Self>) {
        self.new_agent_view(Conversation::new(kind), window, cx);
    }

    pub(crate) fn agent_views_for_test(&self) -> Vec<Entity<AgentView>> {
        self.agents.open.clone()
    }

    pub(crate) fn agent_menu_open_for_test(&self) -> bool {
        self.agents.menu.is_some()
    }

    pub(crate) fn agents_on_for_test(&self) -> bool {
        self.agents_on()
    }
}
