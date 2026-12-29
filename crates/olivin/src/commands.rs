//! The app and editor commands, their titles and the keys they start with.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

use gpui::{Action, AsKeystroke, DummyKeyboardMapper, KeyBinding, KeyBindingContextPredicate, NoAction};
use olivin_editor::EditorCommand;

use crate::keys::{CONTEXT, EDITOR_CONTEXT};

pub struct Command {
    pub id: &'static str,
    pub title: &'static str,
    pub key: Option<&'static str>,
    pub action: fn() -> Box<dyn Action>,
}

impl From<&EditorCommand> for Command {
    fn from(command: &EditorCommand) -> Self {
        Self { id: command.id, title: command.title, key: command.key, action: command.action }
    }
}

macro_rules! commands {
    ($($action:ident, $id:literal, $title:literal, $key:expr;)* @toolbar $($tool:ident, $name:literal, $label:literal;)*) => {
        pub(crate) mod actions {
            gpui::actions!(olivin, [$($action,)* $($tool),*]);
        }

        static COMMANDS: &[Command] = &[$(Command {
            id: $id,
            title: $title,
            key: $key,
            action: || Box::new(actions::$action),
        },)* $(Command {
            id: concat!("toolbar:", $name), title: $label, key: None, action: || Box::new(actions::$tool),
        }),*];

        pub(crate) fn toolbar_actions(root: gpui::Div, cx: &mut gpui::Context<crate::workspace::Workspace>) -> gpui::Div {
            use gpui::InteractiveElement;
            root$(.on_action(cx.listener(|this, _: &actions::$tool, window, cx| this.toolbar_command($name, window, cx))))*
        }
    };
}

