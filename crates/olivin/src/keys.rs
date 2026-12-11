//! The app's keys, its menu bar, and saving everything before it quits.

use std::{cell::RefCell, collections::BTreeMap};

use gpui::{App, Global, KeyBinding, Menu, MenuItem, WeakEntity};

use crate::{commands, root::Root};

pub use commands::actions::*;

/// The key context for app commands.
pub const CONTEXT: &str = "Workspace";
/// The key context set by `olivin_editor` for a note, not a single-line input.
pub(crate) const EDITOR_CONTEXT: &str = "Editor";

/// Binds the workspace keys, sets the menu bar and saves on quit. Called once,
/// by `main.rs` and by the tests.
pub fn init(cx: &mut App) {
    cx.bind_keys(commands::bindings(&BTreeMap::new()));
    set_menus(cx);
    cx.on_action(|_: &Quit, cx: &mut App| {
        save_everything(cx);
        cx.quit();
    });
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
                "app:toggle-theme",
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
    ]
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
    static ROOTS: RefCell<Vec<WeakEntity<Root>>> = const { RefCell::new(Vec::new()) };
}

/// Remembers a window's root, for the saves that happen when the app quits.
pub(crate) fn remember_root(root: WeakEntity<Root>) {
    ROOTS.with_borrow_mut(|roots| {
        roots.retain(|root| root.upgrade().is_some());
        roots.push(root);
    });
}

/// Writes every unsaved tab of every window, before the app goes away. The
/// window-close path does the same for the window being closed.
pub(crate) fn save_everything(cx: &mut App) {
    ROOTS.with_borrow(|roots| {
        for root in roots {
            // A window whose view is gone has nothing left to save.
            root.update(cx, |root, cx| {
                root.save_all(cx);
                root.stop_agent_server(cx);
            })
            .ok();
        }
    });
}
