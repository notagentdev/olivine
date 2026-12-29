//! The window's root view: picker, then loading, then workspace. Contract: `docs/contracts.md`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static PROCESS_START: OnceLock<Instant> = OnceLock::new();
pub(crate) const SLOW_START: Duration = Duration::from_secs(5);

/// Record the beginning of the process before initializing the application.
pub fn mark_process_start() {
    PROCESS_START.get_or_init(Instant::now);
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct StartupTime {
    pub before: Duration,
    pub vault: Duration,
    pub first_frame: Duration,
}

impl StartupTime {
    pub fn line(self) -> String {
        format!(
            "Last start: {:.1} s (before the vault {:.1} s, vault {:.1} s, first frame {:.1} s)",
            (self.before + self.vault + self.first_frame).as_secs_f64(),
            self.before.as_secs_f64(),
            self.vault.as_secs_f64(),
            self.first_frame.as_secs_f64()
        )
    }

    pub fn notice(self, enabled: bool) -> Option<String> {
        (enabled && self.before + self.vault + self.first_frame > SLOW_START).then(|| self.line())
    }
}

use gpui::{App, Context, Entity, IntoElement, Render, SharedString, Subscription, Window, div, prelude::*, px};
use olivin_core::VaultPath;
use olivin_ui::{ThemeCatalog, theme, theme_catalog};
use olivin_vault::VaultRegistry;

use crate::picker::{PickerEvent, VaultPicker, folder_name};
use crate::settings::{self, WindowFrame};
use crate::title_bar::{Platform, TitleBar};
use crate::workspace::{Workspace, WorkspaceEvent};
use crate::{Session, keys};

/// Matches the desktop entry in `packaging/linux/olivin.desktop`.
pub const APP_ID: &str = "olivin";

/// Returns false only if window creation failed.
/// When Git started the program as its password helper (`GIT_ASKPASS`, `SSH_ASKPASS`): hands the question in the first
/// argument to the app that runs Git and prints its answer for Git. The exit code, or `None` for an ordinary start.
pub fn git_askpass() -> Option<i32> {
    let address = std::env::var(olivin_vault::ASKPASS).ok()?;
    let prompt = std::env::args().nth(1).unwrap_or_default();
    Some(match olivin_vault::askpass_client(&address, &prompt) {
        Some(answer) => {
            println!("{answer}");
            0
        }
        None => 1,
    })
}

pub fn open_window(launch: Launch, cx: &mut App) -> bool {
    use gpui::{WindowDecorations, WindowOptions};
    if launch.vault.as_ref().is_some_and(|path| keys::activate_vault(path, None, cx)) {
        return true;
    }
    // A one-off --window size leaves the normal desktop layout untouched.
    let file = (launch.window.is_none() && !cfg!(test)).then(|| settings::path().with_file_name("window.json"));
    let options = WindowOptions {
        titlebar: Some(titlebar_options()),
        window_decorations: Some(WindowDecorations::Server),
        app_id: Some(APP_ID.to_owned()),
        ..crate::window_placement::options(file.as_deref(), launch.window.unwrap_or((1200, 800)), cx)
    };
    if let Err(error) = cx.open_window(options, move |window, cx| {
        cx.new(|cx| {
            if let Some(file) = file {
                crate::window_placement::watch(file, window, cx);
            }
            Root::new(launch, window, cx)
        })
    }) {
        eprintln!("olivin: cannot open the window: {error}");
        return false;
    }
    true
}

/// The title bar options for a new window, from the value in the settings file.
/// The custom frame is transparent and places the traffic lights itself; the native one leaves
/// the title bar to the system.
pub fn titlebar_options() -> gpui::TitlebarOptions {
    let frame = settings::load_with_themes(&settings::path(), &ThemeCatalog::default()).window_frame;
    titlebar_options_for(frame)
}

fn titlebar_options_for(frame: WindowFrame) -> gpui::TitlebarOptions {
    gpui::TitlebarOptions {
        title: Some("Olivine".into()),
        appears_transparent: frame == WindowFrame::Custom,
        traffic_light_position: match frame {
            WindowFrame::Custom => Some(gpui::point(gpui::px(13.), gpui::px(13.))),
            WindowFrame::Native => None,
        },
    }
}

/// What the command line asked the app to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// The vault folder: the first positional argument.
    pub vault: Option<PathBuf>,
    /// Vault paths to open in that vault.
    pub open: Vec<String>,
    /// Show the graph.
    pub graph: bool,
    /// Query to show in the search panel.
    pub search: Option<String>,
    /// Command palette ids, in argument order.
    pub commands: Vec<String>,
    /// Initial window size in points.
    pub window: Option<(u32, u32)>,
}

