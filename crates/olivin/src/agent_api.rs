//! Host lifecycle, thread bridge and event emission for the agent API.
//! Contract: `docs/contracts.md`, "olivin (the app): the host of the agent API".

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use gpui::{AnyWindowHandle, App, AppContext, Context, Global, Task, Window};
use olivin_agent_api::{Agents, ApiError, Call, ErrorCode, Event, Incoming, Server};
use olivin_core::VaultPath;
use serde_json::{Map, Value};

use super::{Tab, TabKind, Target, Workspace, base_tab};

#[path = "web_control.rs"]
pub(super) mod web_control;

/// Signal that the agent API switch changed in the profiles file:
/// every open workspace observes it and starts or stops its own server.
pub(super) struct AgentsSwitch;

impl Global for AgentsSwitch {}

/// Notifies every open workspace to re-read the agent API switch.
pub(super) fn notify_agents_switch(cx: &mut App) {
    cx.set_global(AgentsSwitch);
}

/// A running agent API server owned by an open [`Workspace`].
/// Dropping it stops the server, deletes its endpoint file and joins its receiver thread.
pub(super) struct AgentHost {
    server: Arc<Server>,
    thread: Option<JoinHandle<()>>,
    _task: Task<()>,
}

impl AgentHost {
    pub(super) fn emit(&self, event: &Event) {
        self.server.emit(event);
    }

    pub(super) fn port(&self) -> u16 {
        self.server.port()
    }
}

impl Drop for AgentHost {
    fn drop(&mut self) {
        self.server.stop();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Starts the agent API server and bridges its blocking `recv` loop onto the workspace's window thread.
pub(super) fn start(
    agents_file: PathBuf,
    run_dir: &Path,
    vault: &Path,
    window: AnyWindowHandle,
    cx: &mut Context<Workspace>,
) -> io::Result<AgentHost> {
    let server = Arc::new(Server::start(agents_file, run_dir, vault)?);
    let (sender, receiver) = async_channel::unbounded::<Incoming>();
    let recv_server = Arc::clone(&server);
    let thread = thread::Builder::new().name("olivin-api-host".to_string()).spawn(move || {
        while let Some(incoming) = recv_server.recv() {
            if sender.send_blocking(incoming).is_err() {
                break;
            }
        }
    })?;

    let this = cx.weak_entity();
    let task = cx.spawn(async move |_, cx| {
        while let Ok(incoming) = receiver.recv().await {
            let updated = cx.update_window(window, |_, window, app| {
                this.update(app, |workspace, cx| {
                    workspace.handle_incoming(incoming, window, cx);
                })
                .ok()
            });
            if updated.is_err() {
                break;
            }
        }
    });

    Ok(AgentHost { server, thread: Some(thread), _task: task })
}

pub(super) fn tab_kind_name(tab: &Tab) -> &'static str {
    match &tab.kind {
        TabKind::Note(_) => "note",
        TabKind::Canvas(_) => "canvas",
        TabKind::Base(_) => "base",
        TabKind::Graph(_) => "graph",
        TabKind::Web(_) => "web",
        TabKind::Terminal(_) => "terminal",
        TabKind::Agent(_) => "agent",
        TabKind::Kanban(_) => "kanban",
        TabKind::Tasks(_) => "tasks",
        TabKind::Git(_) => "git",
        TabKind::Panel(_) => "panel",
        TabKind::Empty => "empty",
        TabKind::File(_) => "file",
        TabKind::Widget(_) => "widget",
        TabKind::Parked => match &tab.target {
            Target::Graph => "graph",
            Target::Web(_) => "web",
            Target::Terminal(_) => "terminal",
            Target::Agent(_) => "agent",
            Target::Tasks(_) => "tasks",
            Target::Git(_) => "git",
            Target::Empty => "empty",
            Target::Panel(_) => "panel",
            Target::File(path) => {
                if base_tab::is_base(path) {
                    "base"
                } else if olivin_widgets::is_widget(path) {
                    "widget"
                } else {
                    match path.kind() {
                        olivin_core::FileKind::Note => "note",
                        olivin_core::FileKind::Canvas => "canvas",
                        olivin_core::FileKind::Other => "file",
                    }
                }
            }
        },
    }
}

#[cfg(test)]
#[gpui::test]
fn parked_tabs_report_their_target_kind_before_loading(cx: &mut gpui::TestAppContext) {
    use crate::ui_tests::{Fixture, opening, path, start, workspace};
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let group = cx.read(|app| ws.read(app).groups.focused());
    for (target, kind) in [
        (Target::Graph, "graph"),
        (Target::Web("about:blank".into()), "web"),
        (Target::Terminal(1), "terminal"),
        (Target::Tasks(super::task_tab::Kind::Agenda), "tasks"),
        (Target::Empty, "empty"),
        (Target::Panel(super::PanelKind::Outline), "panel"),
        (Target::File(path("a.base")), "base"),
        (Target::File(path("a.md")), "note"),
        (Target::File(path("a.canvas")), "canvas"),
        (Target::File(path("a.pdf")), "file"),
    ] {
        assert_eq!(tab_kind_name(&Tab::new(group, target)), kind);
    }
}

impl Workspace {
    /// Tells the workspace where the agent profiles file lives and starts the server when enabled.
    pub fn set_agents_file(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        self.agent_host = None;
        self.agent_error = None;
        self.agents_file = Some(file);
        self.sync_agent_server(cx);
    }

