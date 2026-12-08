//! The app's keys, its menu bar, and saving everything before it quits.

use std::cell::RefCell;

use gpui::{App, KeyBinding, Menu, MenuItem, WeakEntity, actions};

use crate::root::Root;

actions!(
    olivin,
    [
        NewNote,
        NewWhiteboard,
        CloseTab,
        CloseVault,
        OpenGraph,
        OpenQuickly,
        Search,
        RenameFile,
        ToggleEditorMode,
        ToggleGraphMode,
        ToggleLinksPanel,
        ToggleTheme,
        GoBack,
        GoForward,
        NextTab,
        PreviousTab,
        Tab1,
        Tab2,
        Tab3,
        Tab4,
        Tab5,
        Tab6,
        Tab7,
        Tab8,
        Tab9,
        Quit,
    ]
);

/// The key context the workspace registers, and every key below asks for.
pub const CONTEXT: &str = "Workspace";

/// Binds the workspace keys, sets the menu bar and saves on quit. Called once,
/// by `main.rs` and by the tests.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-n", NewNote, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-n", NewWhiteboard, Some(CONTEXT)),
        KeyBinding::new("secondary-w", CloseTab, Some(CONTEXT)),
        KeyBinding::new("secondary-g", OpenGraph, Some(CONTEXT)),
        KeyBinding::new("secondary-o", OpenQuickly, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-f", Search, Some(CONTEXT)),
        KeyBinding::new("f2", RenameFile, Some(CONTEXT)),
        KeyBinding::new("secondary-e", ToggleEditorMode, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-g", ToggleGraphMode, Some(CONTEXT)),
        KeyBinding::new("secondary-alt-right", NextTab, Some(CONTEXT)),
        KeyBinding::new("secondary-alt-left", PreviousTab, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-l", ToggleLinksPanel, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-t", ToggleTheme, Some(CONTEXT)),
        KeyBinding::new("secondary-[", GoBack, Some(CONTEXT)),
        KeyBinding::new("secondary-]", GoForward, Some(CONTEXT)),
        KeyBinding::new("secondary-q", Quit, Some(CONTEXT)),
        KeyBinding::new("secondary-1", Tab1, Some(CONTEXT)),
        KeyBinding::new("secondary-2", Tab2, Some(CONTEXT)),
        KeyBinding::new("secondary-3", Tab3, Some(CONTEXT)),
        KeyBinding::new("secondary-4", Tab4, Some(CONTEXT)),
        KeyBinding::new("secondary-5", Tab5, Some(CONTEXT)),
        KeyBinding::new("secondary-6", Tab6, Some(CONTEXT)),
        KeyBinding::new("secondary-7", Tab7, Some(CONTEXT)),
        KeyBinding::new("secondary-8", Tab8, Some(CONTEXT)),
        KeyBinding::new("secondary-9", Tab9, Some(CONTEXT)),
    ]);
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

/// The menu bar. Other systems keep the menus for their own windows; on macOS
/// the first menu is the application menu.
fn set_menus(cx: &App) {
    cx.set_menus(vec![
        Menu { name: "Olivin".into(), items: vec![MenuItem::action("Quit Olivin", Quit)] },
        Menu {
            name: "File".into(),
            items: vec![
                MenuItem::action("New Note", NewNote),
                MenuItem::action("New Whiteboard", NewWhiteboard),
                MenuItem::action("Open Quickly…", OpenQuickly),
                MenuItem::action("Search…", Search),
                MenuItem::separator(),
                MenuItem::action("Close Tab", CloseTab),
                MenuItem::action("Close Vault", CloseVault),
            ],
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Graph", OpenGraph),
                MenuItem::action("Vault or Note Graph", ToggleGraphMode),
                MenuItem::action("Links Panel", ToggleLinksPanel),
                MenuItem::action("Theme", ToggleTheme),
                MenuItem::action("Editing Mode", ToggleEditorMode),
                MenuItem::separator(),
                MenuItem::action("Back", GoBack),
                MenuItem::action("Forward", GoForward),
            ],
        },
    ]);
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