impl Launch {
    /// Reads the arguments without the program name.
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Self {
        let mut launch = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--graph" => launch.graph = true,
                "--command" | "--search" | "--window" => {
                    let Some(value) = args.next() else {
                        eprintln!("olivin: missing value for {arg}");
                        break;
                    };
                    if arg == "--command" {
                        launch.commands.push(value);
                    } else if arg == "--search" {
                        launch.search = Some(value);
                    } else {
                        launch.window = value.split_once('x').and_then(|(w, h)| {
                            Some((w.parse::<u32>().ok()?.max(600), h.parse::<u32>().ok()?.max(400)))
                        });
                        if launch.window.is_none() {
                            eprintln!("olivin: bad window size {value}");
                        }
                    }
                }
                _ if launch.vault.is_some() => launch.open.push(arg),
                _ => launch.vault = Some(PathBuf::from(arg)),
            }
        }
        launch
    }
}

/// What the window shows.
enum Phase {
    /// No vault: the list of known ones.
    Picker(Entity<VaultPicker>),
    /// Reserve the vault while its session loads.
    Loading(PathBuf),
    /// A vault is open.
    Workspace(Entity<Workspace>),
}

/// Windows must not overwrite one another's recent vaults with stale snapshots.
struct Registry(Entity<VaultRegistry>);
impl gpui::Global for Registry {}

/// The window's root view.
pub struct Root {
    phase: Phase,
    launch_commands: Vec<String>,
    pub(crate) title_bar: TitleBar,
    registry: Entity<VaultRegistry>,
    interface_font: Option<SharedString>,
    /// The file the theme mode lives in, when this window may write it.
    settings: Option<PathBuf>,
    /// The profiles file of the agent API, when this window may start its server.
    agents: Option<PathBuf>,
    _appearance: Subscription,
}

impl Root {
    pub fn new(launch: Launch, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Additional headless windows inherit the fixture, never the user's settings or agent server.
        #[cfg(test)]
        if let Some(registry) = cx.try_global::<Registry>() {
            return Self::build(
                launch,
                registry.0.clone(),
                TitleBar::new(Platform::current(), WindowFrame::default()),
                window,
                cx,
            );
        }
        let file = settings::path();
        cx.set_global(ThemeCatalog::load(&file.with_file_name("themes")));
        olivin_ui::watch_theme_files(cx);
        let settings = settings::load_with_themes(&file, theme_catalog(cx));
        olivin_ui::set_theme_mode(settings.theme, cx);
        olivin_ui::set_accent(settings.accent, cx);
        crate::keys::apply_hotkeys(&settings.hotkeys, cx);
        let agents = olivin_agent_api::Agents::default_file();
        let registry = cx
            .try_global::<Registry>()
            .map(|registry| registry.0.clone())
            .unwrap_or_else(|| cx.new(|_| VaultRegistry::load()));
        let mut root =
            Self::build(launch, registry, TitleBar::new(Platform::current(), settings.window_frame), window, cx);
        if let Phase::Workspace(workspace) = &root.phase {
            let workspace = workspace.clone();
            workspace.update(cx, |workspace, cx| {
                workspace.set_settings_file(file.clone(), cx);
                workspace.set_agents_file(agents.clone(), cx);
                // The snippets of the vault, next to the ones beside the settings file.
                crate::snippets::remember_vault(cx, workspace.vault_root().to_path_buf());
            });
        }
        root.interface_font = settings::font_family(&settings.interface_font);
        root.settings = Some(file);
        root.agents = Some(agents);
        root
    }

    /// [`Root::new`] with the list of known vaults read from somewhere else:
    /// a test points it at a temporary file instead of the user's own list.
    pub fn with(launch: Launch, registry: VaultRegistry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_title_bar(launch, registry, TitleBar::new(Platform::current(), WindowFrame::default()), window, cx)
    }

    pub(crate) fn with_title_bar(
        launch: Launch,
        registry: VaultRegistry,
        title_bar: TitleBar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let registry = cx.new(|_| registry);
        Self::build(launch, registry, title_bar, window, cx)
    }