    /// Starts or stops this workspace's server to match `enabled` in the profiles file.
    pub(super) fn sync_agent_server(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.agents_file.clone() else {
            self.agent_host = None;
            self.agent_error = None;
            return;
        };
        let agents = Agents::load_from(&file);
        if !agents.enabled {
            self.agent_host = None;
            self.agent_error = None;
            return;
        }
        if self.agent_host.is_some() {
            return;
        }
        let run_dir = file.parent().map_or_else(|| PathBuf::from("run"), |parent| parent.join("run"));
        let vault = self.session.vault().root();
        match start(file, &run_dir, vault, self.window, cx) {
            Ok(host) => {
                self.agent_host = Some(host);
                self.agent_error = None;
            }
            Err(error) => {
                let message = format!("cannot start the agent API: {error}");
                self.agent_error = Some(message.clone());
                self.report(message, cx);
            }
        }
    }

    /// Follows a switch change from any window and refreshes an open settings modal.
    pub(super) fn on_agents_switch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_agent_server(cx);
        if let Some(view) = self.settings_view.clone() {
            let port = self.agent_port();
            let error = self.agent_error().map(str::to_owned);
            view.update(cx, |view, cx| view.refresh_agents(port, error, window, cx));
        }
        cx.notify();
    }

    /// Stops the running agent API server, if any.
    pub(crate) fn stop_agent_server(&mut self) {
        self.agent_host = None;
        self.agent_error = None;
    }

    pub(super) fn agents_file(&self) -> Option<&Path> {
        self.agents_file.as_deref()
    }

    pub(super) fn agent_port(&self) -> Option<u16> {
        self.agent_host.as_ref().map(AgentHost::port)
    }

    pub(super) fn agent_error(&self) -> Option<&str> {
        self.agent_error.as_deref()
    }

    pub(super) fn handle_incoming(&mut self, incoming: Incoming, window: &mut Window, cx: &mut Context<Self>) {
        match incoming {
            Incoming::Call(call) => self.handle_agent_call(call, window, cx),
            Incoming::Ask(ask) => self.enqueue_agent_ask(ask, window, cx),
        }
    }

    /// Dispatches one validated and authorized API call on the main thread: at once, a call on a web page when its script is done.
    pub(crate) fn handle_agent_call(&mut self, call: Call, window: &mut Window, cx: &mut Context<Self>) {
        if web_control::answers_later(call.method().name) {
            return self.handle_web_call(call, cx);
        }
        if call.method().name == "widgets.run" {
            return self.api_widgets_run(call, cx);
        }
        if call.method().name == "search.query" {
            return self.api_search_query(call, cx);
        }
        let result = self.dispatch_agent_call(&call, window, cx);
        call.reply(result);
    }

