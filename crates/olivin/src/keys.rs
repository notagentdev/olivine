//! The app's keys, its menu bar, and saving everything before it quits.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use gpui::{AnyWindowHandle, App, EntityId, Global, KeyBinding, Menu, MenuItem, WeakEntity};
use olivin_vault::KnownVault;

use crate::{
    commands,
    picker::{by_recent, folder_name},
    root::{Launch, Root, open_window},
    title_bar::Request,
};

#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = olivin, no_json)]
struct OpenVault(PathBuf);

pub use commands::actions::*;

#[cfg(test)]
#[path = "windows_tests.rs"]
mod windows_tests;

/// The key context for app commands.
pub const CONTEXT: &str = "Workspace";
/// The key context set by `olivin_editor` for a note, not a single-line input.
pub(crate) const EDITOR_CONTEXT: &str = "Editor";

/// Binds the workspace keys, sets the menu bar and saves on quit. Called once,
/// by `main.rs` and by the tests.
pub fn init(cx: &mut App) {
    cx.bind_keys(commands::bindings(&BTreeMap::new()));
    set_menus(cx);
    cx.on_action(|_: &NewWindow, cx| {
        open_window(Launch::default(), cx);
    });
    cx.on_action(|OpenVault(path), cx| {
        open_window(Launch { vault: Some(path.clone()), ..Launch::default() }, cx);
    });
    cx.on_action(|_: &Minimize, cx| window_request(Request::Minimize, cx));
    cx.on_action(|_: &Zoom, cx| window_request(Request::Zoom, cx));
    // The window the action came from is borrowed while it is dispatched.
    cx.on_action(|_: &Quit, cx: &mut App| cx.defer(quit));
    cx.on_app_quit(|cx| {
        save_everything(cx);
        async {}
    })
    .detach();
}

/// The configured hotkeys and bindings registered by all views during initialization.
struct HotkeysApplied {
    current: commands::Hotkeys,
    defaults: Vec<KeyBinding>,
}
impl Global for HotkeysApplied {}

pub(crate) fn hotkeys(cx: &App) -> &commands::Hotkeys {
    static DEFAULTS: commands::Hotkeys = BTreeMap::new();
    cx.try_global::<HotkeysApplied>().map_or(&DEFAULTS, |hotkeys| &hotkeys.current)
}

/// Rebinds the commands whose key differs from the last call (the first call: from the defaults).
pub(crate) fn apply_hotkeys(hotkeys: &commands::Hotkeys, cx: &mut App) {
    if cx.try_global::<HotkeysApplied>().is_none() {
        let defaults = cx.key_bindings().borrow().bindings().cloned().collect();
        cx.set_global(HotkeysApplied { current: BTreeMap::new(), defaults });
    }
    let applied = cx.global_mut::<HotkeysApplied>();
    let bindings = commands::overrides(&applied.defaults, &applied.current, hotkeys);
    applied.current.clone_from(hotkeys);
    if let Some(bindings) = bindings {
        // GPUI cannot remove individual bindings; NoAction would also mask otherwise valid shortcuts.
        cx.clear_key_bindings();
        cx.bind_keys(bindings);
        set_menus(cx);
    }
}

/// The menu bar. On macOS the first menu is the application menu.
fn set_menus(cx: &App) {
    cx.set_menus(menus());
}

/// The menus of the menu bar, apart from setting it: a test reads them here,
/// because the test platform drops what `set_menus` hands it.
pub(crate) fn menus() -> Vec<Menu> {
    vec![
        menu("Olivine", &["app:about", "", "app:open-settings", "", "app:quit"]),
        menu(
            "File",
            &[
                "file:new-note",
                "file:new-whiteboard",
                "switcher:open",
                "global-search:open",
                "",
                "workspace:close",
                "app:close-vault",
            ],
        ),
        menu(
            "View",
            &[
                "command-palette:open",
                "graph:open",
                "graph:toggle-mode",
                "app:toggle-links-panel",
                "view:dock-note",
                "ai:assistant",
                "workspace:inline-completion",
                "app:toggle-theme",
                "workspace:stacked-tabs",
                "editor:toggle-source",
                "terminal:open",
                "",
                "app:go-back",
                "app:go-forward",
            ],
        ),
        menu(
            "Git",
            &[
                "git:toggle",
                "",
                "git:commit",
                "git:pull",
                "git:push",
                "git:sync",
                "",
                "git:show-changes",
                "git:init",
                "",
                "git:open-settings",
            ],
        ),
        menu(
            "Web viewer",
            &[
                "web-viewer:open",
                "",
                "web-viewer:reader",
                "web-viewer:save-page",
                "web-viewer:save-selection",
                "",
                "web-viewer:back",
                "web-viewer:forward",
                "web-viewer:reload",
                "web-viewer:history",
                "",
                "web-viewer:open-in-browser",
            ],
        ),
        menu("Window", &["app:new-window", "", "window:minimize", "window:zoom"]),
    ]
}

