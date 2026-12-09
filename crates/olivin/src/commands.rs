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
    OpenSettings, "app:open-settings", "Open settings", Some("secondary-,");
    ToggleMentions, "editor:toggle-mentions", "Toggle linked mentions in the note", None;
    CopyBlockLink, "editor:copy-block-link", "Copy link to block", None;
    CopyBlockEmbed, "editor:copy-block-embed", "Copy embed of block", None;
    DailyToday, "daily:open-today", "Open today's daily note", None;
    DailyPrevious, "daily:open-previous", "Open previous daily note", None;
    DailyNext, "daily:open-next", "Open next daily note", None;
    InsertTemplate, "editor:insert-template", "Insert template", None;
    InsertDate, "editor:insert-date", "Insert current date", None;
    InsertTime, "editor:insert-time", "Insert current time", None;
    OpenFileRecovery, "app:file-recovery", "Open file recovery", None;
}

pub fn all() -> &'static [Command] {
    COMMANDS
}

pub fn find(id: &str) -> Option<&'static Command> {
    all().iter().find(|command| command.id == id)
}

/// The hotkeys of the settings file: a command id and its key, `None` for a key taken away.
pub(crate) type Hotkeys = BTreeMap<String, Option<String>>;

/// The key that runs `command`: the file's, unless it is no key, else the default.
pub(crate) fn key_of(command: &Command, hotkeys: &Hotkeys) -> Option<String> {
    match hotkeys.get(command.id) {
        Some(Some(key)) if binding(key, Box::new(NoAction)).is_some() => Some(key.clone()),
        Some(None) => None,
        _ => command.key.map(str::to_string),
    }
}

/// The effective workspace binding of each command, with absent or invalid overrides using the default.
pub fn bindings(hotkeys: &BTreeMap<String, Option<String>>) -> Vec<KeyBinding> {
    all().iter().filter_map(|command| binding(&key_of(command, hotkeys)?, (command.action)())).collect()
}

/// What to add to the bindings of `old` to get those of `new`. Clear the old keys of the commands that
/// changed before assigning any new ones, so keys can be swapped; a command that shared a cleared key is bound again.
pub(crate) fn overrides(old: &Hotkeys, new: &Hotkeys) -> Vec<KeyBinding> {
    let keys: Vec<_> = all().iter().map(|command| (command, key_of(command, old), key_of(command, new))).collect();
    let cleared: Vec<&String> =
        keys.iter().filter(|(_, old, new)| old != new).filter_map(|(_, old, _)| old.as_ref()).collect();
    let mut bindings: Vec<KeyBinding> = cleared.iter().filter_map(|key| binding(key, Box::new(NoAction))).collect();
    for (command, old, new) in &keys {
        let Some(key) = new else { continue };
        if old != new || cleared.contains(&key) {
            bindings.extend(binding(key, (command.action)()));
        }
    }
    bindings
}

/// Whether `key` is written the way the settings file writes keys, and gpui can bind it.
pub(crate) fn is_key(key: &str) -> bool {
    binding(key, Box::new(NoAction)).is_some()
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
