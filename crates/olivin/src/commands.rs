//! The workspace commands, their titles and the keys they start with.

use std::collections::BTreeMap;

use gpui::{Action, AsKeystroke, DummyKeyboardMapper, KeyBinding, KeyBindingContextPredicate, NoAction};

use crate::keys::CONTEXT;

pub struct Command {
    pub id: &'static str,
    pub title: &'static str,
    pub key: Option<&'static str>,
    pub action: fn() -> Box<dyn Action>,
}

macro_rules! commands {
    ($($action:ident, $id:literal, $title:literal, $key:expr;)*) => {
        pub(crate) mod actions {
            gpui::actions!(olivin, [$($action),*]);
        }

        static COMMANDS: &[Command] = &[$(Command {
            id: $id,
            title: $title,
            key: $key,
            action: || Box::new(actions::$action),
        }),*];
    };
}

commands! {
    NewNote, "file:new-note", "New note", Some("secondary-n");
    NewWhiteboard, "file:new-whiteboard", "New whiteboard", Some("secondary-shift-n");
    CloseTab, "workspace:close", "Close tab", Some("secondary-w");
    CloseVault, "app:close-vault", "Close vault", None;
    OpenGraph, "graph:open", "Open graph", Some("secondary-g");
    OpenQuickly, "switcher:open", "Open quick switcher", Some("secondary-o");
    Search, "global-search:open", "Search in all files", Some("secondary-shift-f");
    RenameFile, "file:rename", "Rename file", Some("f2");
    ToggleEditorMode, "editor:toggle-source", "Toggle Live Preview and Source mode", Some("secondary-e");
    ToggleGraphMode, "graph:toggle-mode", "Toggle vault and note graph", Some("secondary-shift-g");
    ToggleLinksPanel, "app:toggle-links-panel", "Toggle links panel", Some("secondary-shift-l");
    ToggleTheme, "app:toggle-theme", "Toggle theme", Some("secondary-shift-t");
    GoBack, "app:go-back", "Go back", Some("secondary-[");
    GoForward, "app:go-forward", "Go forward", Some("secondary-]");
    NextTab, "workspace:next-tab", "Next tab", Some("secondary-alt-right");
    PreviousTab, "workspace:previous-tab", "Previous tab", Some("secondary-alt-left");
    Tab1, "workspace:goto-tab-1", "Go to tab 1", Some("secondary-1");
    Tab2, "workspace:goto-tab-2", "Go to tab 2", Some("secondary-2");
    Tab3, "workspace:goto-tab-3", "Go to tab 3", Some("secondary-3");
    Tab4, "workspace:goto-tab-4", "Go to tab 4", Some("secondary-4");
    Tab5, "workspace:goto-tab-5", "Go to tab 5", Some("secondary-5");
    Tab6, "workspace:goto-tab-6", "Go to tab 6", Some("secondary-6");
    Tab7, "workspace:goto-tab-7", "Go to tab 7", Some("secondary-7");
    Tab8, "workspace:goto-tab-8", "Go to tab 8", Some("secondary-8");
    Tab9, "workspace:goto-tab-9", "Go to tab 9", Some("secondary-9");
    Quit, "app:quit", "Quit Olivin", Some("secondary-q");
    OpenPalette, "command-palette:open", "Command palette", Some("secondary-p");
    DailyToday, "daily:open-today", "Open today's daily note", None;
    DailyPrevious, "daily:open-previous", "Open previous daily note", None;
    DailyNext, "daily:open-next", "Open next daily note", None;
    InsertTemplate, "editor:insert-template", "Insert template", None;
    InsertDate, "editor:insert-date", "Insert current date", None;
    InsertTime, "editor:insert-time", "Insert current time", None;
}

pub fn all() -> &'static [Command] {
    COMMANDS
}

pub fn find(id: &str) -> Option<&'static Command> {
    all().iter().find(|command| command.id == id)
}

/// The effective workspace binding of each command, with absent or invalid overrides using the default.
pub fn bindings(hotkeys: &BTreeMap<String, Option<String>>) -> Vec<KeyBinding> {
    all()
        .iter()
        .filter_map(|command| {
            override_binding(command, hotkeys).unwrap_or_else(|| binding(command.key?, (command.action)()))
        })
        .collect()
}

/// What to add to the existing defaults at startup. Clear old keys before assigning any new ones, so keys can be swapped.
pub(crate) fn overrides(hotkeys: &BTreeMap<String, Option<String>>) -> Vec<KeyBinding> {
    let mut clear = Vec::new();
    let mut replacements = Vec::new();
    for command in all() {
        if let Some(replacement) = override_binding(command, hotkeys) {
            clear.extend(command.key.and_then(|key| binding(key, Box::new(NoAction))));
            replacements.extend(replacement);
        }
    }
    clear.extend(replacements);
    clear
}

/// `Some(None)` explicitly disables a key; `None` leaves it alone.
fn override_binding(command: &Command, hotkeys: &BTreeMap<String, Option<String>>) -> Option<Option<KeyBinding>> {
    match hotkeys.get(command.id)? {
        Some(key) => binding(key, (command.action)()).map(Some),
        None => Some(None),
    }
}

fn binding(key: &str, action: Box<dyn Action>) -> Option<KeyBinding> {
    let context = KeyBindingContextPredicate::parse(CONTEXT).ok()?.into();
    let binding = KeyBinding::load(key, action, Some(context), false, None, &DummyKeyboardMapper).ok()?;
    let strokes = binding.keystrokes();
    (!strokes.is_empty() && strokes.iter().all(|stroke| known_key(&stroke.as_keystroke().key))).then_some(binding)
}

fn known_key(key: &str) -> bool {
    // GPUI accepts arbitrary names, including each word of "not a key" as a chord.
    // shortcut: standard keys only, extend this list if the app needs platform-specific keys.
    key.chars().count() == 1
        || matches!(
            key,
            "space"
                | "enter"
                | "escape"
                | "tab"
                | "backspace"
                | "delete"
                | "insert"
                | "home"
                | "end"
                | "pageup"
                | "pagedown"
                | "up"
                | "down"
                | "left"
                | "right"
                | "menu"
                | "shift"
                | "control"
                | "alt"
                | "platform"
                | "function"
                | "back"
                | "forward"
        )
        || key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=35).contains(&n))
}