    fn dispatch_agent_call(
        &mut self,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, ApiError> {
        match call.method().name {
            "app.info" => self.api_app_info(),
            "commands.list" => self.api_commands_list(cx),
            "commands.run" => self.api_commands_run(call, window, cx),
            "files.list" => self.api_files_list(call),
            "files.read" => self.api_files_read(call, cx),
            "files.create" => self.api_files_create(call, window, cx),
            "files.write" => self.api_files_write(call, cx),
            "files.append" => self.api_files_append(call, cx),
            "files.prepend" => self.api_files_prepend(call, cx),
            "files.patch" => self.api_files_patch(call, cx),
            "files.move" => self.api_files_move(call, cx),
            "files.delete" => self.api_files_delete(call, window, cx),
            "folders.create" => self.api_folders_create(call, cx),
            "search.files" => self.api_search_files(call),
            "links.outgoing" => self.api_links_outgoing(call),
            "links.backlinks" => self.api_links_backlinks(call),
            "links.unresolved" => self.api_links_unresolved(call),
            "tags.list" => self.api_tags_list(call),
            "tags.files" => self.api_tags_files(call),
            "properties.read" => self.api_properties_read(call, cx),
            "properties.set" => self.api_properties_set(call, cx),
            "properties.remove" => self.api_properties_remove(call, cx),
            "outline.read" => self.api_outline_read(call, cx),
            "graph.read" => self.api_graph_read(call),
            "bases.views" => self.api_bases_views(call, cx),
            "bases.query" => self.api_bases_query(call, cx),
            "workspace.tabs" => self.api_workspace_tabs(call, cx),
            "workspace.active" => self.api_workspace_active(call, cx),
            "workspace.open" => self.api_workspace_open(call, window, cx),
            "editor.insert" => self.api_editor_insert(call, cx),
            "web.open" => self.api_web_open(call, window, cx),
            "web.downloads" => self.api_web_downloads(call, cx),
            "web.cancelDownload" => self.api_web_cancel_download(call, cx),
            "widgets.errors" => self.api_widgets_errors(call),
            "settings.get" => self.api_settings_get(cx),
            "settings.set" => self.api_settings_set(call, window, cx),
            name if name.starts_with("tasks.") => self.api_task(call, window, cx),
            other => Err(ApiError::new(ErrorCode::MethodNotFound, format!("unknown method: {other}"))),
        }
    }

    pub(super) fn emit_agent_event(&self, event: &Event) {
        if let Some(host) = &self.agent_host {
            host.emit(event);
        }
    }

    pub(super) fn emit_file_event(&self, kind: &'static str, path: &VaultPath) {
        if self.agent_host.is_none() {
            return;
        }
        self.emit_agent_event(&Event { kind, paths: vec![path.as_str().to_owned()], extra: Map::new() });
    }

    pub(super) fn emit_renamed_event(&self, from: &VaultPath, to: &VaultPath) {
        if self.agent_host.is_none() {
            return;
        }
        let mut extra = Map::new();
        extra.insert("from".to_owned(), Value::String(from.as_str().to_owned()));
        extra.insert("to".to_owned(), Value::String(to.as_str().to_owned()));
        self.emit_agent_event(&Event {
            kind: "file.renamed",
            paths: vec![from.as_str().to_owned(), to.as_str().to_owned()],
            extra,
        });
    }

    pub(super) fn emit_active_tab_event(&mut self) {
        let current = self.active.and_then(|index| self.tabs.get(index)).map(|tab| {
            let kind = tab_kind_name(tab);
            (tab.group, tab.target.clone(), kind)
        });
        if current == self.agent_active_tab {
            return;
        }
        self.agent_active_tab.clone_from(&current);
        let Some((_, target, kind)) = current else { return };
        if self.agent_host.is_none() {
            return;
        }
        let paths = target.path().map(|path| vec![path.as_str().to_owned()]).unwrap_or_default();
        let mut extra = Map::new();
        extra.insert("tab".to_owned(), Value::String(kind.to_owned()));
        self.emit_agent_event(&Event { kind: "tab.active", paths, extra });
    }

    #[cfg(test)]
    pub(crate) fn agent_port_for_test(&self) -> Option<u16> {
        self.agent_port()
    }
}