commands! {
    NewNote, "file:new-note", "New note", Some("secondary-n");
    NewWhiteboard, "file:new-whiteboard", "New whiteboard", Some("secondary-shift-n");
    ImportNotes, "file:import-notes", "Import notes…", None;
    DockNote, "view:dock-note", "Dock this note beside the document", None;
    AiAssistant, "ai:assistant", "AI writing assistant…", None;
    AiBoardCard, "ai:board-card", "Ask AI about this card", None;
    AiBoardWhole, "ai:board-whole", "Ask AI about this board", None;
    AssistantProperties, "assistant:properties", "Fill in the properties of the note", None;
    InlineCompletion, "workspace:inline-completion", "Ask for the words after the caret", Some("secondary-j");
    AiImprove, "ai:improve", "AI: Improve the selection", Some("secondary-shift-space");
    AiTest, "ai:test", "AI: Test the connection", None;
    CreateBase, "bases:create", "Bases: Create new base", None;
    InsertBase, "bases:insert", "Bases: Insert new base", None;
    AddBaseView, "bases:add-view", "Bases: Add view", None;
    CloseTab, "workspace:close", "Close tab", Some("secondary-w");
    CloseVault, "app:close-vault", "Close vault", None;
    NewWindow, "app:new-window", "New window", None;
    Minimize, "window:minimize", "Minimize", None;
    Zoom, "window:zoom", "Zoom", None;
    OpenGraph, "graph:open", "Open graph", Some("secondary-g");
    OpenTerminal, "terminal:open", "Terminal: Open", Some("secondary-shift-`");
    OpenWebViewer, "web-viewer:open", "Web viewer: Open", None;
    WebViewerBack, "web-viewer:back", "Web viewer: Go back", None;
    WebViewerForward, "web-viewer:forward", "Web viewer: Go forward", None;
    WebViewerReload, "web-viewer:reload", "Web viewer: Reload", None;
    WebViewerFocusAddress, "web-viewer:focus-address", "Web viewer: Focus address", None;
    WebViewerCopyAddress, "web-viewer:copy-address", "Web viewer: Copy address", None;
    WebViewerOpenInBrowser, "web-viewer:open-in-browser", "Web viewer: Open in default browser", None;
    WebViewerReader, "web-viewer:reader", "Web viewer: Reader view", None;
    WebViewerSavePage, "web-viewer:save-page", "Web viewer: Save page to vault", None;
    WebViewerSaveSelection, "web-viewer:save-selection", "Web viewer: Save selection to vault", None;
    WebViewerHistory, "web-viewer:history", "Web viewer: History", None;
    OpenQuickly, "switcher:open", "Open quick switcher", Some("secondary-o");
    Search, "global-search:open", "Search in all files", Some("secondary-shift-f");
    RenameFile, "file:rename", "Rename file", Some("f2");
    RenameTag, "tags:rename", "Tags: Rename tag", None;
    DeleteTag, "tags:delete", "Tags: Delete tag", None;
    ToggleEditorMode, "editor:toggle-source", "Toggle Live Preview and Source mode", Some("secondary-e");
    ToggleGraphMode, "graph:toggle-mode", "Toggle vault and note graph", Some("secondary-shift-g");
    ToggleLinksPanel, "app:toggle-links-panel", "Toggle links panel", Some("secondary-shift-l");
    ToggleTheme, "app:toggle-theme", "Toggle theme", Some("secondary-shift-t");
    FontSizeIncrease, "app:font-size-increase", "Increase font size", Some("secondary-=");
    FontSizeDecrease, "app:font-size-decrease", "Decrease font size", Some("secondary--");
    FontSizeReset, "app:font-size-reset", "Reset font size", Some("secondary-0");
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
    Quit, "app:quit", "Quit Olivine", Some("secondary-q");
    OpenPalette, "command-palette:open", "Command palette", Some("secondary-p");
    ChangeTheme, "app:change-theme", "Change theme…", None;
    OpenSettings, "app:open-settings", "Open settings", Some("secondary-,");
    About, "app:about", "About Olivine", None;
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
    GitToggle, "git:toggle", "Toggle Git", None;
    GitOpenSettings, "git:open-settings", "Git settings", None;
    GitSync, "git:sync", "Git: Commit and sync", None;
    GitCommit, "git:commit", "Git: Commit all", None;
    GitPull, "git:pull", "Git: Pull", None;
    GitPush, "git:push", "Git: Push", None;
    GitInit, "git:init", "Git: Initialize repository", None;
    GitShowChanges, "git:show-changes", "Git: Show changes", None;
    AgentOpen, "agent:open", "Agent: Open", None;
    AgentNew, "agent:new", "Agent: New conversation", None;
    AgentOpenTab, "agent:open-tab", "Agent: Open conversation in a tab", None;
    AgentAskSelection, "agent:ask-selection", "Agent: Ask about the selection", None;
    AgentStop, "agent:stop", "Agent: Stop", None;
    NewWidget, "widget:new", "Widgets: New widget", None;
    ShowWidgets, "widget:show", "Widgets: Show widgets", None;
    ShowAlerts, "widget:alerts", "Widgets: Show alerts", None;
    ShowBookmarks, "bookmarks:open", "Show bookmarks", None;
    BookmarkCurrentView, "bookmarks:bookmark-current-view", "Bookmark the active tab", None;
    BookmarkCurrentSearch, "bookmarks:bookmark-current-search", "Bookmark the current search", None;
    RandomNote, "app:random-note", "Open random note", None;
    NewUniqueNote, "app:new-unique-note", "Create new unique note", None;
    MergeNote, "composer:merge", "Merge current file with another file…", None;
    ExtractSelection, "composer:extract-selection", "Extract current selection…", None;
    ExtractHeading, "composer:extract-heading", "Extract this heading…", None;
    SplitRight, "workspace:split-right", "Split right", None;
    MoveTabRight, "workspace:move-tab-right", "Move tab to the group on the right", None;
    MoveTabLeft, "workspace:move-tab-left", "Move tab to the group on the left", None;
    FocusGroupRight, "workspace:focus-group-right", "Focus the group on the right", None;
    FocusGroupLeft, "workspace:focus-group-left", "Focus the group on the left", None;
    ExportNotePdf, "file:export-pdf", "Export to PDF", None;
    StartPresentation, "slides:start", "Start presentation", None;
    ManageLayouts, "workspaces:manage", "Manage layouts", None;
    ResetPanels, "app:reset-panels", "Reset panel layout", None;
    SplitDown, "workspace:split-down", "Split down", None;
    FocusGroupBelow, "workspace:focus-group-below", "Focus the group below", None;
    FocusGroupAbove, "workspace:focus-group-above", "Focus the group above", None;
    MoveTabDown, "workspace:move-tab-down", "Move tab to the group below", None;
    MoveTabUp, "workspace:move-tab-up", "Move tab to the group above", None;
    TogglePin, "workspace:toggle-pin", "Toggle pin of the tab", None;
    StackedTabs, "workspace:stacked-tabs", "Toggle stacked tabs", None;
    CloseOthers, "workspace:close-others", "Close other tabs", None;
    CloseToRight, "workspace:close-right", "Close tabs to the right", None;
    CloseAll, "workspace:close-all", "Close all tabs", None;
    ReopenTab, "workspace:reopen-tab", "Reopen closed tab", None;
    NewTab, "workspace:new-tab", "New tab", Some("secondary-t");
    DetachTab, "workspace:detach-tab", "Move tab to its own window", None;
    DropHtmlSelection, "workspace:drop-html-selection", "Drop formatted selection into note", None;
    BookmarkHeading, "bookmarks:bookmark-heading", "Bookmark heading under cursor", None;
    BookmarkBlock, "bookmarks:bookmark-block", "Bookmark block under cursor", None;
    CopyPath, "file:copy-path", "Copy path", None;
    CopyFullPath, "file:copy-full-path", "Copy full path", None;
    RevealInNavigation, "file:reveal-in-navigation", "Reveal file in navigation", None;
    ShowInSystem, "file:show-in-system", "Show in system explorer", None;
    OpenDefaultApp, "file:open-default-app", "Open in default app", None;
    DeleteFile, "file:delete", "Delete current file", None;
    Duplicate, "file:duplicate", "Make a copy of the current file", None;
    MoveFile, "file:move", "Move current file to another folder", None;
    JumpToGroup, "canvas:jump-to-group", "Jump to group", None;
    CanvasSelect, "canvas:tool-select", "Canvas: Select tool", None;
    CanvasConnector, "canvas:tool-connector", "Canvas: Connect", None;
    CanvasShape, "canvas:tool-shape", "Canvas: Shape", None;
    CanvasMindMap, "canvas:tool-mind-map", "Canvas: Mind map", None;
    CanvasPen, "canvas:tool-pen", "Canvas: Pen", None;
    CanvasHighlighter, "canvas:tool-highlighter", "Canvas: Highlighter", None;
    CanvasEraser, "canvas:tool-eraser", "Canvas: Eraser", None;
    @toolbar
    ToggleToolbar, "toggle", "Toggle editing toolbar";
    ToggleTop, "top", "Toggle top toolbar";
    ToggleFollowing, "following", "Toggle following toolbar";
    ToggleFixed, "fixed", "Toggle fixed toolbar";
    FocusNote, "note", "Toggle note focus";
    FocusWorkspace, "workspace", "Toggle workspace focus";
    ToolbarUndo, "undo", "Undo";
    ToolbarRedo, "redo", "Redo";
    ToolbarCut, "cut", "Cut";
    ToolbarCopy, "copy", "Copy";
    ToolbarPaste, "paste", "Paste plain text";
    AttachFile, "attach", "Attach file";
    CalloutDialog, "callout", "Insert callout…";
    LinkDialog, "link", "Insert or edit link…";
    PaintFont, "font", "Font colour";
    PaintBackground, "background", "Background colour";
    CopyPlain, "plain", "Copy plain text";
    SmartSymbols, "symbols", "Convert punctuation";
    InsertBlanks, "blanks", "Insert blank lines";
    RemoveBlanks, "remove-blanks", "Remove blank lines";
    SplitLines, "split", "Split lines";
    MergeLines, "merge", "Merge lines…";
    DedupeLines, "dedupe", "Deduplicate lines";
    WrapLines, "wrap", "Wrap lines…";
    NumberLines, "number", "Number lines…";
    TrimLines, "trim", "Trim lines";
    CompressSpaces, "compress", "Compress spaces";
    RemoveWhitespace, "whitespace", "Remove whitespace";
    ListToTable, "to-table", "List to table";
    TableToList, "to-list", "Table to list";
    ExtractBetween, "extract", "Extract between…";
}

