//! The app's keys, its menu bar, and saving everything before it quits.

use std::{cell::RefCell, collections::BTreeMap};

use gpui::{App, Global, Menu, MenuItem, WeakEntity};

use crate::{commands, root::Root};

pub use commands::actions::*;

/// The key context the workspace registers, and every key below asks for.
pub const CONTEXT: &str = "Workspace";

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

/// The hotkeys the keymap has been given so far, so the next call adds only the difference.
#[derive(Default)]
struct HotkeysApplied(commands::Hotkeys);
impl Global for HotkeysApplied {}

/// Rebinds the commands whose key differs from the last call (the first call: from the defaults).
pub(crate) fn apply_hotkeys(hotkeys: &commands::Hotkeys, cx: &mut App) {
    let bindings = commands::overrides(&cx.default_global::<HotkeysApplied>().0, hotkeys);
    cx.set_global(HotkeysApplied(hotkeys.clone()));
    if !bindings.is_empty() {
        cx.bind_keys(bindings);
        set_menus(cx);
    }
}

/// The menu bar. On macOS the first menu is the application menu.
fn set_menus(cx: &App) {
    cx.set_menus(vec![
        menu("Olivin", &["app:quit"]),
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
                "",
                "app:go-back",
                "app:go-forward",
            ],
        ),
    ]);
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
            root.update(cx, |root, cx| root.save_all(cx)).ok();
        }
    });
}