pub(crate) fn dock_menu(vaults: &[KnownVault]) -> Vec<MenuItem> {
    let mut items = menu("Dock", &["app:new-window", ""]).items;
    let mut recent = vaults.to_vec();
    by_recent(&mut recent);
    items.extend(recent.into_iter().map(|vault| MenuItem::action(folder_name(&vault.path), OpenVault(vault.path))));
    items
}

fn window_request(request: Request, cx: &mut App) {
    if let Some(handle) = cx.active_window().and_then(|window| window.downcast::<Root>()) {
        // The active window is borrowed during action dispatch.
        cx.defer(move |cx| {
            handle.update(cx, |root, window, _| root.title_bar.request(request, window)).ok();
        });
    }
}

fn menu(name: &'static str, ids: &[&str]) -> Menu {
    let items = ids
        .iter()
        .filter_map(|id| {
            if id.is_empty() {
                return Some(MenuItem::separator());
            }
            let command = commands::find(id)?;
            Some(MenuItem::Action { name: command.title.into(), action: (command.action)(), os_action: None })
        })
        .collect();
    Menu { name: name.into(), items }
}

thread_local! {
    /// The windows' roots, so quitting can save them without a window at hand.
    static ROOTS: RefCell<Vec<(AnyWindowHandle, WeakEntity<Root>)>> = const { RefCell::new(Vec::new()) };
}

/// Remembers a window's root, for the saves that happen when the app quits.
pub(crate) fn remember_root(window: AnyWindowHandle, root: WeakEntity<Root>) {
    ROOTS.with_borrow_mut(|roots| {
        roots.retain(|(_, root)| root.upgrade().is_some());
        roots.push((window, root));
    });
}

pub(crate) fn activate_vault(path: &Path, except: Option<AnyWindowHandle>, cx: &mut App) -> bool {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let owner = ROOTS.with_borrow(|roots| {
        roots.iter().find_map(|(window, root)| {
            if Some(*window) == except {
                return None;
            }
            (root.upgrade()?.read(cx).vault_path(cx) == Some(path.as_path())).then_some(*window)
        })
    });
    let Some(owner) = owner else { return false };
    cx.defer(move |cx| {
        owner.update(cx, |_, window, _| window.activate_window()).ok();
    });
    true
}

/// Every window's root that is still there.
fn roots() -> Vec<(AnyWindowHandle, WeakEntity<Root>)> {
    ROOTS.with_borrow(Clone::clone)
}

/// Quits, unless a window has text that cannot be saved: that window asks first, and the user
/// who closes it without saving quits again from there.
pub(crate) fn quit(cx: &mut App) {
    for (window, root) in roots() {
        let close = window.update(cx, |_, window, cx| root.update(cx, |root, cx| root.may_close(true, window, cx)));
        if matches!(close, Ok(Ok(false))) {
            return;
        }
    }
    #[cfg(test)]
    QUITS.with(|quits| quits.set(quits.get() + 1));
    save_everything(cx);
    cx.quit();
}

#[cfg(test)]
thread_local! {
    /// How often the app quit: the test platform does nothing on `quit`.
    pub(crate) static QUITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A window wrote the settings file: every other window that keeps its settings there reads it again.
pub(crate) fn settings_saved(file: &Path, saver: EntityId, cx: &mut App) {
    let workspaces: Vec<_> = roots()
        .into_iter()
        .filter_map(|(_, root)| root.upgrade()?.read(cx).workspace().cloned())
        .filter(|workspace| workspace.entity_id() != saver)
        .collect();
    for workspace in workspaces {
        workspace.update(cx, |workspace, cx| workspace.settings_file_changed(file, cx));
    }
}

/// Writes every unsaved tab of every window, before the app goes away. The
/// window-close path does the same for the window being closed.
pub(crate) fn save_everything(cx: &mut App) {
    ROOTS.with_borrow(|roots| {
        for (_, root) in roots {
            // A window whose view is gone has nothing left to save.
            root.update(cx, |root, cx| {
                root.save_all(cx);
                root.stop_agent_server(cx);
            })
            .ok();
        }
    });
    // The history is written while the app still is; "Clear history when the app ends" then deletes it, file and all.
    crate::web_history::flush(cx);
    ROOTS.with_borrow(|roots| {
        for (_, root) in roots {
            root.update(cx, |root, cx| root.forget_web_history(cx)).ok();
        }
    });
}