pub fn all() -> &'static [Command] {
    static ALL: LazyLock<Vec<Command>> = LazyLock::new(|| {
        let mut ids = BTreeSet::new();
        app_commands()
            .map(|command| Command { ..*command })
            .chain(olivin_editor::commands().iter().map(Command::from))
            .filter(|command| ids.insert(command.id))
            .collect()
    });
    &ALL
}

/// The commands of the app: the table above, then those of the feature files (Kanban, tasks, PDF).
fn app_commands() -> impl Iterator<Item = &'static Command> {
    COMMANDS
        .iter()
        .chain(crate::workspace::kanban_tab::COMMANDS)
        .chain(crate::workspace::task_tab::COMMANDS)
        .chain(crate::workspace::pdf_tab::COMMANDS)
        .chain(crate::workspace::drawn::COMMANDS)
        .chain(crate::workspace::time_lapse::COMMANDS)
        .chain(crate::workspace::recorder::COMMANDS)
        .chain(crate::workspace::spelling::COMMANDS)
        .chain(crate::workspace::git::commands::COMMANDS)
}

fn editor_commands() -> impl Iterator<Item = &'static Command> {
    all().iter().skip(app_commands().count())
}

pub(crate) fn is_note_command(id: &str) -> bool {
    id.starts_with("editor:")
}