    fn build(
        launch: Launch,
        registry: Entity<VaultRegistry>,
        title_bar: TitleBar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.set_dock_menu(keys::dock_menu(registry.read(cx).vaults()));
        cx.set_global(Registry(registry.clone()));
        // The phase below is replaced at once, by `open` or by `show_picker`.
        let appearance = cx.observe_window_appearance(window, |_: &mut Self, window, cx| {
            olivin_ui::system_appearance_changed(window.appearance(), cx)
        });
        let mut root = Self {
            phase: Phase::Loading(PathBuf::new()),
            launch_commands: Vec::new(),
            title_bar,
            registry,
            interface_font: None,
            settings: None,
            agents: None,
            _appearance: appearance,
        };
        let this = cx.weak_entity();
        keys::remember_root(window.window_handle(), this.clone());
        window.on_window_should_close(cx, move |window, cx| {
            // A window whose view is gone has nothing left to save.
            this.update(cx, |root, cx| root.close_requested(window, cx)).unwrap_or(true)
        });
        match launch.vault.clone() {
            Some(path) => root.open(path, Some(launch), window, cx),
            None => root.show_picker(None, window, cx),
        }
        root
    }

    pub(crate) fn vault_path<'a>(&'a self, cx: &'a App) -> Option<&'a Path> {
        match &self.phase {
            Phase::Picker(_) => None,
            Phase::Loading(path) => Some(path),
            Phase::Workspace(workspace) => Some(workspace.read(cx).vault_root()),
        }
    }