pub fn find(id: &str) -> Option<&'static Command> {
    all().iter().find(|command| command.id == id)
}

/// The hotkeys of the settings file: a command id and its key, `None` for a key taken away.
pub(crate) type Hotkeys = BTreeMap<String, Option<String>>;

/// The key that runs `command`: the file's, unless it is no key, else the default.
pub(crate) fn key_of(command: &Command, hotkeys: &Hotkeys) -> Option<String> {
    match hotkeys.get(command.id) {
        Some(Some(key)) if is_key(key) => Some(key.clone()),
        Some(None) => None,
        _ => command.key.map(str::to_string),
    }
}

fn app_context(command: &Command) -> &'static str {
    match command.id {
        "app:font-size-increase" | "app:font-size-decrease" | "app:font-size-reset" => {
            "Workspace || (Settings && !Capturing)"
        }
        _ => CONTEXT,
    }
}

/// The bindings owned by the app. The editor registers its own defaults.
pub fn bindings(hotkeys: &BTreeMap<String, Option<String>>) -> Vec<KeyBinding> {
    app_commands()
        .filter_map(|command| binding(&key_of(command, hotkeys)?, (command.action)(), app_context(command)))
        .collect()
}

/// Replace configured actions, preserving the original order of all other GPUI bindings.
pub(crate) fn overrides(defaults: &[KeyBinding], old: &Hotkeys, new: &Hotkeys) -> Option<Vec<KeyBinding>> {
    if all().iter().all(|command| key_of(command, old) == key_of(command, new)) {
        return None;
    }
    let commands = app_commands()
        .map(|command| (command, app_context(command)))
        .chain(editor_commands().map(|command| (command, EDITOR_CONTEXT)));
    let mut changed = Vec::new();
    let mut replacements = Vec::new();
    for (command, context) in commands {
        let key = key_of(command, new);
        if key.as_deref() == command.key {
            continue;
        }
        changed.push(((command.action)(), KeyBindingContextPredicate::parse(context).ok()?));
        replacements.extend(key.and_then(|key| binding(&key, (command.action)(), context)));
    }
    let retained = defaults.iter().filter(|binding| {
        !changed.iter().any(|(action, context)| {
            action.partial_eq(binding.action()) && binding.predicate().is_some_and(|predicate| *predicate == *context)
        })
    });
    Some(retained.cloned().chain(replacements).collect())
}

/// Whether `key` is written the way the settings file writes keys, and gpui can bind it.
pub(crate) fn is_key(key: &str) -> bool {
    binding(key, Box::new(NoAction), CONTEXT).is_some()
}

fn binding(key: &str, action: Box<dyn Action>, context: &str) -> Option<KeyBinding> {
    let context = KeyBindingContextPredicate::parse(context).ok()?.into();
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