    #[cfg(test)]
    pub(crate) fn show_picker_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_picker(None, window, cx);
    }

    /// Shows the picker over a freshly read vault list.
    fn show_picker(&mut self, error: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        window.set_background_appearance(gpui::WindowBackgroundAppearance::Opaque);
        let vaults = self.registry.read(cx).vaults().to_vec();
        let picker = cx.new(|cx| {
            let mut picker = VaultPicker::new(vaults, cx);
            picker.set_error(error, cx);
            picker
        });
        cx.subscribe_in(&picker, window, |this, _, event: &PickerEvent, window, cx| match event {
            PickerEvent::Open(path) => this.open(path.clone(), None, window, cx),
        })
        .detach();
        window.set_window_title("Olivine");
        self.phase = Phase::Picker(picker);
        cx.notify();
    }

    /// Loads the vault at `path` off the UI thread. `launch` is the command line,
    /// applied once the vault it named is on screen.
    fn open(&mut self, path: PathBuf, launch: Option<Launch>, window: &mut Window, cx: &mut Context<Self>) {
        // A launch was checked before creating the window in `open_window`.
        if launch.is_none() && keys::activate_vault(&path, Some(window.window_handle()), cx) {
            return;
        }
        if !path.is_dir() {
            self.show_picker(Some(format!("{} is not a folder", path.display())), window, cx);
            return;
        }
        window.set_background_appearance(gpui::WindowBackgroundAppearance::Opaque);
        self.phase = Phase::Loading(path.canonicalize().unwrap_or_else(|_| path.clone()));
        cx.notify();

        // A Dock launch after startup must not count the time the app has been running.
        let start = if launch.is_some() && cx.windows().is_empty() {
            PROCESS_START.get().copied().unwrap_or_else(Instant::now)
        } else {
            Instant::now()
        };
        let load_path = path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let started = Instant::now();
                    let result = Session::load(&load_path);
                    let loaded = Instant::now();
                    if let Ok((session, _)) = &result
                        && std::env::var_os("OLIVIN_PERF").is_some()
                    {
                        eprintln!("olivin perf: load {:?}, {} entries", started.elapsed(), session.entries().len());
                    }
                    (result, started, loaded)
                })
                .await;
            let (result, load_started, loaded) = result;
            match result {
                Ok((session, warnings)) => {
                    this.update_in(cx, |this, window, cx| {
                        this.opened(path, session, warnings, launch, window, cx);
                        if let Phase::Workspace(workspace) = &this.phase {
                            workspace.update(cx, |workspace, _| {
                                workspace.startup_pending = Some((start, load_started, loaded))
                            });
                        }
                    })
                    .ok();
                }
                Err(error) => {
                    let message = format!("{}: {error}", path.display());
                    this.update_in(cx, |this, window, cx| this.show_picker(Some(message), window, cx)).ok();
                }
            }
        })
        .detach();
    }

    /// Shows what `Session::load` read: the workspace, remembering the vault.
    fn opened(
        &mut self,
        path: PathBuf,
        session: Session,
        mut warnings: Vec<String>,
        launch: Option<Launch>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.registry.update(cx, |registry, _| registry.touch(&path)) {
            warnings.push(format!("olivin: cannot remember the vault: {error}"));
        }
        cx.set_dock_menu(keys::dock_menu(self.registry.read(cx).vaults()));
        cx.add_recent_document(session.vault().root());
        let workspace = cx.new(|cx| Workspace::new(session, warnings, self.title_bar.clone(), window, cx));
        cx.subscribe_in(&workspace, window, |this, _, event: &WorkspaceEvent, window, cx| match event {
            WorkspaceEvent::CloseVault => this.close_vault(window, cx),
            WorkspaceEvent::ReloadVault => this.reload_vault(window, cx),
            WorkspaceEvent::CloseWithoutSaving { quit } => {
                this.stop_agent_server(cx);
                window.remove_window();
                if *quit {
                    cx.defer(keys::quit);
                }
            }
        })
        .detach();
        if let Some(file) = self.settings.clone() {
            workspace.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
        }
        if let Some(file) = self.agents.clone() {
            workspace.update(cx, |workspace, cx| workspace.set_agents_file(file, cx));
        }
        window.set_window_title(&format!("Olivine — {}", folder_name(&path)));
        self.phase = Phase::Workspace(workspace.clone());
        cx.notify();

        if launch.as_ref().is_none_or(|launch| launch.open.is_empty()) {
            workspace.update(cx, |workspace, cx| workspace.restore_layout(window, cx));
        } else {
            workspace.update(cx, |workspace, _| workspace.restore_panels());
        }
        let Some(launch) = launch else { return };
        let app: &mut App = cx;
        for target in launch.open {
            match VaultPath::new(&target) {
                Some(path) => workspace.update(app, |workspace, cx| workspace.open_path(&path, window, cx)),
                None => eprintln!("olivin: not a path in the vault: {target}"),
            }
        }
        if launch.graph {
            workspace.update(app, |workspace, cx| workspace.open_graph(window, cx));
        }
        if let Some(query) = launch.search {
            workspace.update(app, |workspace, cx| workspace.open_search(query, window, cx));
        }
        self.launch_commands = launch.commands;
    }

    /// Reads the open vault again from its files, keeping its tabs and layout.
    fn reload_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Workspace(workspace) = &self.phase else { return };
        let path = workspace.read(cx).vault_root().to_path_buf();
        self.interface_font = workspace.read(cx).interface_family();
        self.stop_agent_server(cx);
        self.open(path, None, window, cx);
    }

    /// Leaves the vault: the picker, with the vault list as it is on disk now.
    fn close_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Phase::Workspace(workspace) = &self.phase {
            self.interface_font = workspace.read(cx).interface_family();
        }
        self.save_all(cx);
        self.stop_agent_server(cx);
        self.show_picker(None, window, cx);
    }

    /// The close button of the own title bar: closes the window, unless it asks first.
    pub(crate) fn close_window(window: &mut Window, cx: &mut App) {
        let root = window.root::<Self>().flatten();
        if root.is_none_or(|root| root.update(cx, |root, cx| root.close_requested(window, cx))) {
            window.remove_window();
        }
    }

    /// The window is asked to close: whether it may, with its agent API server stopped if so.
    fn close_requested(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let close = self.may_close(false, window, cx);
        if close {
            self.stop_agent_server(cx);
        }
        close
    }

    /// Writes every unsaved tab; whether the window may close (or the app quit) now. When text
    /// could not be saved the window asks the user instead and says no.
    pub(crate) fn may_close(&mut self, quit: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Phase::Workspace(workspace) = &self.phase else { return true };
        workspace.clone().update(cx, |workspace, cx| workspace.may_close(quit, window, cx))
    }

    /// The workspace, when a vault is open.
    pub(crate) fn workspace(&self) -> Option<&Entity<Workspace>> {
        match &self.phase {
            Phase::Workspace(workspace) => Some(workspace),
            _ => None,
        }
    }

    /// Stops the agent API server of the open workspace, if one is running.
    pub(crate) fn stop_agent_server(&mut self, cx: &mut Context<Self>) {
        if let Phase::Workspace(workspace) = &self.phase {
            let workspace = workspace.clone();
            workspace.update(cx, |workspace, cx| {
                workspace.stop_agent_server();
                // No agent process outlives the vault or the app.
                workspace.close_agents(cx);
            });
        }
    }

    /// Writes every unsaved tab before the vault or the window closes.
    pub(crate) fn save_all(&mut self, cx: &mut Context<Self>) {
        if let Phase::Workspace(workspace) = &self.phase {
            let workspace = workspace.clone();
            workspace.update(cx, |workspace, cx| workspace.save_all(cx));
        }
    }

    /// Forgets the pages the web viewer has shown, when the app ends and the setting says so.
    pub(crate) fn forget_web_history(&mut self, cx: &mut Context<Self>) {
        if let Phase::Workspace(workspace) = &self.phase {
            let workspace = workspace.clone();
            workspace.update(cx, |workspace, cx| workspace.clear_web_history_at_end(cx));
        }
    }
}

#[cfg(test)]
impl Root {
    pub(crate) fn set_settings_path_for_test(&mut self, file: PathBuf) {
        self.settings = Some(file);
    }

    pub(crate) fn loading_for_test(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Loading("vault".into());
        cx.notify();
    }

    pub(crate) fn workspace_for_test(&self) -> Option<&Entity<Workspace>> {
        self.workspace()
    }

    pub(crate) fn picker_for_test(&self) -> Option<&Entity<VaultPicker>> {
        match &self.phase {
            Phase::Picker(picker) => Some(picker),
            _ => None,
        }
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // One global serves every window: each sets it to its own state before its views draw.
        let translucent = self.workspace().is_some_and(|workspace| workspace.read(cx).translucent());
        cx.set_global(crate::Translucent(translucent));
        let theme = theme(cx);
        let content = match &self.phase {
            Phase::Picker(picker) => picker.clone().into_any_element(),
            Phase::Loading(path) => div()
                .size_full()
                .bg(theme.background)
                .text_color(theme.text)
                .text_sm()
                .child(format!("Opening {}…", folder_name(path)))
                .into_any_element(),
            Phase::Workspace(workspace) => {
                // Action dispatch needs the workspace's first frame to register its handlers.
                for id in std::mem::take(&mut self.launch_commands) {
                    if crate::commands::find(&id).is_none() {
                        eprintln!("olivin: no command {id}");
                        continue;
                    }
                    let workspace = workspace.clone();
                    window.defer(cx, move |window, cx| {
                        workspace.update(cx, |workspace, cx| workspace.run_command(&id, window, cx));
                    });
                }
                return workspace.clone().into_any_element();
            }
        };
        let layout = self.title_bar.layout(window);
        let header = self
            .title_bar
            .content(window)
            .pl(px(layout.left_inset))
            .children(self.title_bar.app_button(theme))
            .child(self.title_bar.drag_area(div().flex_1().h_full()))
            .when(layout.captions, |header| header.child(self.title_bar.captions(window, theme)));
        div()
            .flex()
            .flex_col()
            .size_full()
            .when_some(self.interface_font.clone(), |root, family| root.font_family(family))
            .child(self.title_bar.strip(theme).child(header))
            .child(div().flex_1().min_h(px(0.)).child(content))
            .children(self.title_bar.popup_element(theme, window))
            .children(self.title_bar.resize_edges(window))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn a_vault_removed_during_loading_returns_to_the_picker(cx: &mut gpui::TestAppContext) {
        use crate::ui_tests::{Fixture, repaint, start};
        let fixture = Fixture::new(&[]);
        let (root, cx) = start(cx, &fixture, Launch::default());
        let removed = fixture.dir.path().join("removed");
        std::fs::create_dir(&removed).unwrap();
        root.update_in(cx, |root, window, cx| {
            root.open(removed.clone(), None, window, cx);
            assert!(matches!(root.phase, Phase::Loading(_)));
            std::fs::remove_dir(&removed).unwrap();
        });
        repaint(cx);
        cx.read(|app| {
            let picker = root.read(app).picker_for_test().unwrap().read(app);
            assert!(picker.error_for_test().unwrap().contains(&removed.display().to_string()));
        });
    }

    #[gpui::test]
    fn registry_write_failure_does_not_prevent_reloading_vault_settings(cx: &mut gpui::TestAppContext) {
        use crate::ui_tests::{Fixture, opening, repaint, start, status, workspace};
        let fixture = Fixture::new(&[]);
        let (root, cx) = start(cx, &fixture, opening(&fixture));
        let dir = fixture.dir.path();
        let registry = dir.join("vaults.json");
        std::fs::remove_file(&registry).unwrap();
        std::fs::create_dir(registry).unwrap();
        let settings = dir.join("settings.json");
        std::fs::write(&settings, r#"{"interface_font":"Example"}"#).unwrap();
        root.update_in(cx, |root, window, cx| {
            root.settings = Some(settings);
            root.agents = Some(dir.join("agents.json"));
            root.reload_vault(window, cx);
        });
        repaint(cx);
        let workspace = workspace(cx, &root);
        assert_eq!(
            workspace.read_with(cx, |ws, _| ws.interface_family()).as_ref().map(|font| font.as_ref()),
            Some("Example")
        );
        assert!(status(cx, &workspace).unwrap().contains("cannot remember the vault"));
    }

    #[gpui::test]
    fn a_bad_launch_path_does_not_prevent_later_notes_from_opening(cx: &mut gpui::TestAppContext) {
        use crate::ui_tests::{Fixture, active_path, opening, start, workspace};
        let fixture = Fixture::new(&[("one.md", "one")]);
        let launch = Launch { open: vec!["../outside.md".into(), "one.md".into()], ..opening(&fixture) };
        let (root, cx) = start(cx, &fixture, launch);
        assert_eq!(active_path(cx, &workspace(cx, &root)).as_deref(), Some("one.md"));
        assert!(cx.read(|app| root.read(app).picker_for_test().is_none()));
    }

    #[gpui::test]
    fn picker_and_loading_remain_opaque_with_translucency_in_the_file(cx: &mut gpui::TestAppContext) {
        let fixture = crate::ui_tests::Fixture::new(&[]);
        let file = fixture.dir.path().join("settings.json");
        std::fs::write(&file, r#"{"translucent_window":true}"#).unwrap();
        cx.update(|cx| {
            olivin_ui::init(cx);
            olivin_editor::init(cx);
            olivin_whiteboard::init(cx);
            crate::init(cx);
        });
        let registry = VaultRegistry::load_from(fixture.dir.path().join("vaults.json"));
        let (root, cx) = cx.add_window_view(|window, cx| Root::with(Launch::default(), registry, window, cx));
        cx.update(|window, cx| {
            cx.set_global(crate::Translucent(true));
            root.update(cx, |root, cx| {
                root.settings = Some(file);
                root.show_picker(None, window, cx);
            });
        });
        cx.run_until_parked();
        assert!(!cx.read(|cx| cx.global::<crate::Translucent>().0));
        root.update(cx, Root::loading_for_test);
        cx.run_until_parked();
        assert!(!cx.read(|cx| cx.global::<crate::Translucent>().0));
    }

    #[test]
    fn startup_time_formats_and_notifies_only_over_the_limit() {
        let short = StartupTime {
            before: Duration::from_millis(200),
            vault: Duration::from_millis(900),
            first_frame: Duration::from_millis(300),
        };
        assert_eq!(short.line(), "Last start: 1.4 s (before the vault 0.2 s, vault 0.9 s, first frame 0.3 s)");
        assert_eq!(short.notice(true), None);
        let slow = StartupTime {
            before: Duration::from_secs(1),
            vault: Duration::from_secs(4),
            first_frame: Duration::from_secs(1),
        };
        assert_eq!(
            slow.notice(true),
            Some("Last start: 6.0 s (before the vault 1.0 s, vault 4.0 s, first frame 1.0 s)".into())
        );
        assert_eq!(slow.notice(false), None);
        let at_limit = StartupTime { before: SLOW_START, vault: Duration::ZERO, first_frame: Duration::ZERO };
        assert_eq!(at_limit.notice(true), None);
    }

    #[test]
    fn the_custom_frame_is_transparent_and_places_the_traffic_lights() {
        let custom = titlebar_options_for(WindowFrame::Custom);
        assert_eq!(custom.title.as_ref().map(|title| title.as_str()), Some("Olivine"));
        assert!(custom.appears_transparent);
        assert_eq!(custom.traffic_light_position, Some(gpui::point(gpui::px(13.), gpui::px(13.))));
        let native = titlebar_options_for(WindowFrame::Native);
        assert_eq!(native.title.as_ref().map(|title| title.as_str()), Some("Olivine"));
        assert!(!native.appears_transparent);
        assert_eq!(native.traffic_light_position, None);
    }

    fn args(args: &[&str]) -> Launch {
        Launch::from_args(args.iter().map(|arg| (*arg).to_string()))
    }

    #[test]
    fn nothing() {
        let launch = args(&[]);
        assert_eq!(launch.vault, None);
        assert!(launch.open.is_empty());
        assert!(!launch.graph);
    }

    #[test]
    fn a_vault() {
        let launch = args(&["/vaults/notes"]);
        assert_eq!(launch.vault.as_deref(), Some(std::path::Path::new("/vaults/notes")));
        assert!(launch.open.is_empty());
        assert!(!launch.graph);
    }

    #[test]
    fn a_vault_with_files() {
        let launch = args(&["/vaults/notes", "a.md", "folder/b.canvas"]);
        assert_eq!(launch.vault.as_deref(), Some(std::path::Path::new("/vaults/notes")));
        assert_eq!(launch.open, ["a.md", "folder/b.canvas"]);
        assert!(!launch.graph);
    }

    #[test]
    fn flags_leave_the_vault_and_paths_in_order() {
        let launch = args(&[
            "--command",
            "terminal:open",
            "vault",
            "--search",
            "two words",
            "a.md",
            "--graph",
            "--window",
            "1600x1000",
            "b.md",
            "--command",
            "command-palette:open",
        ]);
        assert_eq!(launch.vault, Some(PathBuf::from("vault")));
        assert_eq!(launch.open, ["a.md", "b.md"]);
        assert!(launch.graph);
        assert_eq!(launch.search.as_deref(), Some("two words"));
        assert_eq!(launch.window, Some((1600, 1000)));
        assert_eq!(launch.commands, ["terminal:open", "command-palette:open"]);
    }

    #[test]
    fn missing_values_are_ignored() {
        for flag in ["--command", "--search", "--window"] {
            assert_eq!(args(&["vault", flag]), args(&["vault"]));
        }
    }

    #[test]
    fn window_size_requires_two_dimensions_and_clamps_each() {
        for bad in ["800", "x400", "800x", "axb", "600x400x2", "-1x500"] {
            assert_eq!(args(&["--window", bad]).window, None);
        }
        assert_eq!(args(&["--window", "1x800"]).window, Some((600, 800)));
        assert_eq!(args(&["--window", "900x0"]).window, Some((900, 400)));
    }

    #[gpui::test]
    fn launch_command_opens_settings_after_an_unknown_id(cx: &mut gpui::TestAppContext) {
        use crate::ui_tests::{Fixture, repaint, start, workspace};
        let fixture = Fixture::new(&[]);
        let launch = args(&[fixture.root.to_str().unwrap(), "--command", "unknown", "--command", "app:open-settings"]);
        let (root, cx) = start(cx, &fixture, launch);
        repaint(cx);
        let workspace = workspace(cx, &root);
        assert!(cx.read(|app| workspace.read(app).settings_view_for_test().is_some()));
    }

    #[gpui::test]
    fn launch_search_shows_matching_notes(cx: &mut gpui::TestAppContext) {
        use crate::ui_tests::{Fixture, repaint, start, workspace};
        let fixture = Fixture::new(&[("a.md", "needle"), ("b.md", "haystack")]);
        let launch = args(&["--search", "needle", fixture.root.to_str().unwrap()]);
        let (root, cx) = start(cx, &fixture, launch);
        repaint(cx);
        let workspace = workspace(cx, &root);
        let panel = cx.read(|app| workspace.read(app).search_for_test().cloned()).unwrap();
        assert_eq!(cx.read(|app| panel.read(app).count_for_test()).as_deref(), Some("1 note"));
    }

    #[test]
    fn graph_in_every_position() {
        for argv in [
            vec!["--graph", "/vaults/notes", "a.md"],
            vec!["/vaults/notes", "--graph", "a.md"],
            vec!["/vaults/notes", "a.md", "--graph"],
            vec!["--graph"],
            vec!["--graph", "--graph"],
        ] {
            let launch = args(&argv);
            assert!(launch.graph, "{argv:?}");
        }
        assert_eq!(
            args(&["--graph", "/vaults/notes", "a.md"]).vault.as_deref(),
            Some(std::path::Path::new("/vaults/notes"))
        );
        assert_eq!(args(&["/vaults/notes", "--graph", "a.md"]).open, ["a.md"]);
        assert_eq!(args(&["/vaults/notes", "a.md", "--graph"]).open, ["a.md"]);
        assert_eq!(args(&["--graph"]).vault, None);
    }
}
