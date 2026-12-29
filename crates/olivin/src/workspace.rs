//! An open vault on screen: header, ribbon, sidebar, document and links.
//! Contract: `docs/contracts.md`.
//!
//! The decisions that need no window (what the tab list does, what a node id or
//! a link means, when a save is due) are plain functions at the bottom of this
//! file, tested below them. The view only wires them to gpui.

#[path = "about.rs"]
mod about;
#[path = "agent_api.rs"]
mod agent_api;
#[path = "agent_api_methods.rs"]
mod agent_api_methods;
#[cfg(test)]
#[path = "agent_api_tests.rs"]
mod agent_api_tests;
#[path = "agent_ask.rs"]
mod agent_ask;
#[path = "agent_window.rs"]
mod agent_window;
#[cfg(test)]
#[path = "agent_window_tests.rs"]
mod agent_window_tests;
#[path = "attachments.rs"]
mod attachments;
#[path = "base_config.rs"]
mod base_config;
#[path = "base_embed.rs"]
mod base_embed;
#[path = "base_events.rs"]
mod base_events;
#[path = "base_filters.rs"]
mod base_filters;
#[path = "base_menus.rs"]
mod base_menus;
#[path = "base_properties.rs"]
mod base_properties;
#[path = "base_records.rs"]
mod base_records;
#[path = "base_tab.rs"]
mod base_tab;
#[path = "base_toolbar.rs"]
mod base_toolbar;
#[path = "board_cards.rs"]
mod board_cards;
#[path = "board_menu.rs"]
pub(crate) mod board_menu;
#[path = "board_picker.rs"]
pub(crate) mod board_picker;
#[path = "bookmarks.rs"]
mod bookmarks;
#[cfg(test)]
#[path = "chrome_switch_tests.rs"]
mod chrome_switch_tests;
#[path = "composer.rs"]
mod composer;
#[path = "counts.rs"]
mod counts;
#[path = "daily.rs"]
mod daily;
#[path = "dock_note.rs"]
mod dock_note;
#[path = "drawn.rs"]
pub(crate) mod drawn;
#[path = "empty_tab.rs"]
mod empty_tab;
#[path = "epub_tab.rs"]
mod epub_tab;
#[path = "file_view.rs"]
pub(crate) mod file_view;
#[path = "git.rs"]
pub(crate) mod git;
#[cfg(test)]
#[path = "git_tests.rs"]
mod git_tests;
#[path = "graph_menu.rs"]
pub(crate) mod graph_menu;
#[path = "groups.rs"]
mod groups;
#[path = "import_notes.rs"]
mod import_notes;
#[path = "inline_title.rs"]
pub(crate) mod inline_title;
#[path = "kanban_hooks.rs"]
mod kanban_hooks;
#[path = "kanban_tab.rs"]
pub(crate) mod kanban_tab;
#[path = "layouts.rs"]
mod layouts;
#[path = "note_export.rs"]
mod note_export;
#[path = "note_menu.rs"]
pub(crate) mod note_menu;
#[path = "pdf_hooks.rs"]
mod pdf_hooks;
#[path = "pdf_tab.rs"]
pub(crate) mod pdf_tab;
#[path = "pins.rs"]
mod pins;
#[path = "preview.rs"]
pub(crate) mod preview;
#[path = "property_kind.rs"]
pub(crate) mod property_kind;
#[path = "property_rename.rs"]
mod property_rename;
#[path = "recorder.rs"]
pub(crate) mod recorder;
#[path = "same_note.rs"]
mod same_note;
#[path = "slides.rs"]
pub(crate) mod slides;
#[path = "spelling.rs"]
pub(crate) mod spelling;
#[path = "tag_rename.rs"]
mod tag_rename;
#[path = "task_state.rs"]
mod task_state;
#[path = "task_tab.rs"]
pub(crate) mod task_tab;
#[path = "terminal_restore.rs"]
mod terminal_restore;
#[cfg(test)]
#[path = "terminal_restore_tests.rs"]
mod terminal_restore_tests;
#[path = "terminal_tab.rs"]
mod terminal_tab;
#[cfg(test)]
#[path = "terminal_tab_tests.rs"]
mod terminal_tab_tests;
#[path = "time_lapse.rs"]
pub(crate) mod time_lapse;
#[path = "toolbar/mod.rs"]
pub(crate) mod toolbar;
#[path = "unique.rs"]
mod unique;
#[path = "unlinked.rs"]
mod unlinked;
#[path = "video_embed.rs"]
mod video_embed;
#[path = "vim_host.rs"]
mod vim_host;
#[path = "wav_controls.rs"]
pub(crate) mod wav_controls;
#[cfg(test)]
#[path = "wav_controls_tests.rs"]
mod wav_controls_tests;
#[path = "wav_embed.rs"]
mod wav_embed;
#[path = "web_downloads.rs"]
mod web_downloads;
#[path = "web_history_view.rs"]
mod web_history_view;
#[path = "web_pictures.rs"]
pub(crate) mod web_pictures;
#[path = "web_save.rs"]
pub(crate) mod web_save;
#[path = "web_tab.rs"]
mod web_tab;
#[cfg(test)]
#[path = "web_tab_tests.rs"]
mod web_tab_tests;
#[path = "web_viewer.rs"]
mod web_viewer;
#[path = "whiteboard_files.rs"]
mod whiteboard_files;
#[path = "widget_agent.rs"]
mod widget_agent;
#[path = "widget_alerts.rs"]
mod widget_alerts;
#[path = "widget_api.rs"]
mod widget_api;
#[path = "widget_background.rs"]
mod widget_background;
#[path = "widget_embed.rs"]
mod widget_embed;
#[path = "widget_net.rs"]
mod widget_net;
#[path = "widget_tab.rs"]
mod widget_tab;
#[path = "widgets.rs"]
mod widgets;
#[path = "widgets_panel.rs"]
mod widgets_panel;

use std::borrow::Borrow;
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, SharedString, Stateful,
    Subscription, Window, div, prelude::*, px,
};
use olivin_canvas::{CanvasDoc, NodeType, Shape};
use olivin_core::{FileKind, GraphData, Link, VaultPath};
use olivin_editor::{Editor, EditorEvent, EditorOptions, Mode, SuggestKind, VimMode};
use olivin_graph_view::{GraphView, GraphViewEvent, NodeGroup};
use olivin_index::{GraphOptions, LinkFormat, LinkIndex, LinkStyle, NewLink, Query, Stop};
use olivin_terminal_view::TerminalView;
use olivin_ui::{self, Theme, theme};
use olivin_ui::{
    FONT_UI_SMALL, FONT_UI_SMALLER, Hue, IconName, RADIUS_M, RADIUS_S, ThemeMode, theme_catalog, theme_mode,
};
use olivin_vault::{Trash, VaultError, VaultEvent};
use olivin_whiteboard::{Tool, WhiteboardEvent, WhiteboardView};

use crate::Change;
use crate::Session;
use crate::footnotes::{self, Footnotes, FootnotesEvent};
use crate::graph_bar::{GraphBar, GraphBarEvent, GraphMode};
use crate::graph_groups::{self, GraphFile, GraphGroup, GraphSettings};
use crate::history::History;
use crate::keys;
use crate::links::{LinksPanel, LinksPanelEvent};
use crate::live::{self, DiskChange, LiveVault};
use crate::named;
use crate::outline::{Outline, OutlineEvent};
use crate::palette::{self, Palette, PaletteEvent};
use crate::properties::{PropertiesEvent, PropertiesPanel};
use crate::properties_all::AllPropertiesEvent;
use crate::search_panel::{SearchPanel, SearchPanelEvent, SearchPreferences};
use crate::settings;
use crate::settings_view::{AgentsInitial, FieldId, Initial, Section, SettingsEvent, SettingsView};
use crate::sidebar::{Sidebar, SidebarEvent};
use crate::switcher::{Switcher, SwitcherEvent};
use crate::tags::{TagsEvent, TagsPanel};
use crate::theme_picker::{self, ThemePicker, ThemePickerEvent};
use crate::title_bar::{CAPTION_GAP, CAPTION_WIDTH, TitleBar};
use crate::{CHROME_BUTTON_SIZE, chrome_icon_button};
use file_view::FileView;
use groups::{Direction, GroupId, Groups};
use pins::Many;

#[path = "close_question.rs"]
mod close_question;
mod conflict;
#[cfg(test)]
mod conflict_tests;
#[path = "detached.rs"]
mod detached;
#[cfg(test)]
#[path = "detached_tests.rs"]
mod detached_tests;
#[path = "file_actions.rs"]
pub(crate) mod file_actions;
#[path = "folds.rs"]
mod folds;
#[path = "html_drop.rs"]
mod html_drop;
mod notifications;
#[cfg(test)]
mod notifications_tests;
#[path = "panels.rs"]
mod panels;
mod passages;
#[cfg(test)]
mod passages_tests;
#[path = "recovery.rs"]
pub(crate) mod recovery;
#[cfg(test)]
#[path = "several_windows_tests.rs"]
mod several_windows_tests;
#[path = "tab_drag.rs"]
mod tab_drag;
use panels::{Docks, PanelKind, Side};

/// The height of the window header that holds the tabs.
pub(crate) const HEADER_HEIGHT: f32 = 40.;
/// The width of the ribbon of icons at the far left.
const RIBBON_WIDTH: f32 = 44.;
/// The height of the line above the document that holds the breadcrumb.
pub(crate) const VIEW_HEADER_HEIGHT: f32 = 36.;
/// How far a floating box keeps from the edge of the document.
pub(crate) const FLOAT_GAP: f32 = 8.;
/// The width of a splitter: the border line between a panel and the document,
/// with 4 on each side of it that also take the pointer.
const SPLITTER_WIDTH: f32 = 9.;
/// The least width the document keeps while a panel is dragged wider.
const DOCUMENT_MIN_WIDTH: f32 = 40.;
/// How long after the last change a tab is written to disk.
const AUTOSAVE: Duration = Duration::from_secs(1);
/// How long after the last change the outline of the note is worked out again.
const OUTLINE_DELAY: Duration = Duration::from_millis(300);
/// How long the properties tab waits for the next key before it reads the note again.
const PROPERTIES_DELAY: Duration = Duration::from_millis(200);
/// How long the graph waits after the last key in "Search files" before it is rebuilt.
const GRAPH_SEARCH_DELAY: Duration = Duration::from_millis(200);
/// How far from the top of the window a modal sits.
const MODAL_TOP: f32 = 96.;
/// How many commands are promoted after being run from the palette.
const RECENT_COMMANDS: usize = 5;

/// What the workspace tells the rest of the app.
pub enum WorkspaceEvent {
    /// The user wants to leave this vault.
    CloseVault,
    /// The user wants the vault read again from its files.
    ReloadVault,
    /// The user chose to close the window (or, with `quit`, to quit) though text is not saved.
    CloseWithoutSaving { quit: bool },
}

impl EventEmitter<WorkspaceEvent> for Workspace {}

/// What a tab shows, without the view behind it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Target {
    /// A file in the vault, as a note or a whiteboard tab.
    File(VaultPath),
    /// The vault's graph.
    Graph,
    /// A web page, without a file in the vault.
    Web(String),
    Terminal(u32),
    /// A conversation in this vault's local agent history.
    Agent(String),
    /// A task view (`task_tab.rs`).
    Tasks(task_tab::Kind),
    /// A Git difference or file version, read from the repository when shown.
    Git(git::tab::GitTarget),
    Panel(PanelKind),
    /// A new tab that shows no file (`empty_tab.rs`).
    Empty,
}

impl Target {
    /// The file this target shows, if any.
    fn path(&self) -> Option<&VaultPath> {
        match self {
            Self::File(path) => Some(path),
            Self::Graph
            | Self::Web(_)
            | Self::Terminal(_)
            | Self::Agent(_)
            | Self::Tasks(_)
            | Self::Git(_)
            | Self::Panel(_)
            | Self::Empty => None,
        }
    }

    /// Whether a layout keeps this tab: `Layout::encode` leaves the others out.
    fn saved(&self) -> bool {
        match self {
            Self::File(_) | Self::Graph | Self::Web(_) | Self::Panel(_) | Self::Git(_) | Self::Agent(_) => true,
            Self::Terminal(_) => terminal_restore::saves_tabs(),
            Self::Tasks(_) | Self::Empty => false,
        }
    }
}

/// Where to put a file that has no tab yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FileOpen {
    Focused,
    Right,
    Background,
}

/// The view a tab keeps alive while other tabs are shown.
enum TabKind {
    Parked,
    Note(Entity<Editor>),
    Canvas(Entity<WhiteboardView>),
    Base(Box<base_tab::BaseTab>),
    Graph(Entity<GraphView>),
    Web(web_tab::WebTab),
    Terminal(Entity<TerminalView>),
    Agent(Entity<olivin_agent_view::AgentView>),
    /// A note shown as a Kanban board (`kanban_tab.rs`).
    Kanban(Entity<olivin_kanban_view::KanbanView>),
    Tasks(task_tab::TaskTab),
    Git(Box<git::tab::GitTab>),
    Panel(PanelKind),
    Empty,
    File(Entity<FileView>),
    Widget(widget_tab::WidgetTab),
}

struct Tab {
    group: GroupId,
    target: Target,
    kind: TabKind,
    save: SaveState,
    /// Stands in front of the tabs of its group that are not pinned (`pins.rs`).
    pinned: bool,
    detached: Option<usize>,
    handled_changes: usize,
    linked_scroll: bool,
    /// The texts read for a whiteboard's file cards, so a file is read once.
    file_texts: HashMap<String, String>,
    file_images: whiteboard_files::Images,
    note_bases: base_embed::NoteBases,
    note_widgets: widget_embed::NoteWidgets,
    inline_title: Option<inline_title::InlineTitle>,
    terminal_title: Option<String>,
    /// The hidden editor that holds a board's text, for undo and the indent of the file (`kanban_hooks.rs`).
    kanban_source: Option<Entity<Editor>>,
}

impl Borrow<Target> for Tab {
    fn borrow(&self) -> &Target {
        &self.target
    }
}

impl Tab {
    fn new(group: GroupId, target: Target) -> Self {
        Self {
            group,
            target,
            kind: TabKind::Parked,
            save: SaveState::default(),
            pinned: false,
            handled_changes: 0,
            linked_scroll: false,
            file_texts: HashMap::new(),
            file_images: whiteboard_files::Images::default(),
            note_bases: base_embed::NoteBases::default(),
            note_widgets: widget_embed::NoteWidgets::default(),
            inline_title: None,
            terminal_title: None,
            kanban_source: None,
            detached: None,
        }
    }

    fn parked(&self) -> bool {
        matches!(self.kind, TabKind::Parked)
    }

    fn path(&self) -> Option<&VaultPath> {
        self.target.path()
    }

    /// The label shown in the tab strip and when dragging the tab.
    fn title(&self) -> String {
        if let TabKind::Web(web) = &self.kind
            && let Some(title) = web.title()
        {
            return title.to_owned();
        }
        self.terminal_title.clone().unwrap_or_else(|| title(&self.target))
    }

    /// The text this tab holds, if it can be written.
    fn document(&self, cx: &App) -> Option<Result<String, String>> {
        match &self.kind {
            TabKind::Note(view) => Some(Ok(view.read(cx).text().to_string())),
            TabKind::Canvas(view) => Some(view.read(cx).written(cx).to_json().map_err(|error| error.to_string())),
            TabKind::Base(base) => base.yaml().map(Ok),
            TabKind::Kanban(view) => Some(Ok(match &self.kanban_source {
                Some(source) => source.read(cx).text().to_string(),
                None => kanban_tab::text(view, cx),
            })),
            TabKind::Graph(_)
            | TabKind::Tasks(_)
            | TabKind::Git(_)
            | TabKind::Web(_)
            | TabKind::Terminal(_)
            | TabKind::Agent(_)
            | TabKind::Panel(_)
            | TabKind::Empty
            | TabKind::File(_)
            | TabKind::Widget(_)
            | TabKind::Parked => None,
        }
    }
}

/// Unsaved edits, and the token a pending save is matched against.
#[derive(Clone, Debug, Default)]
struct SaveState {
    /// Exact disk text, shared by every writable tab on this file.
    base: Option<Rc<str>>,
    drawings: whiteboard_files::Drawings,
    dirty: bool,
    /// Dirty only because the file went away: the user changed nothing, so a file that comes back wins.
    gone: bool,
    /// Bumped by every change and every save, so a timer can tell it was overtaken.
    generation: u64,
    /// Bumped by every change of the text, not by a save: what the counts were made for.
    edits: u64,
}

enum TabWrite {
    Unchanged,
    Written,
    Protected,
    /// Both the note and its file changed, and the two merged without a clash: the file holds both.
    Merged(String),
    /// Both changed in the same lines: the note's text is on disk and the file's version is kept.
    Conflicted(conflict::Version),
}

impl SaveState {
    /// An edit: the tab is dirty, and returns the token a save must carry.
    fn changed(&mut self) -> u64 {
        self.dirty = true;
        self.gone = false;
        self.edits += 1;
        self.generation += 1;
        self.generation
    }

    /// The result of a save: a success clears the mark, a failure keeps it.
    fn saved(&mut self, ok: bool) {
        if ok {
            self.dirty = false;
            self.gone = false;
        }
        self.generation += 1;
    }

    /// The file went away. The tab is dirty, so that its text is not lost.
    fn lost(&mut self) {
        let gone = !self.dirty || self.gone;
        self.changed();
        self.gone = gone;
    }

    /// Whether a save that started with `generation` is still the one to do.
    fn due(&self, generation: u64) -> bool {
        self.dirty && self.generation == generation
    }
}

/// A splitter between a panel and the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Splitter {
    Sidebar,
    Links,
    Group(GroupId),
    GroupRow(GroupId),
    Nested(usize, bool),
    DockRow(Side, usize),
}

/// A splitter being dragged: where the pointer and the panel started.
#[derive(Clone, Copy, Debug)]
struct SplitterDrag {
    panel: Splitter,
    start_x: f32,
    start_width: f32,
}

/// An open vault on screen.
pub struct Workspace {
    title_bar: TitleBar,
    session: Session,
    base_records: base_records::BaseRecords,
    passages: passages::Passages,
    sidebar: Entity<Sidebar>,
    groups: Groups,
    layouts: layouts::Layouts,
    property_rename: property_rename::PropertyRename,
    tag_rename: tag_rename::TagRename,
    spelling: spelling::Spelling,
    graph_bar: Entity<GraphBar>,
    links: Entity<LinksPanel>,
    unlinked: unlinked::Unlinked,
    outline: Entity<Outline>,
    footnotes: Entity<Footnotes>,
    tags: Entity<TagsPanel>,
    properties: Entity<PropertiesPanel>,
    bookmarks: Entity<bookmarks::BookmarksPanel>,
    /// Whether the bookmarks panel stands in for the file tree.
    docks: Docks,
    ribbon_order: Vec<&'static str>,
    /// The tab of the right panel on screen.
    right_tab: settings::RightTab,
    /// The width of the sidebar, or of the search panel in its place.
    sidebar_width: f32,
    /// The width of the links panel.
    links_width: f32,
    /// A restored or manually sized dock keeps its width when opening the agent panel.
    right_width_set: bool,
    /// What the docks and their splitters may take of the window; from the last frame.
    panel_room: f32,
    /// Live Preview or the source, for every note editor.
    editor_mode: Mode,
    editor_options: EditorOptions,
    link_format: LinkFormat,
    use_wikilinks: bool,
    font_size: u32,
    interface_font: String,
    text_font: String,
    monospace_font: String,
    next_terminal: u32,
    terminals: terminal_restore::Terminals,
    /// The open conversations of the agent window (`agent_window.rs`).
    agents: agent_window::Agents,
    widgets: widgets::Widgets,
    alerts: widget_alerts::Alerts,
    /// What the operating system is told: a reminder, an alert of a widget, a question of an agent.
    notifications: notifications::Notifications,
    background_widgets: widget_background::Background,
    library: widgets_panel::Library,
    /// Whether the front matter block is hidden in the note editors.
    properties_hidden: bool,
    /// The width of a tab character, in spaces.
    indent_visual_width: u8,
    /// Whether a soft line break is drawn as a space in the Reading view.
    strict_line_breaks: bool,
    /// Whether Paste turns the HTML of the clipboard into Markdown.
    convert_pasted_html: bool,
    /// Whether the note editors take Vim keys.
    vim_keys: bool,
    inline_title: bool,
    /// The splitter being dragged, while one is.
    splitter_drag: Option<SplitterDrag>,
    /// The tab being dragged, while one is.
    tab_drag: tab_drag::TabDrag,
    detached: detached::DetachedTabs,
    /// Whether the links panel is shown.
    links_shown: bool,
    /// The graph's settings: its filters, the term of its search, what it shows
    /// and how strongly it pulls.
    graph_settings: GraphSettings,
    /// The term the open graph was last rebuilt for, and the notes it matched.
    graph_applied: String,
    graph_matches: BTreeSet<String>,
    /// Bumped by every key, so only the last search reaches the graph.
    graph_search_job: u64,
    /// Ends the search of the graph that runs, when a newer one takes its place.
    graph_search_stop: Stop,
    /// The nodes of the groups whose term has a regular expression, by term: they
    /// are searched off the main thread.
    graph_group_found: HashMap<String, Vec<String>>,
    graph_group_stop: Stop,
    /// The file of those settings, and whether a write is waiting.
    graph_file: GraphFile,
    /// The graph's node menu, while it is on screen.
    graph_menu: Option<graph_menu::GraphMenu>,
    /// The whole vault, or the note in the centre and its surroundings.
    graph_mode: GraphMode,
    /// How far the local graph reaches.
    graph_depth: u32,
    /// The note last active in a tab: the centre of the local graph.
    graph_centre: Option<VaultPath>,
    /// How many nodes and links the graph on screen last had.
    graph_counts: (usize, usize),
    /// The words and characters of the active note, counted when it or its selection changed.
    counts: std::cell::RefCell<counts::Counts>,
    /// What the open graph tab was last given, so a refresh with the same
    /// filters does not rebuild it.
    graph_key: Option<GraphKey>,
    /// What a click on the chrome (sidebar, tab bar, status bar) focuses, so
    /// the workspace keys also work with no note focused.
    chrome: FocusHandle,
    tabs: Vec<Tab>,
    #[cfg(test)]
    note_writes: usize,
    /// The files Olivine told the open agent conversations it wrote, one per conversation, for the tests of the
    /// call sites.
    #[cfg(test)]
    told_files: std::cell::RefCell<Vec<std::path::PathBuf>>,
    /// The background the window was last asked for, so it is asked for once.
    background: Option<gpui::WindowBackgroundAppearance>,
    #[cfg(test)]
    background_requests: usize,
    active: Option<usize>,
    /// The file last marked active in the sidebar, so it is not rebuilt every frame.
    active_shown: Option<VaultPath>,
    /// Where the user has been, for back and forward.
    history: History<Target>,
    suggestions: crate::suggest::Cache,
    /// Set while back or forward is moving, so the move is not remembered twice.
    history_hold: bool,
    /// The tabs closed lately, for "Reopen closed tab".
    closed: pins::ClosedTabs,
    /// The settings file and the values the workspace loaded from it, when it may save.
    settings: Option<(PathBuf, settings::Settings)>,
    /// The settings file as this window last read or wrote it: a save writes only what differs.
    settings_base: serde_json::Value,
    web_pictures: web_pictures::Shown,
    /// The history dialog, while it is on screen.
    web_history_view: Option<Entity<web_history_view::WebHistoryView>>,
    web: web_viewer::Extras,
    /// The last error or warning. While there is none the note count is shown.
    status: Option<String>,
    pub(crate) startup_pending: Option<(std::time::Instant, std::time::Instant, std::time::Instant)>,
    startup_time: Option<crate::root::StartupTime>,
    /// The quick switcher, while it is on screen.
    switcher: Option<Entity<Switcher>>,
    palette: Option<Entity<Palette>>,
    theme_picker: Option<Entity<ThemePicker>>,
    palette_recent: Vec<&'static str>,
    note_menu: Option<note_menu::NoteMenu>,
    /// The list of folders "Move file to…" offers, while it is on screen.
    move_file: Option<Entity<file_actions::MoveFile>>,
    /// The question a delete for good asks first, while it is on screen.
    delete_file: Option<Entity<file_actions::DeleteFileDialog>>,
    /// The preview of an import of notes, while it is on screen.
    import_dialog: Option<Entity<import_notes::ImportDialog>>,
    /// The question a close asks when text could not be saved, while it is on screen.
    close_question: Option<Entity<close_question::CloseQuestion>>,
    /// The about dialog, while it is on screen.
    about: Option<Entity<about::AboutDialog>>,
    agent_asks: agent_ask::AgentAsks,
    /// The menu of the board in front, while it is on screen.
    board_menu: Option<board_menu::BoardMenu>,
    base_menu: Option<base_menus::Menu>,
    /// The picker of the board in front, while it is on screen.
    board_picker: Option<Entity<board_picker::BoardPicker>>,
    /// The task index, timers and reminders (`task_state.rs`, `task_tab.rs`).
    tasks: task_state::TaskState,
    /// The PDF readers of file tabs and embeds (`pdf_hooks.rs`).
    pdf: pdf_hooks::Readers,
    epub: epub_tab::Positions,
    /// What the commands asked the system to show or open, which a test window cannot.
    #[cfg(test)]
    system_requests: Vec<file_actions::SystemRequest>,
    /// The addresses the board asked to open, which a test window cannot.
    #[cfg(test)]
    board_urls: Vec<String>,
    /// The popover with what a hovered link leads to.
    preview: preview::Preview,
    /// The settings modal, while it is on screen.
    settings_view: Option<Entity<SettingsView>>,
    toolbar: toolbar::State,
    git: git::State,
    recorder: recorder::Recorder,
    recovery: recovery::Recovery,
    /// The clashes between a note and its file that the user has not settled yet.
    conflict: conflict::Conflict,
    slides: Option<slides::Slides>,
    pdf_export: Option<note_export::Export>,
    /// The folds of the notes, kept with the vault.
    folds: folds::Folds,
    /// The widths of table columns, kept with the vault.
    tables: folds::Folds,
    /// The search panel, while it stands in for the file tree.
    search: Option<Entity<SearchPanel>>,
    /// The note of the dock beside the document: one of the note tabs, never a copy.
    dock_note: Option<Entity<Editor>>,
    /// The group whose empty tab took the place of the note of the dock, when one was made.
    dock_note_empty: Option<GroupId>,
    /// Whether the sidebar was last told a whiteboard is open.
    board_open: bool,
    /// Watching stops when this is dropped, with the workspace.
    _live: Option<LiveVault>,
    /// The window hosting this workspace, so background tasks can dispatch on it.
    window: gpui::AnyWindowHandle,
    /// Where the agent profiles file lives, once told by [`Workspace::set_agents_file`].
    agents_file: Option<PathBuf>,
    /// The agent API server and its receiver thread, while the API is on.
    agent_host: Option<agent_api::AgentHost>,
    /// The last error from starting the agent API server, cleared on start or switch-off.
    agent_error: Option<String>,
    /// The active tab last announced over the agent API, to avoid duplicate events.
    agent_active_tab: Option<(groups::GroupId, Target, &'static str)>,
    /// Recolours the groups when the theme changes.
    _theme: Subscription,
    /// Starts or stops the agent API server when the switch changes in any window.
    _agents_switch: Subscription,
    /// What the graph view was given, for the tests only.
    #[cfg(test)]
    graph_trace: GraphTrace,
    /// The embeds last handed to an editor: the editor keeps them private.
    #[cfg(test)]
    embeds_trace: Vec<(Link, olivin_editor::Embed)>,
}

/// Everything a graph depends on, so an unchanged one is not rebuilt.
#[derive(Clone, PartialEq)]
struct GraphKey {
    mode: GraphMode,
    depth: u32,
    options: GraphOptions,
    centre: Option<VaultPath>,
    /// The term the graph was filtered with: new matches make a new graph.
    term: String,
}

/// The graph view is opaque to the tests, so its last input is kept here.
#[cfg(test)]
#[derive(Default)]
struct GraphTrace {
    graph: Option<GraphData>,
    sets: usize,
    writes: usize,
}

impl Workspace {
    pub(crate) fn new(
        session: Session,
        warnings: Vec<String>,
        title_bar: TitleBar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let graph_file = GraphFile::load(session.vault().root());
        let graph_settings = graph_file.settings();
        let sidebar = cx.new(|cx| Sidebar::new(session.vault().name(), session.entries().to_vec(), cx));
        let groups = Groups::new(window, cx);
        let graph_bar = cx.new(GraphBar::new);
        let links = cx.new(LinksPanel::new);
        let outline = cx.new(Outline::new);
        let footnotes = cx.new(Footnotes::new);
        let tags = cx.new(TagsPanel::new);
        let properties = cx.new(PropertiesPanel::new);
        let bookmarks = bookmarks::panel(session.vault(), window, cx);
        Self::observe_web_cover(&sidebar, cx);
        Self::observe_web_cover(&bookmarks, cx);
        Self::observe_web_cover(&properties, cx);
        cx.subscribe_in(&properties, window, |this, _, event: &PropertiesEvent, _, cx| this.write_property(event, cx))
            .detach();
        cx.subscribe_in(&properties, window, |this, _, event: &AllPropertiesEvent, window, cx| match event {
            AllPropertiesEvent::ModeChanged => this.set_properties(cx),
            AllPropertiesEvent::Search(query) => {
                if !this.panel_shown(PanelKind::Search) {
                    this.show_panel(PanelKind::Search, window, cx);
                }
                if let Some(panel) = this.search.clone() {
                    panel.update(cx, |panel, cx| panel.set_query(query.clone(), cx));
                }
            }
            AllPropertiesEvent::Rename(key, notes) => this.rename_property_dialog(key, *notes, window, cx),
            AllPropertiesEvent::RenameValue { key, from } => {
                this.rename_value_dialog(key, from, window, cx);
            }
            AllPropertiesEvent::ChangeKind { key, to } => this.change_property_kind(key, *to, window, cx),
            AllPropertiesEvent::Undo => this.undo_property_change(window, cx),
        })
        .detach();
        cx.subscribe_in(&tags, window, |this, _, event: &TagsEvent, window, cx| {
            let tag = match event {
                TagsEvent::Search(tag) => tag,
                TagsEvent::Rename(tag) => return this.tag_dialog(Some(tag), false, window, cx),
                TagsEvent::Delete(tag) => return this.tag_dialog(Some(tag), true, window, cx),
            };
            if !this.panel_shown(PanelKind::Search) {
                this.show_panel(PanelKind::Search, window, cx);
            }
            if let Some(panel) = this.search.clone() {
                panel.update(cx, |panel, cx| panel.set_query(format!("tag:#{tag}"), cx));
            }
        })
        .detach();
        let chrome = cx.focus_handle();
        window.focus(&chrome);
        Self::observe_preview_rows(&sidebar, window, cx);
        cx.subscribe_in(&sidebar, window, |this, _, event: &SidebarEvent, window, cx| {
            this.sidebar_event(event, window, cx);
        })
        .detach();
        Self::observe_preview_rows(&links, window, cx);
        cx.subscribe_in(&links, window, |this, _, event: &LinksPanelEvent, window, cx| {
            this.links_event(event, window, cx);
        })
        .detach();
        cx.subscribe_in(&outline, window, |this, _, event: &OutlineEvent, window, cx| {
            let OutlineEvent::Jump(offset) = *event;
            this.jump_from_panel(offset, window, cx);
        })
        .detach();
        cx.subscribe_in(&footnotes, window, |this, _, event: &FootnotesEvent, window, cx| {
            let FootnotesEvent::Jump(offset) = *event;
            this.jump_from_panel(offset, window, cx);
        })
        .detach();
        cx.subscribe_in(&graph_bar, window, |this, _, event: &GraphBarEvent, _, cx| {
            this.graph_bar_event(event, cx);
        })
        .detach();

        let mut status = warnings_line(&warnings);
        let recolour = cx.observe_global::<Theme>(|this, cx| {
            this.set_groups(cx);
            // The snippets of the vault are read under the theme on screen.
            crate::snippets::push(cx);
        });
        let agents_switch = cx.observe_global_in::<agent_api::AgentsSwitch>(window, |this, window, cx| {
            this.on_agents_switch(window, cx);
        });
        let this = cx.weak_entity();
        let live = match live::watch(session.vault(), cx, move |events, app| {
            this.update(app, |workspace, cx| workspace.apply_watched_events(events, cx)).ok();
        }) {
            Ok(live) => Some(live),
            Err(error) => {
                status = Some(format!("cannot watch the vault: {error}"));
                None
            }
        };

        let open_daily = session.config().daily.open_at_start;
        let mut workspace = Self {
            title_bar,
            recovery: recovery::Recovery::new(session.vault().root(), cx),
            conflict: conflict::Conflict::default(),
            agents: agent_window::Agents::new(session.vault().root()),
            widgets: widgets::Widgets::default(),
            alerts: widget_alerts::Alerts::default(),
            notifications: notifications::Notifications::default(),
            background_widgets: widget_background::Background::default(),
            library: widgets_panel::Library::default(),
            slides: None,
            pdf_export: None,
            epub: epub_tab::Positions::load(session.vault(), cx),
            folds: folds::Folds::load(session.vault().root(), "folds.json"),
            tables: folds::Folds::load(session.vault().root(), folds::table_widths::FILE),
            layouts: layouts::Layouts::load(session.vault().root()),
            property_rename: property_rename::PropertyRename::default(),
            tag_rename: tag_rename::TagRename::default(),
            spelling: spelling::Spelling::default(),
            session,
            base_records: base_records::BaseRecords::default(),
            passages: passages::Passages::default(),
            sidebar,
            groups,
            graph_bar,
            links,
            unlinked: unlinked::Unlinked::default(),
            outline,
            footnotes,
            tags,
            properties,
            bookmarks,
            docks: Docks::legacy(settings::RightTab::Links),
            ribbon_order: Vec::new(),
            right_tab: settings::RightTab::default(),
            sidebar_width: settings::SIDEBAR_WIDTH,
            links_width: settings::LINKS_WIDTH,
            right_width_set: false,
            panel_room: f32::INFINITY,
            editor_mode: Mode::default(),
            editor_options: EditorOptions::default(),
            link_format: LinkFormat::default(),
            use_wikilinks: true,
            font_size: settings::DEFAULT_FONT_SIZE,
            interface_font: String::new(),
            text_font: String::new(),
            monospace_font: String::new(),
            next_terminal: 0,
            terminals: Default::default(),
            properties_hidden: false,
            indent_visual_width: settings::DEFAULT_INDENT_WIDTH,
            strict_line_breaks: false,
            convert_pasted_html: true,
            vim_keys: false,
            inline_title: false,
            splitter_drag: None,
            tab_drag: tab_drag::TabDrag::default(),
            detached: detached::DetachedTabs::default(),
            links_shown: true,
            graph_settings,
            graph_applied: String::new(),
            graph_matches: BTreeSet::new(),
            graph_search_job: 0,
            graph_search_stop: Stop::default(),
            graph_group_found: HashMap::new(),
            graph_group_stop: Stop::default(),
            graph_file,
            graph_menu: None,
            graph_mode: GraphMode::Vault,
            graph_depth: 1,
            graph_centre: None,
            graph_key: None,
            graph_counts: (0, 0),
            counts: Default::default(),
            chrome,
            tabs: Vec::new(),
            #[cfg(test)]
            note_writes: 0,
            #[cfg(test)]
            told_files: Default::default(),
            background: None,
            #[cfg(test)]
            background_requests: 0,
            active: None,
            active_shown: None,
            history: History::new(),
            suggestions: crate::suggest::Cache::default(),
            history_hold: false,
            closed: pins::ClosedTabs::default(),
            settings: None,
            settings_base: serde_json::Value::Null,
            web_pictures: web_pictures::Shown::default(),
            web_history_view: None,
            web: web_viewer::Extras::default(),
            status,
            startup_pending: None,
            startup_time: None,
            switcher: None,
            palette: None,
            theme_picker: None,
            palette_recent: Vec::new(),
            note_menu: None,
            move_file: None,
            delete_file: None,
            import_dialog: None,
            close_question: None,
            about: None,
            agent_asks: agent_ask::AgentAsks::default(),
            board_menu: None,
            base_menu: None,
            board_picker: None,
            tasks: task_state::TaskState::default(),
            pdf: pdf_hooks::Readers::default(),
            #[cfg(test)]
            system_requests: Vec::new(),
            #[cfg(test)]
            board_urls: Vec::new(),
            preview: preview::Preview::default(),
            settings_view: None,
            toolbar: Default::default(),
            git: git::State::new(cx),
            recorder: recorder::Recorder::default(),
            search: None,
            dock_note: None,
            dock_note_empty: None,
            board_open: false,
            _live: live,
            window: window.window_handle(),
            agents_file: None,
            agent_host: None,
            agent_error: None,
            agent_active_tab: None,
            _theme: recolour,
            _agents_switch: agents_switch,
            #[cfg(test)]
            graph_trace: GraphTrace::default(),
            #[cfg(test)]
            embeds_trace: Vec::new(),
        };
        workspace.prune_snapshots(cx);
        workspace.sync_bookmarks(cx);
        let term = workspace.graph_settings.term.clone();
        if !term.is_empty() {
            // The graph was left filtered: the notes of the term are worked out again.
            workspace.graph_searched(term, cx);
        }
        if open_daily {
            workspace.daily_today(window, cx);
        }
        workspace.start_git(cx);
        workspace.start_tasks(cx);
        workspace.prepare_sessions(cx);
        workspace
    }

    /// Opens a note or a whiteboard in a tab, or activates the tab it is in.
    pub fn open_path(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file(path, false, window, cx);
    }

    fn open_menu_tab(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        let open = if self.focus_new_tabs() { FileOpen::Focused } else { FileOpen::Background };
        self.open_file_with(path, open, window, cx);
    }

    /// Reuse an existing tab, including one restored from the session but not yet loaded.
    fn open_in_window(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        let target = Target::File(path.clone());
        let index = match self.index_of(&target).or_else(|| self.tab_of(&target)) {
            Some(index) => index,
            None => {
                self.open_menu_tab(path, window, cx);
                let Some(index) = self.tab_of(&target) else { return };
                index
            }
        };
        if self.tabs.get(index).is_some_and(|tab| tab.detached.is_some()) {
            self.report(format!("{path} is already in a window of its own"), cx);
        } else if self.load_tab(index, window, cx) {
            self.detach_tab(index, window, cx);
        }
    }

    fn open_file(&mut self, path: &VaultPath, right: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_with(path, if right { FileOpen::Right } else { FileOpen::Focused }, window, cx);
    }

    fn open_file_with(&mut self, path: &VaultPath, open: FileOpen, window: &mut Window, cx: &mut Context<Self>) {
        let right = open == FileOpen::Right;
        let target = Target::File(path.clone());
        if let Some(index) = self.tab_of(&target) {
            if right && path.kind() == FileKind::Note {
                let group = self.open_group(true, window, cx);
                self.show_note_in_group(index, group, window, cx);
            } else {
                self.activate(index, window, cx);
            }
            return;
        }
        let Some((kind, save)) = self.build_view(&target, false, window, cx) else { return };
        let group = self.open_group(right, window, cx);
        if open == FileOpen::Background {
            // Do not replace an active empty tab, or change the group's selection.
            let index = self.tabs.len();
            self.tabs.push(Tab { kind, save, ..Tab::new(group, target) });
            self.connect_view(index, window, cx);
            self.refresh_group_bars(cx);
            self.layout_changed(cx);
            cx.notify();
        } else {
            self.push_tab(target, kind, save, group, window, cx);
        }
    }

    fn build_view(
        &mut self,
        target: &Target,
        parked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(TabKind, SaveState)> {
        let path = match target {
            Target::Empty => return Some((TabKind::Empty, SaveState::default())),
            Target::Terminal(id) => return self.restore_terminal(*id, window, cx),
            Target::Agent(_) => return None,
            Target::Tasks(kind) => {
                return self.build_task_tab(*kind, window, cx).map(|tab| (TabKind::Tasks(tab), SaveState::default()));
            }
            Target::Git(target) => return Some((self.build_git_tab(target, cx), SaveState::default())),
            Target::Panel(panel) => return Some((TabKind::Panel(*panel), SaveState::default())),
            Target::Graph => {
                let graph = self.graph_data();
                let view = cx.new(GraphView::new);
                self.set_graph_view(&view, graph, cx);
                return Some((TabKind::Graph(view), SaveState::default()));
            }
            Target::Web(address) => {
                return Some((TabKind::Web(web_tab::WebTab::new(address, window, cx)), SaveState::default()));
            }
            Target::File(path) => path,
        };
        if base_tab::is_base(path) {
            return Some(self.build_base(path, cx));
        }
        if olivin_widgets::is_widget(path) {
            return Some((TabKind::Widget(self.build_widget(path, window, cx)), SaveState::default()));
        }
        let peer = self.index_of(target).and_then(|index| self.tabs.get(index));
        if parked && (path.kind() == FileKind::Other || peer.is_some()) {
            let disk = path.to_fs(self.session.vault().root());
            let result = disk.metadata().and_then(|metadata| {
                if metadata.is_file() { Ok(()) } else { Err(std::io::ErrorKind::NotFound.into()) }
            });
            if let Err(error) = result {
                if !self.layouts.building || error.kind() != std::io::ErrorKind::NotFound {
                    let message = if path.kind() == FileKind::Other {
                        format!("{path}: {}", file_view::CANNOT_READ)
                    } else {
                        format!("{path}: {error}")
                    };
                    self.report(message, cx);
                }
                return None;
            }
        }
        if let Some(Tab { kind: TabKind::Canvas(view), save, .. }) = peer {
            let revision = view.read(cx).revision(cx);
            let settings = view.read(cx).settings();
            let board = cx.new(|cx| {
                let mut board = WhiteboardView::new(CanvasDoc::default(), cx);
                board.apply_revision(revision, cx);
                board.set_settings(settings, cx);
                board
            });
            return Some((TabKind::Canvas(board), save.clone()));
        }
        if let Some(Tab { kind: TabKind::Note(view), save, .. }) = peer {
            return Some((TabKind::Note(self.copy_note(view, cx)), save.clone()));
        }
        if path.kind() == FileKind::Other {
            let root = self.session.vault().root().to_owned();
            let view = cx.new(|cx| FileView::new(path.clone(), root, cx));
            return Some((TabKind::File(view), SaveState::default()));
        }
        if !self.check_passage_source(path, cx) {
            return None;
        }
        let text = match self.note_text(path, cx) {
            Ok(text) => text,
            Err(error) => {
                if !self.layouts.skip_missing(&error) {
                    self.report(format!("{path}: {error}"), cx);
                }
                return None;
            }
        };
        let base = Some(Rc::<str>::from(self.pending_passage_base(path).unwrap_or(&text)));
        let mut save = SaveState { base, ..SaveState::default() };
        let kind = match path.kind() {
            FileKind::Note if let Some(view) = self.kanban_view_for(path, &text, window, cx) => TabKind::Kanban(view),
            FileKind::Note => {
                let mode = self.editor_mode;
                let folds = self.folds.offsets(path, &text);
                let tables = folds::table_widths::of(&self.tables, path);
                TabKind::Note(cx.new(|cx| {
                    let mut editor = Editor::new(text, cx);
                    editor.set_code_font(self.code_family(), cx);
                    editor.set_mode(mode, cx);
                    editor.set_options(self.editor_options, cx);
                    editor.set_scale(self.note_scale(), cx);
                    editor.set_properties_hidden(self.properties_hidden, cx);
                    editor.set_tab_width(self.indent_visual_width, cx);
                    editor.set_strict_line_breaks(self.strict_line_breaks, cx);
                    editor.set_html_paste(self.html_source(cx), cx);
                    editor.set_vim_keys(self.vim_keys, cx);
                    if !folds.is_empty() {
                        editor.set_folds(&folds, cx);
                    }
                    if !tables.is_empty() {
                        editor.set_table_widths(tables, cx);
                    }
                    editor
                }))
            }
            FileKind::Canvas => match CanvasDoc::from_json(&text) {
                Ok(mut doc) => {
                    save.drawings = self.load_drawings(&mut doc);
                    let attachment =
                        self.session.vault().attachment_path(path, "Drawing.svg", &self.session.config().attachments);
                    TabKind::Canvas(cx.new(|cx| {
                        let mut view = WhiteboardView::new(doc, cx);
                        if let Ok(path) = attachment {
                            view.set_drawing_folder(path.parent().map(String::from).unwrap_or_default(), cx);
                        }
                        view
                    }))
                }
                Err(error) => {
                    self.report(format!("{path}: {error}"), cx);
                    return None;
                }
            },
            FileKind::Other => return None,
        };
        Some((kind, save))
    }

    /// Shows the graph, or activates it when it is already open.
    pub fn open_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.tab_of(&Target::Graph) {
            return self.activate(index, window, cx);
        }
        if let Some((kind, save)) = self.build_view(&Target::Graph, false, window, cx) {
            self.push_tab(Target::Graph, kind, save, self.groups.focused(), window, cx);
        }
    }

    /// Writes every unsaved tab now.
    pub fn save_all(&mut self, cx: &mut Context<Self>) {
        self.flush_folds(cx);
        self.flush_widgets(cx);
        self.flush_graph(cx);
        self.save_passages(cx);
        for index in self.dirty_documents() {
            self.save(index, cx);
        }
        self.flush_layouts(cx);
    }

    /// A tab with a view for `target`, preferring the focused group.
    fn index_of(&self, target: &Target) -> Option<usize> {
        self.index_in_group(self.groups.focused(), target)
            .filter(|&index| self.tabs.get(index).is_some_and(|tab| !tab.parked()))
            .or_else(|| self.tabs.iter().position(|tab| &tab.target == target && !tab.parked()))
    }

    fn tab_of(&self, target: &Target) -> Option<usize> {
        self.index_in_group(self.groups.focused(), target).or_else(|| position(&self.tabs, target))
    }

    fn push_tab(
        &mut self,
        target: Target,
        kind: TabKind,
        save: SaveState,
        group: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A file opened over an empty tab takes its place.
        let index = self.take_empty_tab(group, &target);
        self.tabs.insert(index, Tab { kind, save, ..Tab::new(group, target) });
        self.connect_view(index, window, cx);
        self.activate(index, window, cx);
    }

    fn load_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.get(index) else { return false };
        if !tab.parked() {
            return true;
        }
        let target = tab.target.clone();
        let Some((kind, save)) = self.build_view(&target, true, window, cx) else { return false };
        if let Some(tab) = self.tabs.get_mut(index) {
            if let TabKind::Web(web) = &kind {
                tab.target = Target::Web(web.page.read(cx).address().to_owned());
            }
            tab.kind = kind;
            tab.save = save;
        }
        self.connect_view(index, window, cx);
        self.show_embeds(index, cx);
        true
    }

    fn connect_view(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab { kind, target, .. }) = self.tabs.get(index) else { return };
        match kind {
            TabKind::Note(view) => {
                Self::observe_web_cover(view, cx);
                let mut previous = view.read(cx).scroll_top();
                cx.observe(view, move |this, view, cx| {
                    let top = view.read(cx).scroll_top();
                    if top != previous {
                        previous = top;
                        this.follow_scroll(&view, top, cx);
                    }
                    this.toolbar_changed(view, cx);
                })
                .detach();
                cx.subscribe_in(view, window, |this, view, event: &EditorEvent, window, cx| {
                    this.editor_event(view, event, window, cx)
                })
                .detach();
            }
            TabKind::Canvas(view) => {
                cx.subscribe_in(view, window, |this, view, event: &WhiteboardEvent, window, cx| {
                    this.whiteboard_event(view, event, window, cx)
                })
                .detach();
            }
            TabKind::Graph(view) => {
                cx.subscribe_in(view, window, |this, _, event: &GraphViewEvent, window, cx| match event {
                    GraphViewEvent::NodeActivated(id) => this.node_activated(id, window, cx),
                    GraphViewEvent::NodeMenu { id, position } => this.open_graph_menu(id, *position, window, cx),
                })
                .detach();
            }
            TabKind::Web(web) => web.connect(cx),
            TabKind::Terminal(view) => self.connect_terminal(view, window, cx),
            TabKind::Agent(_) => {}
            TabKind::Kanban(view) => self.connect_kanban(view, window, cx),
            TabKind::Tasks(tab) => self.connect_task_tab(tab, window, cx),
            TabKind::File(view) => {
                self.connect_file(view, window, cx);
                self.connect_epub(view, window, cx);
            }
            TabKind::Base(base) => {
                cx.subscribe_in(&base.view, window, |this, view, event, window, cx| {
                    this.base_event(view.entity_id(), event, window, cx);
                })
                .detach();
            }
            TabKind::Panel(_) | TabKind::Empty | TabKind::Widget(_) | TabKind::Parked => {}
            TabKind::Git(_) => {}
        }
        let base = match kind {
            TabKind::Base(base) => Some(base.view.entity_id()),
            _ => None,
        };
        let path = target.path().cloned();
        if let Some(base) = base {
            self.start_base_records(cx);
            self.query_base(base, cx);
        }
        self.sync_inline_title(index, cx);
        self.connect_note_bases(index, window, cx);
        self.connect_note_tasks(index, cx);
        self.prepare_kanban(index, window, cx);
        self.show_file_texts(index, &[], cx);
        self.show_file_images(index, &[], cx);
        if let Some(path) = path {
            self.take_passage_edits(&path, cx);
        }
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // Showing the note of the dock in the document empties the dock.
        if self.is_docked_index(index) {
            self.release_dock();
        }
        let Some(tab) = self.tabs.get(index).filter(|_| self.tab_available(index)) else { return };
        let group = tab.group;
        let local = self.tab_indexes(group).position(|candidate| candidate == index);
        let changed = self.groups.focused() != group || self.groups.active(group) != local;
        self.groups.set_active(group, local);
        self.groups.focus(group);
        self.update_active(window, cx);
        if changed {
            self.layout_changed(cx);
        }
    }

    fn close(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // A closed note cannot stand in the dock any more.
        if self.is_docked_index(index) {
            self.dock_note = None;
            self.dock_note_empty = None;
        }
        let Some(tab) = self.tabs.get(index) else { return };
        if let Target::Panel(panel) = tab.target {
            return self.close_panel_tab(index, panel, window, cx);
        }
        // A board can also hold an unsaved note in a file card.
        let last = !self.has_other_copy(index);
        if self.tabs.get(index).is_some_and(|tab| tab.save.dirty && (last || matches!(tab.kind, TabKind::Canvas(_)))) {
            self.save(index, cx);
            // A save that failed keeps its tab: closing it would drop the edits.
            if self.tabs.get(index).is_some_and(|tab| tab.save.dirty) {
                return;
            }
        }
        let was_active = self.active == Some(index);
        self.forget_passage_tab(index);
        let tab = self.take_group_tab(index);
        // The view can outlive its tab while another owner still holds a reference.
        if let TabKind::File(view) = &tab.kind {
            view.update(cx, |file, cx| file.set_visible(false, cx));
        }
        self.discard_terminal(&tab, cx);
        self.groups.remove_empty(tab.group);
        if was_active {
            self.update_active(window, cx);
        } else {
            self.load_shown_tabs(window, cx);
            self.sync_active_index();
            self.refresh(cx);
        }
        self.layout_changed(cx);
    }

    /// Writes one tab, and says so in the status bar when it cannot.
    fn save(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Err(error) = self.try_save(index, cx) {
            self.report(error, cx);
        }
    }

    /// Writes one tab, or says why it cannot.
    fn try_save(&mut self, index: usize, cx: &mut Context<Self>) -> Result<(), String> {
        // Retry any failed attachment write before committing references to it.
        self.save_drawings(index, cx)?;
        // A note that cannot take the text of its open card does not hold up the board itself.
        let card = self.save_board_edit(index, cx);
        let Some(tab) = self.tabs.get(index) else { return Ok(()) };
        let Some(path) = tab.path().cloned() else { return Ok(()) };
        let text = match tab.document(cx) {
            Some(Ok(text)) => text,
            Some(Err(error)) => return Err(format!("{path}: {error}")),
            None => return Ok(()),
        };
        let target = Target::File(path.clone());
        let notes = matches!(tab.kind, TabKind::Note(_));
        let written = if notes {
            self.write_note(&path, tab.save.base.as_deref(), &text, cx)
        } else {
            self.write_tab(&path, tab.save.base.as_deref(), &text, cx)
        };
        let result = match written {
            Ok(result) => result,
            Err(error) => {
                self.update_save_state(&target, |save| save.saved(false));
                return Err(format!("cannot save {path}: {error}"));
            }
        };
        #[cfg(test)]
        if path.kind() == FileKind::Note && !matches!(result, TabWrite::Unchanged) {
            self.note_writes += 1;
        }
        let (text, result) = match result {
            TabWrite::Merged(merged) => {
                self.reload_note_copies(&path, &merged, cx);
                (merged, TabWrite::Written)
            }
            TabWrite::Conflicted(version) => {
                self.queue_conflict(version, cx);
                (text, TabWrite::Protected)
            }
            other => (text, other),
        };
        self.set_save_base(&target, text.as_str());
        self.update_save_state(&target, |save| save.saved(card.is_ok()));
        self.saved_document(path, text, result, cx);
        card
    }

    /// Olivine wrote a text file of the vault: every open conversation is told, so that the agent's Undo leaves
    /// the user's own writes alone. A test keeps what was told, as the callers do not pass it on.
    pub(super) fn wrote_file(&self, path: &VaultPath, text: &str, cx: &Context<Self>) {
        #[cfg(test)]
        self.told_files.borrow_mut().extend(self.tell_saved(path, text, cx));
        #[cfg(not(test))]
        self.tell_saved(path, text, cx);
    }

    fn saved_document(&mut self, path: VaultPath, text: String, result: TabWrite, cx: &mut Context<Self>) {
        let change = self.session.saved_document(&path, &text);
        let created = change.entries;
        // Olivine wrote it: the agent conversations are told before the text goes.
        if !matches!(result, TabWrite::Unchanged) {
            self.tell_saved(&path, &text, cx);
        }
        if matches!(result, TabWrite::Protected) {
            self.report(format!("{} changed on disk; that version is in the file recovery", path.file_name()), cx);
        } else {
            self.take_snapshot(path.clone(), text, cx);
        }
        self.changed(change, cx);
        if !matches!(result, TabWrite::Unchanged) {
            self.emit_file_event(if created { "file.created" } else { "file.changed" }, &path);
        }
    }

    fn write_tab(
        &self,
        path: &VaultPath,
        base: Option<&str>,
        text: &str,
        cx: &Context<Self>,
    ) -> Result<TabWrite, String> {
        let vault = self.session.vault();
        let disk = match vault.read(path) {
            Ok(disk) => disk,
            Err(VaultError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                return vault.create_new(path, text).map(|()| TabWrite::Written).map_err(|error| error.to_string());
            }
            Err(error) => return Err(error.to_string()),
        };
        if disk == text {
            return Ok(TabWrite::Unchanged);
        }
        let outside = Some(disk.as_str()) != base;
        if outside {
            self.recovery.protect_outside_version(path, &disk, cx)?;
        }
        vault.replace(path, &disk, text).map_err(|error| error.to_string())?;
        Ok(if outside { TabWrite::Protected } else { TabWrite::Written })
    }

    fn set_save_base(&mut self, target: &Target, text: impl Into<Rc<str>>) {
        let base = text.into();
        self.update_save_state(target, |save| save.base = Some(base.clone()));
    }

    /// An edit: the tab is dirty, and is written a second after the last change.
    fn edited(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let generation = tab.save.changed();
        let target = tab.target.clone();
        self.update_other_save_states(index);
        let outlined = target.clone();
        self.properties_later(target.clone(), generation, cx);
        self.refresh(cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(OUTLINE_DELAY).await;
            this.update(cx, |this, cx| {
                // The last key of a burst wins: an overtaken timer does nothing.
                if let Some(index) = this.index_of(&outlined)
                    && this.tabs.get(index).is_some_and(|tab| tab.save.due(generation))
                {
                    this.set_outline(cx);
                    this.set_footnotes(cx);
                }
            })
            .ok();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE).await;
            this.update(cx, |this, cx| {
                if let Some(index) = this.index_of(&target)
                    && this.tabs.get(index).is_some_and(|tab| tab.save.due(generation))
                {
                    this.save(index, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Relabels the tabs, marks the active file in the sidebar, the bar and the graph.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let active = self.active.filter(|index| *index < self.tabs.len());
        self.refresh_group_bars(cx);

        let file = active.and_then(|index| self.tabs.get(index)).and_then(Tab::path).cloned();
        if let Some(note) = self.active_note() {
            self.graph_centre = Some(note);
        }
        let centre = self.graph_centre.as_ref().map(|path| path.stem().to_string());
        let bar = self.graph_bar.clone();
        let (settings, mode, depth) = (self.graph_settings.clone(), self.graph_mode, self.graph_depth);
        bar.update(cx, |bar, cx| bar.set_state(settings, mode, depth, centre, cx));
        for view in self.graph_views() {
            let id = file.as_ref().map(|path| path.as_str().to_string());
            view.update(cx, |view, cx| view.set_highlighted(id, cx));
        }
        if self.active_shown != file {
            self.active_shown = file.clone();
            let sidebar = self.sidebar.clone();
            sidebar.update(cx, |sidebar, cx| sidebar.set_active(file, cx));
        }
        let board = matches!(active.and_then(|index| self.tabs.get(index)), Some(Tab { kind: TabKind::Canvas(_), .. }));
        if self.board_open != board {
            self.board_open = board;
            let sidebar = self.sidebar.clone();
            sidebar.update(cx, |sidebar, cx| sidebar.set_board_open(board, cx));
        }
        self.refresh_graph(cx);
        self.apply_graph_look(cx);
        self.sync_web_pictures(cx);
        cx.notify();
    }

    /// Applies what a session change means for the views.
    fn changed(&mut self, change: Change, cx: &mut Context<Self>) {
        self.base_records_changed(&change.paths, cx);
        self.widgets_changed(&change.paths, cx);
        self.tasks_changed(&change.paths, false, cx);
        self.refresh_pdf_highlights(cx);
        self.refresh_epub_highlights(cx);
        self.suggestions.clear();
        if change.entries || !change.paths.is_empty() {
            self.refresh_git(cx);
            let entries = change.entries.then(|| self.session.entries().to_vec());
            let root = self.session.vault().root();
            self.sidebar.update(cx, |sidebar, cx| sidebar.vault_changed(root, entries, &change.paths, cx));
            if change.entries {
                self.sync_bookmarks(cx);
            }
        }
        if change.graph {
            self.set_graph(cx);
            self.set_links(cx);
            self.set_tags(cx);
        }
        self.set_outline(cx);
        self.set_footnotes(cx);
        self.set_properties(cx);
        // A board shows notes: a save or a change on disk may have touched one.
        let canvases: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| matches!(tab.kind, TabKind::Canvas(_)))
            .map(|(index, _)| index)
            .collect();
        for index in canvases {
            self.show_file_texts(index, &change.paths, cx);
            self.show_file_images(index, &change.paths, cx);
        }
        // A file that changed on disk may be embedded by an open note.
        if !change.paths.is_empty() {
            let notes: Vec<usize> = self
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, tab)| matches!(tab.kind, TabKind::Note(_)))
                .map(|(index, _)| index)
                .collect();
            for index in notes {
                self.show_embeds(index, cx);
            }
        }
        self.refresh_search(cx);
        self.refresh(cx);
        self.show_mentions(cx);
        self.refresh_unlinked(true, cx);
    }

    fn graph_views(&self) -> impl Iterator<Item = &Entity<GraphView>> {
        self.tabs.iter().filter_map(|tab| match &tab.kind {
            TabKind::Graph(view) => Some(view),
            _ => None,
        })
    }

    /// The graph data is shared, but every view owns its simulation and camera.
    fn set_graph(&mut self, cx: &mut Context<Self>) {
        let mut views = self.graph_views().cloned().collect::<Vec<_>>();
        let Some(first) = views.pop() else { return };
        let graph = self.graph_data();
        for other in views {
            other.update(cx, |view, cx| view.set_graph(graph.clone(), cx));
        }
        self.set_graph_view(&first, graph, cx);
        if self.graph_views().nth(1).is_some() {
            self.show_groups(cx);
        }
    }

    /// Gives the graph view `graph` and remembers what it depends on.
    fn set_graph_view(&mut self, view: &Entity<GraphView>, graph: GraphData, cx: &mut Context<Self>) {
        self.graph_key = Some(self.current_graph_key());
        self.graph_counts = (graph.nodes.len(), graph.edges.len());
        self.search_groups(cx);
        let groups = self.group_nodes(cx);
        #[cfg(test)]
        {
            self.graph_trace.sets += 1;
            self.graph_trace.graph = Some(graph.clone());
        }
        view.update(cx, |view, cx| {
            view.set_graph(graph, cx);
            view.set_groups(groups, cx);
            view.set_display(self.graph_settings.display, cx);
            view.set_forces(self.graph_settings.forces, cx);
        });
    }

    /// Rebuilds the open graph only when the bar or the centre changed it.
    fn refresh_graph(&mut self, cx: &mut Context<Self>) {
        if self.index_of(&Target::Graph).is_none() || self.graph_key.as_ref() == Some(&self.current_graph_key()) {
            return;
        }
        self.set_graph(cx);
    }

    /// What the next graph depends on. The centre matters only in note mode.
    fn current_graph_key(&self) -> GraphKey {
        GraphKey {
            mode: self.graph_mode,
            depth: self.graph_depth,
            options: self.graph_settings.options,
            centre: if self.graph_mode == GraphMode::Note { self.graph_centre.clone() } else { None },
            term: self.graph_applied.clone(),
        }
    }

    /// The note the active tab shows, when it is a note.
    fn active_note(&self) -> Option<VaultPath> {
        match self.active.and_then(|index| self.tabs.get(index)) {
            Some(Tab { target: Target::File(path), kind: TabKind::Note(_), .. }) => Some(path.clone()),
            _ => None,
        }
    }

    /// Whether the graph tab is the one on screen.
    fn graph_shown(&self) -> bool {
        matches!(self.active.and_then(|index| self.tabs.get(index)), Some(Tab { kind: TabKind::Graph(_), .. }))
    }

    /// Gives the display and the forces to the graph view on screen.
    fn apply_graph_look(&mut self, cx: &mut Context<Self>) {
        let (display, forces) = (self.graph_settings.display, self.graph_settings.forces);
        for view in self.graph_views() {
            view.update(cx, |view, cx| {
                view.set_display(display, cx);
                view.set_forces(forces, cx);
            });
        }
    }

    /// Shows the notes `term` matches, and what they link to, 200 ms after the last
    /// key: the search runs off the main thread, and only its last job is used.
    fn graph_searched(&mut self, term: String, cx: &mut Context<Self>) {
        let term = term.trim().to_owned();
        self.graph_settings.term = term.clone();
        self.graph_search_job += 1;
        let job = self.graph_search_job;
        std::mem::take(&mut self.graph_search_stop).stop();
        let stop = self.graph_search_stop.clone();
        self.graph_saved(cx);
        if term.is_empty() {
            self.graph_applied.clear();
            self.graph_matches.clear();
            self.refresh(cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GRAPH_SEARCH_DELAY).await;
            let latest = this.update(cx, |this, _| {
                (this.graph_search_job == job)
                    .then(|| (this.session.matching_index(), this.graph_settings.term.clone()))
            });
            let Ok(Some((index, term))) = latest else { return };
            let key = term.clone();
            let notes = cx
                .background_executor()
                .spawn(async move {
                    let query = Query::parse(&term);
                    index
                        .matching_until(&query, &stop)
                        .iter()
                        .map(|path| path.as_str().to_string())
                        .collect::<BTreeSet<String>>()
                })
                .await;
            this.update(cx, |this, cx| {
                if this.graph_search_job != job {
                    return;
                }
                this.graph_applied = key;
                this.graph_matches = notes;
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Keeps the settings in the file of the vault; it is written a second after the
    /// last change, off the main thread, so a moving slider writes once.
    fn graph_saved(&mut self, cx: &mut Context<Self>) {
        if !self.graph_file.set(&self.graph_settings) {
            return;
        }
        let generation = self.graph_file.touch();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE).await;
            let write = this
                .update(cx, |this, _| this.graph_file.write().filter(|_| this.graph_file.generation() == generation));
            let Ok(Some(write)) = write else { return };
            let result = cx.background_executor().spawn(async move { write.run() }).await;
            this.update(cx, |this, cx| this.graph_written(generation, result, cx)).ok();
        })
        .detach();
    }

    /// A write of `generation` ended.
    fn graph_written(&mut self, generation: u64, result: std::io::Result<()>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => {
                self.graph_file.wrote(generation);
                #[cfg(test)]
                {
                    self.graph_trace.writes += 1;
                }
            }
            Err(error) => self.report(format!("cannot save the graph settings: {error}"), cx),
        }
    }

    /// Writes the settings now, as the groups have always been written: the file is
    /// small, and a group is changed once, not slid.
    fn graph_saved_now(&mut self, cx: &mut Context<Self>) {
        if !self.graph_file.set(&self.graph_settings) {
            return;
        }
        let generation = self.graph_file.touch();
        if let Some(write) = self.graph_file.write() {
            self.graph_written(generation, write.run(), cx);
        }
    }

    /// Writes what is waiting now: the app is leaving the vault.
    fn flush_graph(&mut self, cx: &mut Context<Self>) {
        let Some(write) = self.graph_file.write() else { return };
        let generation = self.graph_file.generation();
        self.graph_written(generation, write.run(), cx);
    }

    /// What the bar asks for: new filters, a new mode, a new depth or a new group.
    fn graph_bar_event(&mut self, event: &GraphBarEvent, cx: &mut Context<Self>) {
        match event {
            GraphBarEvent::Toggle(switch) => {
                let options = &mut self.graph_settings.options;
                let on = switch.of(options);
                *on = !*on;
            }
            GraphBarEvent::Mode(mode) => self.graph_mode = *mode,
            GraphBarEvent::Depth(depth) => self.graph_depth = (*depth).max(1),
            GraphBarEvent::Search(term) => return self.graph_searched(term.clone(), cx),
            GraphBarEvent::Arrows(on) => self.graph_settings.display.arrows = *on,
            GraphBarEvent::Value(knob, value) => {
                let mut display = self.graph_settings.display;
                let mut forces = self.graph_settings.forces;
                knob.set(&mut display, &mut forces, *value);
                self.graph_settings.display = display;
                self.graph_settings.forces = forces;
            }
            GraphBarEvent::RestoreDefaults => {
                self.graph_settings =
                    GraphSettings { groups: self.graph_settings.groups.clone(), ..GraphSettings::default() };
                // Every note comes back at once, without waiting for a search.
                self.graph_search_job += 1;
                self.graph_applied.clear();
                self.graph_matches.clear();
            }
            GraphBarEvent::NewGroup => {
                let hue = Hue::ALL
                    .into_iter()
                    .find(|hue| self.graph_settings.groups.iter().all(|group| group.hue != *hue))
                    .unwrap_or_else(graph_groups::first_hue);
                self.graph_settings.groups.push(GraphGroup { query: String::new(), hue });
                return self.groups_changed(cx);
            }
            GraphBarEvent::GroupTerm(index, term) => {
                if let Some(group) = self.graph_settings.groups.get_mut(*index) {
                    group.query = term.clone();
                }
                return self.groups_changed(cx);
            }
            GraphBarEvent::GroupColor(index, hue) => {
                if let Some(group) = self.graph_settings.groups.get_mut(*index) {
                    group.hue = *hue;
                }
                return self.groups_changed(cx);
            }
            GraphBarEvent::RemoveGroup(index) => {
                if *index < self.graph_settings.groups.len() {
                    self.graph_settings.groups.remove(*index);
                }
                return self.groups_changed(cx);
            }
        }
        self.graph_saved(cx);
        self.apply_graph_look(cx);
        self.refresh(cx);
    }

    /// Keeps the settings on disk and in the graph, then refreshes the views.
    fn groups_changed(&mut self, cx: &mut Context<Self>) {
        self.graph_saved_now(cx);
        self.set_groups(cx);
        self.refresh(cx);
    }

    /// Works out the nodes of every group again and gives them to the graph view.
    fn set_groups(&mut self, cx: &mut Context<Self>) {
        self.search_groups(cx);
        self.show_groups(cx);
    }

    /// Searches the groups whose term has a regular expression off the main thread
    /// and shows their nodes when they are found; until then the last ones stay.
    fn search_groups(&mut self, cx: &mut Context<Self>) {
        std::mem::take(&mut self.graph_group_stop).stop();
        let queries: HashMap<String, Query> = self
            .graph_settings
            .groups
            .iter()
            .map(|group| (group.query.clone(), Query::parse(&group.query)))
            .filter(|(_, query)| query.has_expression())
            .collect();
        self.graph_group_found.retain(|term, _| queries.contains_key(term));
        if queries.is_empty() {
            return;
        }
        let stop = self.graph_group_stop.clone();
        let (index, files) = (self.session.matching_index(), self.session.file_paths().to_vec());
        let search = stop.clone();
        let found = cx.background_executor().spawn(async move {
            let nodes = |query| {
                crate::session::matching_until(&index, &files, query, &search)
                    .iter()
                    .map(|path| path.as_str().to_owned())
                    .collect()
            };
            queries.iter().map(|(term, query)| (term.clone(), nodes(query))).collect()
        });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this, cx| {
                if !stop.is_stopped() {
                    this.graph_group_found = found;
                    this.show_groups(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Gives the graph view the nodes of every group.
    fn show_groups(&mut self, cx: &mut Context<Self>) {
        let mut views = self.graph_views();
        let Some(first) = views.next() else { return };
        let groups = self.group_nodes(cx);
        for other in views {
            other.update(cx, |view, cx| view.set_groups(groups.clone(), cx));
        }
        first.update(cx, |view, cx| view.set_groups(groups, cx));
    }

    /// The nodes of every group, in the group's colour of the theme in use.
    fn group_nodes(&self, cx: &App) -> Vec<NodeGroup> {
        let theme = theme(cx);
        self.graph_settings
            .groups
            .iter()
            .map(|group| NodeGroup { color: theme.hue(group.hue), ids: self.group_ids(&group.query) })
            .collect()
    }

    fn group_ids(&self, term: &str) -> Vec<String> {
        let query = Query::parse(term);
        if query.has_expression() {
            return self.graph_group_found.get(term).cloned().unwrap_or_default();
        }
        self.session.matching(&query).iter().map(|path| path.as_str().to_string()).collect()
    }

    /// Flips between the whole vault and the note in the centre.
    fn toggle_graph_mode(&mut self, cx: &mut Context<Self>) {
        if !self.graph_shown() {
            return;
        }
        self.graph_mode = match self.graph_mode {
            GraphMode::Vault => GraphMode::Note,
            GraphMode::Note => GraphMode::Vault,
        };
        self.refresh(cx);
    }

    /// Giving a panel the tab focus does not change the note it describes.
    fn panel_note_index(&self) -> Option<usize> {
        let active = self.active;
        match active.and_then(|index| self.tabs.get(index)).map(|tab| &tab.kind) {
            Some(TabKind::Note(_)) => active,
            Some(TabKind::Panel(_)) => {
                let near = active.unwrap_or_default();
                self.tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, tab)| matches!(tab.kind, TabKind::Note(_)))
                    .min_by_key(|(index, tab)| (!self.tab_is_shown(*index, tab), index.abs_diff(near)))
                    .map(|(index, _)| index)
            }
            // A document without a note of its own still tells the panels about the note of the dock.
            _ => self.docked_note_index(),
        }
    }

    fn panel_note(&self) -> Option<&Tab> {
        self.tabs.get(self.panel_note_index()?)
    }

    fn jump_from_panel(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.panel_note_index() else { return };
        let Some(Tab { kind: TabKind::Note(view), .. }) = self.tabs.get(index) else { return };
        let view = view.clone();
        view.update(cx, |view, cx| view.move_to(offset, cx));
        if self.is_docked_index(index) {
            // The note of the dock scrolls where it stands, without leaving the dock.
            window.focus(&view.focus_handle(cx));
        } else if self.active != Some(index) {
            self.activate(index, window, cx);
        } else {
            self.focus_active(window, cx);
        }
    }

    /// Shows the links of the active tab's note, or that there is none.
    fn set_links(&mut self, cx: &mut Context<Self>) {
        let note = self.panel_note().and_then(Tab::path).cloned();
        let (backlinks, outgoing) = match &note {
            Some(path) => (
                self.session.index().backlinks(path).into_iter().cloned().collect(),
                self.session.index().outgoing(path).into_iter().cloned().collect(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let links = self.links.clone();
        links.update(cx, |links, cx| links.set_links(note, backlinks, outgoing, cx));
    }

    /// Shows the headings of the active tab's note, or that there is none.
    fn set_outline(&mut self, cx: &mut Context<Self>) {
        // Only the outline tab shows them, and nothing else can change them.
        if !self.panel_shown(PanelKind::Outline) {
            return;
        }
        let (note, headings) = match self.panel_note() {
            Some(Tab { target: Target::File(path), kind: TabKind::Note(view), .. }) => {
                (Some(path.clone()), olivin_markdown::parse(view.read(cx).text()).headings)
            }
            _ => (None, Vec::new()),
        };
        let outline = self.outline.clone();
        outline.update(cx, |outline, cx| outline.set_headings(note, headings, cx));
    }

    /// Shows the footnotes of the active tab's note, or that there are none.
    fn set_footnotes(&mut self, cx: &mut Context<Self>) {
        // Only the footnotes tab shows them, and nothing else can change them.
        if !self.panel_shown(PanelKind::Footnotes) {
            return;
        }
        let (rows, source) = match self.panel_note() {
            Some(Tab { kind: TabKind::Note(view), .. }) => {
                (footnotes::rows(view.read(cx).text()), Some(view.downgrade()))
            }
            _ => (Vec::new(), None),
        };
        let footnotes = self.footnotes.clone();
        footnotes.update(cx, |footnotes, cx| footnotes.set_rows(rows, source, cx));
    }

    fn set_tags(&mut self, cx: &mut Context<Self>) {
        if self.panel_shown(PanelKind::Tags) {
            let tags = self.session.index().tags();
            self.tags.update(cx, |panel, cx| panel.set_tags(tags, cx));
        }
    }

    /// Shows the properties of the active tab's note, or that there is no note.
    fn set_properties(&mut self, cx: &mut Context<Self>) {
        if !self.panel_shown(PanelKind::Properties) {
            return;
        }
        if self.properties.read(cx).all.shown {
            let index = self.session.search_index();
            self.properties.update(cx, |panel, cx| {
                if panel.all.set_index(index) {
                    cx.notify();
                }
            });
            return;
        }
        let (note, properties) = match self.panel_note() {
            Some(Tab { target: Target::File(path), kind: TabKind::Note(view), .. }) => {
                (Some(path.clone()), olivin_markdown::properties(view.read(cx).text()))
            }
            _ => (None, Vec::new()),
        };
        let panel = self.properties.clone();
        panel.update(cx, |panel, cx| panel.set_properties(note, properties, cx));
    }

    /// Shows the properties again a moment after the last key, when their tab is shown.
    fn properties_later(&mut self, target: Target, generation: u64, cx: &mut Context<Self>) {
        if !self.panel_shown(PanelKind::Properties) || self.properties.read(cx).all.shown {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PROPERTIES_DELAY).await;
            this.update(cx, |this, cx| {
                if let Some(index) = this.index_of(&target)
                    && this.tabs.get(index).is_some_and(|tab| tab.save.due(generation))
                {
                    this.set_properties(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Writes what the properties tab asks for into the open note, as one step of its undo.
    fn write_property(&mut self, event: &PropertiesEvent, cx: &mut Context<Self>) {
        let Some(Tab { kind: TabKind::Note(view), .. }) = self.panel_note() else {
            return;
        };
        let view = view.clone();
        let text = view.read(cx).text().to_owned();
        if let Some(edit) = crate::properties::edit_for(&text, event) {
            view.update(cx, |editor, cx| editor.edit(&edit, cx));
        }
        self.set_properties(cx);
    }

    fn toggle_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_dock(Side::Right, window, cx);
    }

    /// Tells the workspace where to keep the settings, and reads the editing
    /// mode and the panel widths kept there.
    pub fn set_settings_file(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        let settings = settings::load_with_themes(&file, theme_catalog(cx));
        self.sidebar_width = settings.sidebar_width;
        self.links_width = settings.links_width;
        self.right_width_set = self.links_width != settings::LINKS_WIDTH;
        self.set_legacy_right_tab(settings.right_tab);
        self.apply_settings(file, settings, cx);
    }

    /// Another window wrote the settings file: takes over what applies to the whole app, and keeps
    /// what belongs to this window (the sizes of the docks, the tab shown on the right).
    pub(crate) fn settings_file_changed(&mut self, file: &std::path::Path, cx: &mut Context<Self>) {
        if self.settings.as_ref().is_none_or(|(own, _)| own != file) {
            return;
        }
        // Hotkeys, theme and accent are globals of the app: the saving window has set them already.
        let settings = settings::load_with_themes(file, theme_catalog(cx));
        self.apply_settings(file.to_owned(), settings, cx);
    }

    /// Applies the settings read from `file`, apart from this window's own values.
    fn apply_settings(&mut self, file: PathBuf, mut settings: settings::Settings, cx: &mut Context<Self>) {
        settings.sidebar_width = self.sidebar_width;
        settings.links_width = self.links_width;
        settings.right_tab = self.right_tab;
        cx.set_global(crate::FileIcons(settings.file_icons));
        self.toolbar.config = settings.editing_toolbar.clone();
        self.ribbon_order.clone_from(&settings.ribbon_order);
        self.set_outline(cx);
        self.set_footnotes(cx);
        self.set_tags(cx);
        self.refresh_unlinked(false, cx);
        self.set_properties(cx);
        // Notes opened before the file was read, like the one the app was
        // started on, take the mode from it too.
        self.apply_editor_mode(settings.editor_mode, cx);
        self.apply_editor_options(settings.editor_options(), cx);
        self.link_format = settings.link_format;
        self.use_wikilinks = settings.use_wikilinks;
        self.session.set_update_links(settings.update_links);
        self.apply_font_size(settings.font_size, cx);
        self.interface_font.clone_from(&settings.interface_font);
        self.text_font.clone_from(&settings.text_font);
        self.monospace_font.clone_from(&settings.monospace_font);
        self.refresh_code_font(cx);
        self.apply_all_file_types(settings.all_file_types, cx);
        self.apply_properties_hidden(settings.properties_hidden, cx);
        self.apply_line_settings(settings.strict_line_breaks, settings.indent_visual_width, cx);
        self.apply_convert_pasted_html(settings.convert_pasted_html, cx);
        self.apply_vim_keys(settings.vim_keys, cx);
        self.apply_inline_title(settings.inline_title, cx);
        olivin_ui::set_accent(settings.accent, cx);
        self.sync_note_settings(cx);
        self.sidebar.update(cx, |sidebar, cx| sidebar.set_sort(settings.tree_sort, self.session.vault().root(), cx));
        let load_web_pictures = settings.load_web_pictures;
        self.apply_search_settings(&settings.search, cx);
        self.settings_base = settings::to_json(&settings);
        let agents_changed = self.settings.as_ref().is_none_or(|(_, old)| old.agent_window != settings.agent_window);
        let terminal_changed = self.terminal_restore() != settings.terminal_restore
            || self.terminal_restore_lines() != settings.terminal_restore_lines;
        self.settings = Some((file, settings));
        if terminal_changed && !self.terminals.borrow().is_empty() {
            self.terminal_settings_changed(cx);
        }
        if agents_changed {
            // An agent turned off in another window closes its conversations here too.
            self.agent_setting_changed_elsewhere();
            if self.agents_on() {
                self.find_agents(cx);
            }
        }
        self.refresh_terminal_fonts(cx);
        self.set_web_pictures_enabled(load_web_pictures, cx);
        self.reload_web_history(cx);
        self.show_mentions(cx);
        for feature in settings::Feature::ALL {
            self.feature_settings_changed(feature, cx);
        }
        cx.notify();
    }

    /// The stored object of a feature changed (or was read): tells the feature's file.
    fn feature_settings_changed(&mut self, feature: settings::Feature, cx: &mut Context<Self>) {
        match feature {
            settings::Feature::Kanban => self.kanban_settings_changed(cx),
            settings::Feature::Tasks | settings::Feature::TaskNotes => self.tasks_changed(&[], true, cx),
            settings::Feature::Pdf => self.pdf_settings_changed(cx),
            settings::Feature::Notifications => {}
        }
    }

    /// Whether the header of a tab is drawn; the settings file says, the default is yes.
    fn tab_header_shown(&self) -> bool {
        self.settings.as_ref().is_none_or(|(_, settings)| settings.tab_header)
    }

    /// Whether the ribbon is drawn; the settings file says, the default is yes.
    fn ribbon_shown(&self) -> bool {
        !self.toolbar_focused() && self.settings.as_ref().is_none_or(|(_, settings)| settings.ribbon)
    }

    fn ribbon_button_shown(&self, name: &str) -> bool {
        self.ribbon_shown() && self.settings.as_ref().is_none_or(|(_, settings)| !settings.ribbon_hidden.contains(name))
    }

    fn focus_new_tabs(&self) -> bool {
        self.settings.as_ref().is_none_or(|(_, settings)| settings.focus_new_tabs)
    }

    /// Writes the workspace's current settings, keeping the hotkeys it read.
    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let Some((file, settings)) = &mut self.settings else { return };
        settings.theme = theme_mode(cx);
        settings.accent = olivin_ui::accent(cx);
        settings.link_format = self.link_format;
        settings.use_wikilinks = self.use_wikilinks;
        settings.update_links = self.session.update_links();
        settings.font_size = self.font_size;
        settings.interface_font.clone_from(&self.interface_font);
        settings.text_font.clone_from(&self.text_font);
        settings.monospace_font.clone_from(&self.monospace_font);
        settings.all_file_types = self.session.all_file_types;
        settings.properties_hidden = self.properties_hidden;
        settings.indent_visual_width = self.indent_visual_width;
        settings.strict_line_breaks = self.strict_line_breaks;
        settings.vim_keys = self.vim_keys;
        settings.convert_pasted_html = self.convert_pasted_html;
        settings.file_icons = crate::file_icons(cx);
        settings.editing_toolbar = self.toolbar.config.clone();
        settings.inline_title = self.inline_title;
        settings.editor_mode = self.editor_mode;
        settings.set_editor_options(self.editor_options);
        settings.sidebar_width = self.sidebar_width;
        settings.links_width = self.links_width;
        settings.right_tab = self.right_tab;
        settings.ribbon_order.clone_from(&self.ribbon_order);
        match settings::save_changes(file, &self.settings_base, settings) {
            Ok(kept) => {
                self.settings_base = settings::to_json(settings);
                let file = file.clone();
                if let Some(kept) = kept {
                    self.report(format!("The settings file was no valid JSON; it is kept as {}", kept.display()), cx);
                }
                let saver = cx.entity_id();
                // The other windows are read after this update, when no view of theirs is borrowed.
                cx.defer(move |cx| keys::settings_saved(&file, saver, cx));
            }
            Err(error) => self.report(format!("cannot save the settings: {error}"), cx),
        }
    }

    /// Whether this window draws its chrome translucent.
    pub(crate) fn translucent(&self) -> bool {
        self.settings.as_ref().is_some_and(|(_, settings)| settings.translucent_window)
    }

    /// Steps the theme on: system, dark, light, system again.
    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let mode = match theme_mode(cx) {
            ThemeMode::System => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light | ThemeMode::Named(_) => ThemeMode::System,
        };
        olivin_ui::set_theme_mode(mode, cx);
        self.save_settings(cx);
        cx.notify();
    }

    /// Switches every note editor from Live Preview to the source to the reading
    /// view and round again, and keeps the choice for the editors of the notes opened later.
    fn toggle_editor_mode(&mut self, cx: &mut Context<Self>) {
        let mode = match self.editor_mode {
            Mode::LivePreview => Mode::Source,
            Mode::Source => Mode::Reading,
            Mode::Reading => Mode::LivePreview,
        };
        self.apply_editor_mode(mode, cx);
        self.save_settings(cx);
        cx.notify();
    }

    fn editor_mode_control(&self) -> (IconName, &'static str) {
        match self.editor_mode {
            Mode::LivePreview => (IconName::Book, "Live Preview"),
            Mode::Source => (IconName::Code, "Source mode"),
            Mode::Reading => (IconName::Eye, "Reading view"),
        }
    }

    fn click_editor_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_editor_mode(cx);
        // Typing goes on in the note, even if the chrome took the keys.
        self.focus_active(window, cx);
    }

    /// Puts every open note editor into `mode`; the ones opened later get it
    /// from [`Workspace::editor_mode`].
    fn apply_editor_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.editor_mode = mode;
        for tab in &self.tabs {
            if let TabKind::Note(view) = &tab.kind {
                view.update(cx, |view, cx| view.set_mode(mode, cx));
            }
            if let Some(title) = &tab.inline_title {
                if mode == Mode::Reading
                    && let Some(path) = tab.path()
                {
                    title.reset(path.stem(), cx);
                }
                title.set_mode(mode, cx);
            }
        }
    }

    fn apply_editor_options(&mut self, options: EditorOptions, cx: &mut Context<Self>) {
        self.editor_options = options;
        for tab in &self.tabs {
            if let TabKind::Note(view) = &tab.kind {
                view.update(cx, |view, cx| view.set_options(options, cx));
            }
        }
    }

    pub(crate) fn interface_family(&self) -> Option<SharedString> {
        settings::font_family(&self.interface_font)
    }

    /// The folder of the vault this workspace shows.
    pub(crate) fn vault_root(&self) -> &std::path::Path {
        self.session.vault().root()
    }

    fn text_family(&self) -> Option<SharedString> {
        settings::font_family(&self.text_font)
    }

    fn code_family(&self) -> Option<SharedString> {
        settings::font_family(&self.monospace_font)
    }

    fn refresh_code_font(&self, cx: &mut Context<Self>) {
        let family = self.code_family();
        let notes = self.tabs.iter().filter_map(|tab| match &tab.kind {
            TabKind::Note(editor) => Some(editor),
            _ => None,
        });
        for editor in notes.chain(self.preview_editor()).chain(self.slides.as_ref().map(|slides| &slides.editor)) {
            editor.update(cx, |editor, cx| editor.set_code_font(family.clone(), cx));
        }
        self.refresh_recovery_font(family, cx);
    }

    fn apply_all_file_types(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.session.all_file_types == show {
            return;
        }
        self.session.all_file_types = show;
        self.sidebar.update(cx, |sidebar, cx| sidebar.set_all_file_types(show, cx));
        if let Some(switcher) = &self.switcher
            && switcher.read(cx).is_quick()
        {
            let query = switcher.read(cx).query(cx);
            let matches = self.session.switcher_matches(&query, usize::MAX);
            switcher.update(cx, |switcher, cx| switcher.set_matches(matches, cx));
        }
        if let Some(view) = &self.settings_view {
            view.update(cx, |view, cx| view.sync_all_file_types(show, cx));
        }
    }

    fn note_scale(&self) -> f32 {
        self.font_size as f32 / settings::DEFAULT_FONT_SIZE as f32
    }

    fn apply_font_size(&mut self, size: u32, cx: &mut Context<Self>) {
        self.font_size = size.max(settings::MIN_FONT_SIZE);
        let scale = self.note_scale();
        for tab in &self.tabs {
            if let TabKind::Note(view) = &tab.kind {
                view.update(cx, |view, cx| view.set_scale(scale, cx));
                if let Some(title) = &tab.inline_title {
                    title.attach(view, scale, cx);
                }
            }
        }
    }

    fn apply_properties_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        self.properties_hidden = hidden;
        for tab in &self.tabs {
            if let TabKind::Note(view) = &tab.kind {
                view.update(cx, |view, cx| view.set_properties_hidden(hidden, cx));
            }
        }
    }

    /// Asks the window for this background, unless that is the one it has.
    fn set_background(&mut self, appearance: gpui::WindowBackgroundAppearance, window: &mut Window) {
        if self.background == Some(appearance) {
            return;
        }
        self.background = Some(appearance);
        window.set_background_appearance(appearance);
        #[cfg(test)]
        {
            self.background_requests += 1;
        }
    }

    /// Gives every open note the strict line breaks and the width of a tab.
    fn apply_line_settings(&mut self, strict: bool, width: u8, cx: &mut Context<Self>) {
        self.strict_line_breaks = strict;
        self.indent_visual_width = width.max(settings::MIN_INDENT_WIDTH);
        let width = self.indent_visual_width;
        for tab in &self.tabs {
            if let TabKind::Note(view) = &tab.kind {
                view.update(cx, |view, cx| {
                    view.set_strict_line_breaks(strict, cx);
                    view.set_tab_width(width, cx);
                });
            }
        }
    }

    /// Gives every open note the Vim keys, or takes them away.
    fn apply_vim_keys(&mut self, on: bool, cx: &mut Context<Self>) {
        self.vim_keys = on;
        for tab in &self.tabs {
            if let TabKind::Note(view) = &tab.kind {
                view.update(cx, |view, cx| view.set_vim_keys(on, cx));
            }
        }
    }

    /// Gives every open note the reader of the clipboard's HTML, or takes it away.
    fn apply_convert_pasted_html(&mut self, on: bool, cx: &mut Context<Self>) {
        self.convert_pasted_html = on;
        let source = self.html_source(cx);
        for tab in &self.tabs {
            if let TabKind::Note(view) = &tab.kind {
                view.update(cx, |view, cx| view.set_html_paste(source.clone(), cx));
            }
        }
    }

    /// The reader of the clipboard's HTML, when the setting asks for it and a
    /// host installed one.
    fn html_source(&self, cx: &App) -> Option<olivin_editor::HtmlSource> {
        if self.convert_pasted_html { crate::html_paste(cx) } else { None }
    }

    fn new_link(&self) -> NewLink<'static> {
        NewLink {
            format: self.link_format,
            style: if self.use_wikilinks { LinkStyle::Wiki } else { LinkStyle::Markdown },
            ..NewLink::default()
        }
    }

    fn clipboard_link(&self) -> NewLink<'static> {
        let mut link = self.new_link();
        if link.format == LinkFormat::Relative {
            link.format = LinkFormat::Absolute;
        }
        link
    }

    fn sync_note_settings(&self, cx: &mut Context<Self>) {
        let Some(view) = &self.settings_view else { return };
        let settings = self.current_settings(cx);
        view.update(cx, |view, cx| view.sync_note_settings(&settings, cx));
    }

    /// Whether the active tab is a note, whose editing mode the view header switches.
    fn note_shown(&self) -> bool {
        matches!(self.active.and_then(|index| self.tabs.get(index)), Some(Tab { kind: TabKind::Note(_), .. }))
    }

    /// Puts the file tree back in place of the search panel.
    fn show_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(PanelKind::Files, window, cx);
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(false, window, cx);
    }

    fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(true, window, cx);
    }

    /// Moves one place back or forward, stepping past the files that are gone.
    fn navigate(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut place = None;
        loop {
            let next = {
                let step = if forward { self.history.forward() } else { self.history.back() };
                step.cloned()
            };
            let Some(next) = next else { break };
            if self.target_exists(&next) {
                place = Some(next);
                break;
            }
        }
        let Some(target) = place else { return };
        self.history_hold = true;
        self.show_target(target, window, cx);
        self.history_hold = false;
    }

    /// Whether the place `target` names can still be shown.
    fn target_exists(&self, target: &Target) -> bool {
        match target {
            Target::Graph | Target::Web(_) | Target::Panel(_) => true,
            Target::Empty => false,
            Target::Terminal(id) => self.terminal_exists(*id),
            Target::Agent(_) | Target::Tasks(_) => self.tab_of(target).is_some(),
            Target::Git(_) => self.git_enabled(),
            Target::File(path) => {
                let entries = self.session.entries();
                entries
                    .binary_search_by(|entry| entry.path.cmp(path))
                    .ok()
                    .and_then(|index| entries.get(index))
                    .is_some_and(|entry| !entry.is_dir)
            }
        }
    }

    /// Shows the tab of `target`, opening it again when it was closed.
    fn show_target(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            Target::File(path) => self.open_path(&path, window, cx),
            Target::Graph => self.open_graph(window, cx),
            Target::Web(address) => self.show_web(&address, window, cx),
            Target::Terminal(_) | Target::Agent(_) | Target::Tasks(_) => {
                if let Some(index) = self.tab_of(&target) {
                    self.activate(index, window, cx);
                }
            }
            Target::Panel(panel) => self.show_panel(panel, window, cx),
            Target::Git(target) => self.open_git_target(target, window, cx),
            Target::Empty => {}
        }
    }

    /// The pieces of the breadcrumb of the active tab.
    #[cfg(test)]
    fn crumbs(&self) -> Vec<(Crumb, String)> {
        match self.active.and_then(|index| self.tabs.get(index)) {
            Some(tab) => crumbs(&tab.target),
            None => Vec::new(),
        }
    }

    /// What the status box says: the last message first, then what the view holds.
    fn status_entries(&self, cx: &App) -> Vec<(String, bool)> {
        let mut entries: Vec<(String, bool)> = self.status.iter().map(|message| (message.clone(), true)).collect();
        entries.extend(self.task_status(cx).map(|status| (status, false)));
        let Some(tab) = self.active.and_then(|index| self.tabs.get(index)) else { return entries };
        match &tab.kind {
            TabKind::Note(view) => {
                let backlinks = tab.path().map_or(0, |path| self.session.index().backlinks(path).len());
                entries.push((format!("{backlinks} backlinks"), false));
                let counts = self.counts.borrow_mut().entries(view.entity_id(), tab.save.edits, view.read(cx));
                entries.extend(counts.into_iter().map(|count| (count, false)));
            }
            TabKind::Canvas(view) => entries.push((format!("{} cards", view.read(cx).doc().nodes.len()), false)),
            TabKind::Graph(_) => {
                let (nodes, links) = self.graph_counts;
                entries.push((format!("{nodes} nodes"), false));
                entries.push((format!("{links} links"), false));
            }
            TabKind::Base(base) => {
                if let Some(result) = base.result.as_ref().filter(|_| base.current().is_some())
                    && let Some(problem) = result.problems.first()
                {
                    entries.push((
                        format!("{} problems: {}: {}", result.problems.len(), problem.place, problem.message),
                        true,
                    ));
                }
            }
            TabKind::Web(_)
            | TabKind::Terminal(_)
            | TabKind::Agent(_)
            | TabKind::Panel(_)
            | TabKind::Empty
            | TabKind::Kanban(_)
            | TabKind::Tasks(_)
            | TabKind::Git(_)
            | TabKind::File(_)
            | TabKind::Widget(_)
            | TabKind::Parked => {}
        }
        entries
    }

    fn ordered_ribbon(&self) -> impl Iterator<Item = &'static str> + Clone + '_ {
        self.ribbon_order.iter().copied().chain(
            settings::RIBBON_BUTTONS
                .into_iter()
                .map(|(name, _, _)| name)
                .filter(|name| !self.ribbon_order.contains(name)),
        )
    }

    fn move_ribbon(&mut self, name: &'static str, before: Option<&'static str>, cx: &mut Context<Self>) {
        if before == Some(name) {
            return;
        }
        let mut order: Vec<_> = self.ordered_ribbon().filter(|other| *other != name).collect();
        let place = before.and_then(|before| order.iter().position(|other| *other == before)).unwrap_or(order.len());
        order.insert(place, name);
        self.ribbon_order = order;
        self.save_settings(cx);
        cx.notify();
    }

    /// The ribbon's buttons share the same press and drag lifecycle as dock icons.
    fn ribbon(&self, cx: &mut Context<Self>) -> AnyElement {
        use tab_drag::Hit;

        let theme = theme(cx).clone();
        let mut names: Vec<&'static str> =
            self.ordered_ribbon().filter(|name| *name != AGENT_RIBBON.0 && self.ribbon_button_shown(name)).collect();
        // shortcut: the agent button stands before the theme button and cannot be hidden on its own;
        // give it a row in RIBBON_BUTTONS when users ask to hide or move it for good.
        if self.agents_on() {
            let at = names.iter().position(|name| *name == "theme").unwrap_or(names.len());
            names.insert(at, AGENT_RIBBON.0);
        }
        let last = names.last().copied();
        let ribbon = div()
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .py(px(FLOAT_GAP))
            .gap_2()
            .bg(crate::chrome_color(theme.surface, cx))
            .border_r_1()
            .border_color(theme.border);
        let ribbon = names.into_iter().fold(ribbon, |ribbon, name| {
            let Some((_, id, title)) =
                settings::RIBBON_BUTTONS.into_iter().chain([AGENT_RIBBON]).find(|(known, _, _)| name == *known)
            else {
                return ribbon;
            };
            let image = match name {
                "switcher" => IconName::GoToFile,
                "graph" => IconName::RepoForked,
                "whiteboard" => IconName::Layout,
                "web-viewer" => IconName::Globe,
                "terminal" => IconName::Terminal,
                "agent" => IconName::Robot,
                _ => IconName::ColorMode,
            };
            let title = if name == "theme" { format!("Theme: {}", mode_name(&theme_mode(cx))) } else { title.into() };
            let button = ribbon_button(id, image, title, &theme)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, _| {
                        this.tab_drag.press_ribbon(name, event.position);
                    }),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !this.tab_drag.allow_click() {
                        return;
                    }
                    match name {
                        "switcher" => this.toggle_switcher(window, cx),
                        "graph" => this.open_graph(window, cx),
                        "whiteboard" => this.create_canvas(None, "Untitled", window, cx),
                        "web-viewer" => {
                            this.push_web("", window, cx);
                            this.focus_web_address(window, cx);
                        }
                        "terminal" => this.open_terminal(window, cx),
                        "agent" => this.open_agent(window, cx),
                        "theme" => this.toggle_theme(cx),
                        _ => {}
                    }
                }));
            ribbon
                .when(name == "theme" && last == Some(name), |ribbon| ribbon.child(div().flex_1()))
                .child(self.tab_drag.track(Hit::RibbonIcon(name), div().flex_none().child(button)))
        });
        self.tab_drag
            .track(Hit::Ribbon, div().flex_none().w(px(RIBBON_WIDTH)).h_full().child(ribbon))
            .into_any_element()
    }

    /// The window header: panels, tabs and caption controls.
    fn header(&self, widths: &[f32], window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        let links_shown = self.dock_shown(Side::Right);
        let links = chrome_icon_button(
            "links-toggle",
            IconName::LayoutSidebarRight,
            &theme,
            if links_shown { theme.accent_text } else { theme.text_muted },
            theme.text,
        )
        .on_click(cx.listener(|this, _, window, cx| this.toggle_links(window, cx)));
        let left =
            self.dock_top(Side::Left).and_then(|row| self.dock_strip(Side::Left, row, cx)).unwrap_or_else(|| {
                div().child(
                    chrome_icon_button("left-dock-toggle", IconName::Files, &theme, theme.text_muted, theme.text)
                        .tooltip(olivin_ui::tooltip("Show left dock"))
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_dock(Side::Left, window, cx))),
                )
            });
        let right =
            self.dock_top(Side::Right).filter(|_| links_shown).and_then(|row| self.dock_strip(Side::Right, row, cx));
        let title = self.title_bar.layout(window);
        let ribbon = if self.ribbon_shown() { RIBBON_WIDTH } else { 0. };
        let right_panel = if links_shown { self.fitted_width(Side::Right) + SPLITTER_WIDTH } else { 0. };
        let right_content =
            2. * CHROME_BUTTON_SIZE + if title.captions { CAPTION_GAP + CAPTION_WIDTH } else { FLOAT_GAP };
        let right_width =
            right_panel.max(right_content + if links_shown { self.dock_header_width(Side::Right) } else { 0. });
        let left_panel = ribbon + self.left_width();
        let menu = self.title_bar.app_button(&theme);
        let menu_width = if menu.is_some() { CHROME_BUTTON_SIZE + 4. } else { 0. };
        let left_width = left_panel.max(FLOAT_GAP + title.left_inset + menu_width + self.dock_header_width(Side::Left));
        let drag = |space| self.title_bar.drag_area(space);

        let content = self
            .title_bar
            .content(window)
            .child(named(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .flex_none()
                    .h_full()
                    .w(px(left_width))
                    .pl(px(FLOAT_GAP + title.left_inset))
                    .children(menu)
                    .child(left)
                    .child(named(drag(div().flex_1().h_full()), "header-drag")),
                "header-left",
            ))
            .child(self.group_strips(widths, right_width - right_panel + left_width - left_panel, cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .w(px(right_width))
                    .h_full()
                    .items_center()
                    .children(right)
                    .child(drag(div().flex_1().h_full()))
                    .child(self.alerts_button(&theme, window, cx))
                    .child(links)
                    .when_else(
                        title.captions,
                        |right| right.child(self.title_bar.captions(window, &theme).ml(px(CAPTION_GAP))),
                        |right| right.pr(px(FLOAT_GAP)),
                    ),
            );
        self.title_bar.strip(&theme).bg(crate::chrome_color(theme.tab_strip, cx)).child(content).into_any_element()
    }

    /// The line between a panel and the document, 9 wide: the border line and
    /// 4 on each side of it that also take the pointer.
    fn splitter(&self, panel: Splitter, name: impl Into<String>, cx: &mut Context<Self>) -> AnyElement {
        let name = name.into();
        let theme = theme(cx).clone();
        let (accent, border) = (theme.accent, theme.border);
        let dragging = self.splitter_drag.is_some_and(|drag| drag.panel == panel);
        let row = matches!(panel, Splitter::GroupRow(_) | Splitter::Nested(_, true) | Splitter::DockRow(..));
        let bar = move |line: Div, thickness| {
            if row { line.h(px(thickness)).w_full() } else { line.w(px(thickness)).h_full() }
        };
        let group = SharedString::from(format!("{name}-line"));

        named(
            div()
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .map(|line| bar(line, SPLITTER_WIDTH))
                .cursor(if row { gpui::CursorStyle::ResizeUpDown } else { gpui::CursorStyle::ResizeLeftRight })
                .group(group.clone()),
            name,
        )
        .child(
            bar(div(), 1.)
                .bg(border)
                .group_hover(group, move |line| if row { line.h(px(3.)) } else { line.w(px(3.)) }.bg(accent))
                .when(dragging, move |line| bar(line, 3.).bg(accent)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, _| {
                let position = if row { event.position.y } else { event.position.x };
                this.begin_splitter_drag(panel, f32::from(position), window);
            }),
        )
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            if event.click_count() == 2 {
                this.reset_splitter(panel, window, cx);
            }
        }))
        .into_any_element()
    }

    /// The line above the document: back and forward, and where the user is.
    fn view_header(&self, tab: Option<&Tab>, focused: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(Tab { kind: TabKind::Web(web), .. }) = tab {
            return web.header(window, cx);
        }
        if !self.tab_header_shown() {
            // No header: the document takes its place, and the pane carries the chrome's focus.
            return div().into_any_element();
        }
        let theme = theme(cx).clone();
        let back_colour = if self.history.can_back() { theme.text_muted } else { theme.text_faint };
        let forward_colour = if self.history.can_forward() { theme.text_muted } else { theme.text_faint };
        let back = chrome_icon_button("nav-back", IconName::ArrowLeft, &theme, back_colour, theme.text)
            .on_click(cx.listener(|this, _, window, cx| this.go_back(window, cx)));
        let forward = chrome_icon_button("nav-forward", IconName::ArrowRight, &theme, forward_colour, theme.text)
            .on_click(cx.listener(|this, _, window, cx| this.go_forward(window, cx)));
        let crumbs: Vec<AnyElement> = tab
            .map_or_else(Vec::new, |tab| crumbs(&tab.target))
            .into_iter()
            .map(|(crumb, text)| {
                let colour = match crumb {
                    Crumb::Folder => theme.text_muted,
                    Crumb::Separator => theme.text_faint,
                    Crumb::Name => theme.text,
                };
                div().flex_none().text_color(colour).child(text).into_any_element()
            })
            .collect();
        let mode = self.editor_mode_control();
        let note = matches!(tab, Some(Tab { kind: TabKind::Note(_), .. }));
        let mode_button = note.then(|| {
            chrome_icon_button("editor-mode", mode.0, &theme, theme.text_muted, theme.text)
                .tooltip(olivin_ui::tooltip(mode.1))
                .on_click(cx.listener(|this, _, window, cx| this.click_editor_mode(window, cx)))
                .into_any_element()
        });

        div()
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .h(px(VIEW_HEADER_HEIGHT))
            .w_full()
            .bg(theme.background)
            .when(!self.groups.is_split(), |header| header.track_focus(&self.chrome))
            .child(
                div().flex().flex_row().items_center().gap_1().w(px(60.)).pl(px(FLOAT_GAP)).child(back).child(forward),
            )
            .child(
                named(
                    div().flex().flex_1().items_center().justify_center().gap_1().min_w(px(0.)).overflow_hidden(),
                    "breadcrumb",
                )
                .children(crumbs),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .w(px(60.))
                    .flex_shrink_0()
                    .pr(px(FLOAT_GAP))
                    .children(note.then(|| self.note_menu_button(focused, cx)))
                    .children(self.kanban_header_button(tab, cx))
                    .children(mode_button),
            )
            .into_any_element()
    }

    fn status_mode(&self) -> Option<&'static str> {
        let tab = self.active.and_then(|index| self.tabs.get(index))?;
        (matches!(tab.kind, TabKind::Note(_))
            && self.settings.as_ref().is_some_and(|(_, settings)| settings.mode_in_status))
        .then(|| self.editor_mode_control().1)
    }

    /// The Vim mode of the active note, while it takes Vim keys.
    fn status_vim_mode(&self, cx: &App) -> Option<&'static str> {
        let tab = self.active.and_then(|index| self.tabs.get(index))?;
        let TabKind::Note(view) = &tab.kind else { return None };
        view.read(cx).vim_mode().map(|mode| match mode {
            VimMode::Normal => "NORMAL",
            VimMode::Insert => "INSERT",
            VimMode::Visual => "VISUAL",
            VimMode::VisualLine => "V-LINE",
        })
    }

    /// What the active tab holds. Keep the box outside a native page's bounds.
    fn status_box(&self, footer: bool, height: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = theme(cx).clone();
        let entries: Vec<AnyElement> = self
            .status_entries(cx)
            .into_iter()
            .map(|(text, message)| {
                div()
                    .flex_none()
                    .text_color(if message { theme.text } else { theme.text_muted })
                    .child(text)
                    .into_any_element()
            })
            .collect();

        let mode = self.status_mode().map(|label| {
            named(div(), "status-mode")
                .flex_none()
                .cursor_pointer()
                .text_color(theme.text_muted)
                .hover(|style| style.text_color(theme.text))
                .child(label)
                .on_click(cx.listener(|this, _, window, cx| this.click_editor_mode(window, cx)))
        });
        let vim = self
            .status_vim_mode(cx)
            .map(|label| named(div(), "status-vim-mode").flex_none().text_color(theme.text_muted).child(label));
        let git = self.git_status_button(cx);
        let recorder = self.recorder_status(cx);
        if footer && entries.is_empty() && mode.is_none() && vim.is_none() && git.is_none() && recorder.is_none() {
            return None;
        }
        Some(
            named(
                div()
                    .when(footer, |status| status.flex_none().h(px(height)).justify_end())
                    .when(!footer, |status| status.absolute().bottom(px(0.)).right(px(0.)))
                    .flex()
                    .items_center()
                    .gap_3()
                    .py(px(4.))
                    .px(px(10.))
                    .bg(crate::chrome_color(theme.surface, cx))
                    .border_t_1()
                    .border_l_1()
                    .border_color(theme.border)
                    .rounded_tl(RADIUS_M)
                    .text_size(FONT_UI_SMALLER),
                "status",
            )
            .children(entries)
            .children(self.toolbar_status(cx))
            .children(mode)
            .children(vim)
            .children(git)
            .children(recorder)
            .into_any_element(),
        )
    }

    /// Gives the keys back to the active tab, or to the chrome when there is none.
    fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = match self.active.and_then(|index| self.tabs.get(index)) {
            Some(Tab { kind: TabKind::Note(view), .. }) => view.focus_handle(cx),
            Some(Tab { kind: TabKind::Canvas(view), .. }) => view.focus_handle(cx),
            Some(Tab { kind: TabKind::Graph(view), .. }) => view.focus_handle(cx),
            Some(Tab { kind: TabKind::Terminal(view), .. }) => view.focus_handle(cx),
            Some(Tab { kind: TabKind::Agent(view), .. }) => view.read(cx).input().focus_handle(cx),
            Some(Tab { kind: TabKind::Base(base), .. }) => base.view.focus_handle(cx),
            Some(Tab { kind: TabKind::Kanban(view), .. }) => view.focus_handle(cx),
            Some(Tab { kind: TabKind::Tasks(tab), .. }) => task_tab::focus(tab, cx),
            Some(Tab {
                kind:
                    TabKind::Web(_)
                    | TabKind::Git(_)
                    | TabKind::Panel(_)
                    | TabKind::Empty
                    | TabKind::File(_)
                    | TabKind::Widget(_)
                    | TabKind::Parked,
                ..
            })
            | None => self.chrome.clone(),
        };
        window.focus(&handle);
    }

    /// Opens the quick switcher, or closes it when it is already open.
    fn toggle_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.is_some() {
            return self.dismiss_modal(window, cx);
        }
        self.palette = None;
        self.put_theme_back(cx);
        let switcher = cx.new(Switcher::new);
        cx.subscribe_in(&switcher, window, |this, _, event: &SwitcherEvent, window, cx| {
            this.switcher_event(event, window, cx);
        })
        .detach();
        let handle = switcher.read(cx).focus_handle(cx);
        self.switcher = Some(switcher);
        window.focus(&handle);
        cx.notify();
    }

    /// Takes the modal off the screen and gives the keys back to the active tab.
    fn dismiss_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = self.toolbar.dialog.take();
        let assistant = self.toolbar.assistant.close();
        let switcher = self.switcher.take();
        let layouts = self.layouts.picker.take();
        let pdf_export = self.pdf_export.take();
        let property_rename = self.property_rename.dialog.take();
        let tag_rename = self.tag_rename.dialog.take();
        let spelling = self.spelling.dialog.take();
        let move_file = self.move_file.take();
        let delete_file = self.delete_file.take();
        let import_dialog = self.import_dialog.take();
        let close_question = self.close_question.take();
        let about = self.about.take();
        let web_history = self.web_history_view.take();
        let board_picker = self.board_picker.take();
        let git_dialog = self.git.dialog().is_some();
        self.close_git_dialog(window, cx);
        // A theme under the mark of the picker was only shown: leaving it any
        // way but enter puts back the one that was there.
        let theme_previewed = self.put_theme_back(cx);
        if self.palette.take().is_none()
            && !theme_previewed
            && dialog.is_none()
            && assistant.is_none()
            && switcher.is_none()
            && layouts.is_none()
            && pdf_export.is_none()
            && property_rename.is_none()
            && tag_rename.is_none()
            && spelling.is_none()
            && move_file.is_none()
            && delete_file.is_none()
            && import_dialog.is_none()
            && close_question.is_none()
            && about.is_none()
            && web_history.is_none()
            && board_picker.is_none()
            && !git_dialog
        {
            return;
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Closes the theme picker, if it is open, and puts back the theme it was
    /// only previewing. `true` when it was open.
    fn put_theme_back(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(picker) = self.theme_picker.take() else {
            return false;
        };
        olivin_ui::set_theme_mode(picker.read(cx).origin(), cx);
        true
    }

    fn switcher_event(&mut self, event: &SwitcherEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SwitcherEvent::Query(text) => {
                let matches = self.session.switcher_matches(text, usize::MAX);
                if let Some(switcher) = self.switcher.clone() {
                    switcher.update(cx, |switcher, cx| switcher.set_matches(matches, cx));
                }
            }
            SwitcherEvent::Open(path) => {
                let path = path.clone();
                self.dismiss_modal(window, cx);
                self.open_path(&path, window, cx);
            }
            SwitcherEvent::OpenRight(path) => {
                self.dismiss_modal(window, cx);
                self.open_file(path, true, window, cx);
            }
            SwitcherEvent::Create(name) => {
                let name = name.clone();
                self.dismiss_modal(window, cx);
                match self.session.create_note(None, &name) {
                    Ok(path) => self.opened(path, cx, window),
                    Err(error) => self.report(format!("cannot create {name}: {error}"), cx),
                }
            }
            SwitcherEvent::Dismiss => self.dismiss_modal(window, cx),
        }
    }

    /// Opens the theme picker, or takes it off the screen when it is open.
    fn toggle_theme_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.theme_picker.is_some() {
            return self.dismiss_modal(window, cx);
        }
        self.switcher = None;
        self.palette = None;
        let picker = cx.new(|cx| ThemePicker::new(olivin_ui::theme_mode(cx), cx));
        cx.subscribe_in(&picker, window, |this, _, event: &ThemePickerEvent, window, cx| {
            this.theme_picker_event(event, window, cx);
        })
        .detach();
        let handle = picker.focus_handle(cx);
        self.theme_picker = Some(picker);
        window.focus(&handle);
        cx.notify();
    }

    /// Shows the theme under the mark, keeps it on enter, and leaves the
    /// settings alone when there is no enter: a preview is a look, not a choice.
    fn theme_picker_event(&mut self, event: &ThemePickerEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ThemePickerEvent::Query(text) => {
                if let Some(picker) = self.theme_picker.clone() {
                    let rows = theme_picker::rows(text, cx);
                    picker.update(cx, |picker, cx| picker.set_rows(rows, cx));
                }
            }
            ThemePickerEvent::Preview(mode) => {
                olivin_ui::set_theme_mode(mode.clone(), cx);
                cx.notify();
            }
            // `dismiss_modal` puts the theme of the start back first, so the
            // kept one is set after it.
            ThemePickerEvent::Keep(mode) => {
                self.dismiss_modal(window, cx);
                olivin_ui::set_theme_mode(mode.clone(), cx);
                self.save_settings(cx);
            }
            ThemePickerEvent::Dismiss => self.dismiss_modal(window, cx),
        }
    }

    fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            return self.dismiss_modal(window, cx);
        }
        self.switcher = None;
        self.put_theme_back(cx);
        let palette = cx.new(Palette::new);
        cx.subscribe_in(&palette, window, |this, _, event: &PaletteEvent, window, cx| {
            this.palette_event(event, window, cx);
        })
        .detach();
        let handle = palette.focus_handle(cx);
        self.palette = Some(palette);
        window.focus(&handle);
        cx.notify();
    }

    fn palette_event(&mut self, event: &PaletteEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PaletteEvent::Query(text) => {
                if let Some(palette) = self.palette.clone() {
                    let mut rows = palette::rows(text, &self.palette_recent, cx);
                    // The agent commands are there only while an agent is on; `agent:open` leads to the switch.
                    if !self.agents_on() {
                        rows.retain(|row| !row.id.starts_with("agent:") || row.id == "agent:open");
                    }
                    palette.update(cx, |palette, cx| palette.set_rows(rows, cx));
                }
            }
            PaletteEvent::Run(id) => {
                self.dismiss_modal(window, cx);
                self.run_command(id, window, cx);
            }
            PaletteEvent::Dismiss => self.dismiss_modal(window, cx),
        }
    }

    /// Opens the settings over the workspace, or closes them when they are open.
    fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_view.is_some() {
            self.close_settings(window, cx);
        } else {
            self.open_settings(window, cx);
        }
    }

    fn open_git_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_view.is_none() {
            self.open_settings(window, cx);
        }
        if let Some(view) = &self.settings_view {
            view.update(cx, |view, cx| view.open(Section::Git, window, cx));
        }
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher = None;
        self.palette = None;
        let (mentions_in_note, hotkeys) = self
            .settings
            .as_ref()
            .map(|(_, settings)| (settings.mentions_in_note, settings.hotkeys.clone()))
            .unwrap_or((true, Default::default()));
        let page_preview = self.preview_enabled();
        let flags =
            self.settings.as_ref().map(|(_, settings)| (settings.confirm_delete, settings.tab_header, settings.ribbon));
        let (confirm_delete, tab_header, ribbon) = flags.unwrap_or((false, true, true));
        #[cfg(not(test))]
        let data_dir = dirs::data_dir();
        #[cfg(test)]
        let data_dir = self.settings.as_ref().and_then(|(file, _)| file.parent().map(PathBuf::from));
        let (agent_window, agent_programs) = self.agent_settings_initial();
        let initial = Initial {
            search: self.settings.as_ref().map(|(_, settings)| settings.search.clone()).unwrap_or_default(),
            ocr_dir: data_dir.map(|dir| dir.join("olivin").join("ocr")),
            editor_mode: self.editor_mode,
            editor_options: self.editor_options,
            mentions_in_note,
            page_preview,
            load_web_pictures: self.web_pictures_enabled(),
            web_viewer_links: self.web_links_enabled(),
            web_history: self.history_kept(),
            web_history_clear_end: self.web_setting(|settings| settings.web_history_clear_end, false),
            web_save_pictures: self.web_setting(|settings| settings.web_save_pictures, false),
            web_save_folder: self.web_setting(|settings| settings.web_save_folder.clone(), String::new()),
            web_adblock: self.web_setting(|settings| settings.web_adblock, true),
            web_adblock_lists: self.web_setting(|settings| settings.web_adblock_lists.clone(), String::new()),
            web_adblock_rules: self.web_setting(|settings| settings.web_adblock_rules.clone(), String::new()),
            web_adblock_allowed: self.web_setting(|settings| settings.web_adblock_allowed.clone(), String::new()),
            confirm_delete,
            tab_header,
            ribbon,
            translucent_window: self.settings.as_ref().is_some_and(|(_, settings)| settings.translucent_window),
            startup_notice: self.settings.as_ref().is_some_and(|(_, settings)| settings.startup_notice),
            max_background_widgets: self.max_background_widgets(),
            startup_time: self.startup_time.map(crate::root::StartupTime::line),
            ribbon_hidden: self
                .settings
                .as_ref()
                .map(|(_, settings)| settings.ribbon_hidden.clone())
                .unwrap_or_default(),
            mode_in_status: self.settings.as_ref().is_some_and(|(_, settings)| settings.mode_in_status),
            file_icons: crate::file_icons(cx),
            editing_toolbar: self.toolbar.config.clone(),
            inline_title: self.inline_title,
            focus_new_tabs: self.focus_new_tabs(),
            theme: theme_mode(cx),
            link_format: self.link_format,
            window_frame: self
                .settings
                .as_ref()
                .map_or(settings::WindowFrame::Custom, |(_, settings)| settings.window_frame),
            update_links: self.session.update_links(),
            use_wikilinks: self.use_wikilinks,
            font_size: self.font_size,
            interface_font: self.interface_font.clone(),
            text_font: self.text_font.clone(),
            monospace_font: self.monospace_font.clone(),
            terminal_shell: self.terminal_shell().unwrap_or_default().to_owned(),
            terminal_font_size: self.terminal_font_size(),
            terminal_restore: self.terminal_restore(),
            terminal_restore_lines: self.terminal_restore_lines(),
            terminal_sessions: self.terminal_sessions().name().to_owned(),
            all_file_types: self.session.all_file_types,
            properties_hidden: self.properties_hidden,
            strict_line_breaks: self.strict_line_breaks,
            convert_pasted_html: self.convert_pasted_html,
            vim_keys: self.vim_keys,
            indent_visual_width: self.indent_visual_width,
            deleted_files: self.settings.as_ref().map_or(Trash::Vault, |(_, settings)| settings.deleted_files),
            config: self.session.config().clone(),
            git_branch: self.git.branch(),
            git_origin: self.git.origin().to_owned(),
            features: self.settings.as_ref().map(|(_, settings)| settings.features()).unwrap_or_default(),
            hotkeys,
            agents: self.agents_file().map(|file| AgentsInitial {
                file: file.to_path_buf(),
                port: self.agent_port(),
                error: self.agent_error().map(str::to_owned),
            }),
            agent_window,
            agent_programs,
        };
        let view = cx.new(|cx| SettingsView::new(initial, window, cx));
        cx.subscribe_in(&view, window, |this, _, event: &SettingsEvent, window, cx| {
            this.settings_event(event, window, cx);
        })
        .detach();
        window.focus(&view.read(cx).focus_handle(cx));
        self.settings_view = Some(view);
        self.refresh_git(cx);
        cx.notify();
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_view = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Applies and saves what the settings changed.
    fn settings_event(&mut self, event: &SettingsEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SettingsEvent::Close => return self.close_settings(window, cx),
            SettingsEvent::ReviewTaskNotesFiles => {
                self.close_settings(window, cx);
                self.preview_task_type(window, cx);
                return;
            }
            SettingsEvent::ViewRecovery => return self.open_recovery(window, cx),
            SettingsEvent::ClearRecovery => return self.clear_snapshots(cx),
            SettingsEvent::GitInit => return self.run_git(git::Run::Init, cx),
            SettingsEvent::GitRemote(url) => return self.run_git(git::Run::Remote(url.clone()), cx),
            SettingsEvent::RebuildIndex => {
                if !self.save_before_leaving(cx) || self.tabs.iter().any(|tab| tab.save.dirty) {
                    return;
                }
                self.close_settings(window, cx);
                cx.emit(WorkspaceEvent::ReloadVault);
                return;
            }
            SettingsEvent::AgentWindow(stored) => self.set_agent_window(stored.clone(), window, cx),
            SettingsEvent::AgentsToggled => {
                agent_api::notify_agents_switch(cx);
                return;
            }
            SettingsEvent::Search(search) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.search.clone_from(search);
                }
                self.apply_search_settings(search, cx);
            }
            SettingsEvent::EditorMode(mode) => self.apply_editor_mode(*mode, cx),
            SettingsEvent::EditorOptions(options) => self.apply_editor_options(*options, cx),
            SettingsEvent::MentionsInNote(on) => self.set_mentions_enabled(*on, cx),
            SettingsEvent::PagePreview(on) => self.set_page_preview(*on, cx),
            SettingsEvent::LoadWebPictures(on) => self.set_web_pictures_enabled(*on, cx),
            SettingsEvent::WebViewerLinks(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.web_viewer_links = *on;
                }
            }
            SettingsEvent::WebHistory(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.web_history = *on;
                }
                self.reload_web_history(cx);
            }
            SettingsEvent::WebHistoryAtEnd(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.web_history_clear_end = *on;
                }
            }
            SettingsEvent::WebSavePictures(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.web_save_pictures = *on;
                }
            }
            SettingsEvent::WebSaveFolder(folder) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.web_save_folder.clone_from(folder);
                }
            }
            SettingsEvent::WebAdblock(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.web_adblock = *on;
                }
                self.apply_web_adblock(false, cx);
            }
            SettingsEvent::WebAdblockLists(lists) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.web_adblock_lists.clone_from(lists);
                }
                self.apply_web_adblock(false, cx);
            }
            SettingsEvent::WebAdblockRules(rules) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.web_adblock_rules.clone_from(rules);
                }
                self.apply_web_adblock(false, cx);
            }
            SettingsEvent::WebAdblockAllowed(hosts) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.web_adblock_allowed.clone_from(hosts);
                }
                self.apply_web_adblock(false, cx);
            }
            SettingsEvent::WebAdblockUpdate => self.apply_web_adblock(true, cx),
            SettingsEvent::ConfirmDelete(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.confirm_delete = *on;
                }
            }
            SettingsEvent::TabHeader(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.tab_header = *on;
                }
            }
            SettingsEvent::Ribbon(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.ribbon = *on;
                }
            }
            SettingsEvent::TranslucentWindow(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.translucent_window = *on;
                }
            }
            SettingsEvent::StartupNotice(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.startup_notice = *on;
                }
            }
            SettingsEvent::MaxBackgroundWidgets(count) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.max_background_widgets = *count;
                }
            }
            SettingsEvent::ModeInStatus(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.mode_in_status = *on;
                }
            }
            SettingsEvent::Toolbar(config) => self.toolbar.config = (**config).clone(),
            SettingsEvent::FileIcons(on) => {
                cx.set_global(crate::FileIcons(*on));
                cx.refresh_windows();
            }
            SettingsEvent::InlineTitle(on) => self.apply_inline_title(*on, cx),
            SettingsEvent::FocusNewTabs(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.focus_new_tabs = *on;
                }
            }
            SettingsEvent::RibbonButton { name, shown } => {
                if let Some((_, settings)) = &mut self.settings {
                    if *shown {
                        settings.ribbon_hidden.remove(name);
                    } else {
                        settings.ribbon_hidden.insert(name);
                    }
                }
            }
            SettingsEvent::Theme(mode) => olivin_ui::set_theme_mode(mode.clone(), cx),
            SettingsEvent::LinkFormat(format) => {
                self.link_format = *format;
                self.sync_note_settings(cx);
            }
            SettingsEvent::WindowFrame(frame) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.window_frame = *frame;
                }
            }
            SettingsEvent::UpdateLinks(on) => {
                self.session.set_update_links(*on);
                self.sync_note_settings(cx);
            }
            SettingsEvent::UseWikilinks(on) => {
                self.use_wikilinks = *on;
                self.sync_note_settings(cx);
            }
            SettingsEvent::InterfaceFont(name) => {
                self.interface_font.clone_from(name);
                self.sync_font_field(FieldId::InterfaceFont, name, cx);
            }
            SettingsEvent::TextFont(name) => {
                self.text_font.clone_from(name);
                self.sync_font_field(FieldId::TextFont, name, cx);
            }
            SettingsEvent::MonospaceFont(name) => {
                self.monospace_font.clone_from(name);
                self.refresh_code_font(cx);
                self.refresh_terminal_fonts(cx);
                self.sync_font_field(FieldId::MonospaceFont, name, cx);
            }
            SettingsEvent::TerminalShell(shell) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.terminal_shell.clone_from(shell);
                }
            }
            SettingsEvent::TerminalFontSize(size) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.terminal_font_size = *size;
                }
                self.refresh_terminal_fonts(cx);
            }
            SettingsEvent::TerminalRestore(on) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.terminal_restore = *on;
                }
                self.terminal_settings_changed(cx);
            }
            SettingsEvent::TerminalRestoreLines(lines) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.terminal_restore_lines = *lines;
                }
                self.terminal_settings_changed(cx);
            }
            SettingsEvent::TerminalSessions(program) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.terminal_sessions.clone_from(program);
                }
            }
            SettingsEvent::AllFileTypes(show) => self.apply_all_file_types(*show, cx),
            SettingsEvent::FontSize(size) => {
                self.apply_font_size(*size, cx);
                self.sync_note_settings(cx);
            }
            SettingsEvent::PropertiesHidden(hidden) => {
                self.apply_properties_hidden(*hidden, cx);
                self.sync_note_settings(cx);
            }
            SettingsEvent::StrictLineBreaks(strict) => {
                self.apply_line_settings(*strict, self.indent_visual_width, cx);
                self.sync_note_settings(cx);
            }
            SettingsEvent::IndentVisualWidth(width) => {
                self.apply_line_settings(self.strict_line_breaks, *width, cx);
                self.sync_note_settings(cx);
            }
            SettingsEvent::VimKeys(on) => {
                self.apply_vim_keys(*on, cx);
                self.sync_note_settings(cx);
            }
            SettingsEvent::ConvertPastedHtml(on) => {
                self.apply_convert_pasted_html(*on, cx);
                self.sync_note_settings(cx);
            }
            SettingsEvent::Accent(hue) => olivin_ui::set_accent(*hue, cx),
            SettingsEvent::DeletedFiles(trash) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.deleted_files = *trash;
                }
            }
            SettingsEvent::Config(config) => {
                self.apply_vault_config(config.as_ref().clone(), window, cx);
            }
            SettingsEvent::Hotkeys(hotkeys) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.hotkeys = hotkeys.clone();
                }
                keys::apply_hotkeys(hotkeys, cx);
            }
            SettingsEvent::Feature(feature, values) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.feature_mut(*feature).clone_from(values);
                }
                self.feature_settings_changed(*feature, cx);
            }
        }
        self.save_settings(cx);
        cx.notify();
    }

    fn apply_vault_config(
        &mut self,
        config: olivin_vault::VaultConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let previous = self.session.config().clone();
        if let Err(error) = self.session.set_config(config) {
            if let Some(view) = &self.settings_view {
                view.update(cx, |view, cx| view.sync_git_enabled(self.git_enabled(), cx));
            }
            self.report(format!("cannot save the vault settings: {error}"), cx);
            return false;
        }
        self.vault_config_changed(&previous, window, cx);
        true
    }

    /// Reads the settings of the vault again: Git may have brought other ones.
    fn reload_vault_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.session.config().clone();
        if self.session.reload_config() {
            self.vault_config_changed(&previous, window, cx);
        }
    }

    /// Does what the difference between `previous` and the settings of the vault asks for.
    fn vault_config_changed(
        &mut self,
        previous: &olivin_vault::VaultConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let config = self.session.config();
        let excluded_changed = config.excluded != previous.excluded;
        let git_changed = config.git.on != previous.git.on;
        let interval_changed = config.git.auto_minutes != previous.git.auto_minutes;
        if let Some(view) = &self.settings_view {
            view.update(cx, |view, cx| view.sync_config(config, cx));
        }
        if excluded_changed {
            self.set_graph(cx);
            self.refresh_search(cx);
            self.refresh_unlinked(true, cx);
        }
        if git_changed {
            self.git_enabled_changed(cx);
            self.load_shown_tabs(window, cx);
            let active = self.active;
            self.sync_active_index();
            if active != self.active {
                let settings_focus = self.settings_view.as_ref().and_then(|_| window.focused(cx));
                self.update_active(window, cx);
                if let Some(focus) = settings_focus {
                    window.focus(&focus);
                }
            } else {
                self.refresh_group_bars(cx);
            }
            self.panels_changed(cx);
        }
        if git_changed || interval_changed {
            self.schedule_git(cx);
        }
        self.refresh_git(cx);
    }

    fn toggle_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.session.config().clone();
        config.git.on = !config.git.on;
        if self.apply_vault_config(config, window, cx) {
            self.report(if self.git_enabled() { "Git is on." } else { "Git is off." }, cx);
        }
    }

    fn sync_font_field(&self, field: FieldId, name: &str, cx: &mut Context<Self>) {
        if let Some(view) = &self.settings_view {
            view.update(cx, |view, cx| view.sync_field(field, name, cx));
        }
    }

    pub(crate) fn open_search(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(PanelKind::Search, window, cx);
        if let Some(panel) = &self.search {
            panel.update(cx, |panel, cx| panel.set_query(query, cx));
        }
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_shown(PanelKind::Search) {
            self.dismiss_search(window, cx);
        } else {
            self.show_panel(PanelKind::Search, window, cx);
        }
    }

    fn ensure_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<SearchPanel> {
        if let Some(panel) = &self.search {
            return panel.clone();
        }
        let panel = cx.new(|cx| SearchPanel::new(self.search_preferences(), cx));
        Self::observe_web_cover(&panel, cx);
        Self::observe_preview_rows(&panel, window, cx);
        cx.subscribe_in(&panel, window, |this, _, event: &SearchPanelEvent, window, cx| {
            this.search_event(event, window, cx);
        })
        .detach();
        panel.update(cx, |panel, cx| panel.set_index(self.session.visible_search_index(), cx));
        panel.update(cx, |panel, cx| panel.set_vault(self.vault_root(), cx));
        self.search = Some(panel.clone());
        panel
    }

    fn dismiss_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_panel(PanelKind::Search, window, cx);
    }

    fn search_event(&mut self, event: &SearchPanelEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SearchPanelEvent::Open { path, offset } => {
                let (path, offset) = (path.clone(), *offset);
                self.open_path(&path, window, cx);
                self.move_caret(&path, offset, window, cx);
            }
            // The settings file keeps the switches and the order for the next search.
            SearchPanelEvent::Preferences(preferences) => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.search_match_case = preferences.match_case;
                    settings.search_sort = preferences.sort;
                    settings.search_explain = preferences.explain;
                    settings.search_collapse = preferences.collapse;
                    settings.search_more_context = preferences.more_context;
                }
                self.refresh_query_blocks(cx);
                self.save_settings(cx);
            }
            SearchPanelEvent::CopyResults(paths) => {
                let link = self.clipboard_link();
                let mut text = String::new();
                for path in paths {
                    text.push_str("- ");
                    if self.use_wikilinks {
                        // Copied wikilink lists have always used paths from the vault folder.
                        let target = if path.kind() == FileKind::Note {
                            path.parent()
                                .and_then(|parent| parent.join(path.stem()))
                                .or_else(|| VaultPath::new(path.stem()))
                        } else {
                            None
                        };
                        text.push_str("[[");
                        text.push_str(target.as_ref().unwrap_or(path).as_str());
                        text.push_str("]]");
                    } else {
                        text.push_str(&self.session.index().link_markup(path, path, &link));
                    }
                    text.push('\n');
                }
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.report(format!("Copied {} results", paths.len()), cx);
            }
            SearchPanelEvent::Dismiss => self.dismiss_search(window, cx),
        }
    }

    fn apply_search_settings(&mut self, search: &settings::Search, cx: &mut Context<Self>) {
        self.session.set_search_boosts(search.boosts.clone());
        self.refresh_query_blocks(cx);
        if let Some(panel) = &self.search {
            panel.update(cx, |panel, cx| panel.apply_search_settings(search, self.session.visible_search_index(), cx));
        }
    }

    /// The search switches and order the settings file holds.
    fn search_preferences(&self) -> SearchPreferences {
        self.settings.as_ref().map_or_else(SearchPreferences::default, |(_, settings)| SearchPreferences {
            typos: settings.search.typos,
            weights: settings.search.weights,
            match_case: settings.search_match_case,
            sort: settings.search_sort,
            explain: settings.search_explain,
            collapse: settings.search_collapse,
            more_context: settings.search_more_context,
        })
    }

    /// Puts the caret of the open note at `offset`, and gives the note the keys.
    fn move_caret(&mut self, path: &VaultPath, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(&Target::File(path.clone())) else { return };
        let Some(Tab { kind: TabKind::Note(view), .. }) = self.tabs.get(index) else { return };
        let view = view.clone();
        view.update(cx, |view, cx| view.move_to(offset, cx));
        let handle = view.read(cx).focus_handle(cx);
        window.focus(&handle);
    }

    /// Has the panel search the index again after its text changed on disk.
    fn refresh_search(&mut self, cx: &mut Context<Self>) {
        self.refresh_query_blocks(cx);
        let Some(panel) = self.search.clone() else { return };
        panel.update(cx, |panel, cx| panel.set_index(self.session.visible_search_index(), cx));
    }

    /// Renames the file or folder `from` to `name`, and keeps the links to it.
    fn rename_path(&mut self, from: &VaultPath, name: &str, cx: &mut Context<Self>) {
        let is_dir = self.session.entries().iter().any(|entry| entry.is_dir && entry.path == *from);
        let Some(to) = rename_target(from, name, is_dir) else {
            return self.report(format!("cannot rename {from} to {name}"), cx);
        };
        self.relocate(from, &to, "rename", cx);
    }

    /// Moves the file or folder `from` into the folder `into`, the vault root for
    /// `None`.
    fn move_path(&mut self, from: &VaultPath, into: Option<&VaultPath>, cx: &mut Context<Self>) {
        let to = match (into, from.file_name()) {
            (Some(folder), name) => folder.join(name),
            (None, name) => VaultPath::new(name),
        };
        let Some(to) = to else { return self.report(format!("cannot move {from}"), cx) };
        if self.session.entries().iter().any(|entry| entry.path == to) {
            let where_to = into.map_or_else(|| "the vault root".to_owned(), |folder| folder.as_str().to_owned());
            return self.report(format!("{} already exists in {where_to}", from.file_name()), cx);
        }
        self.relocate(from, &to, "move", cx);
    }

    /// Puts the file or folder `from` at `to`, keeping open tabs, their text and
    /// their history, and the links that point at it. `action` names the change in
    /// what the app says when it cannot be made.
    fn relocate(&mut self, from: &VaultPath, to: &VaultPath, action: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.relocate_result(from, to, action, cx) {
            self.report(error, cx);
        }
    }

    pub(super) fn relocate_result(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        action: &str,
        cx: &mut Context<Self>,
    ) -> Result<crate::Renamed, String> {
        if !self.save_before_leaving(cx) {
            return Err(format!("cannot save pending edits before {action} {from}"));
        }
        self.widget_move_free(from, to, action)?;
        let renamed = self.session.rename(from, to).map_err(|error| format!("cannot {action} {from}: {error}"))?;
        self.move_snapshots(from, to, cx);
        self.widgets_moved(&renamed.moves, cx);
        self.bookmarks_follow(from, to, cx);
        self.folds_moved(from, to, cx);
        // A tab that was on a moved file stays on it, caret and undo history included.
        for tab in &mut self.tabs {
            let Some(path) = tab.path().cloned() else { continue };
            if let Some((_, to)) = renamed.moves.iter().find(|(old, _)| *old == path) {
                tab.target = Target::File(to.clone());
                if let Some(title) = &tab.inline_title {
                    title.reset(to.stem(), cx);
                }
                if let TabKind::File(view) = &tab.kind {
                    view.update(cx, |view, cx| view.set_path(to.clone(), cx));
                }
            }
        }
        if let Some((_, Target::File(active), _)) = &mut self.agent_active_tab
            && let Some((_, moved)) = renamed.moves.iter().find(|(old, _)| old == active)
        {
            *active = moved.clone();
        }
        self.layouts_follow(from, to, cx);
        for path in &renamed.change.paths {
            self.disk_event(path, cx);
        }
        let failed = renamed.failed.len();
        let first = renamed.failed.first().map(|(path, _)| path.stem().to_string());
        let moves = renamed.moves.clone();
        self.changed(renamed.change.clone(), cx);
        // A renamed note is the same note: its outline and its folds stay.
        self.set_outline(cx);
        self.set_footnotes(cx);
        if moves.is_empty() {
            self.emit_renamed_event(from, to);
        } else {
            for (old, new) in &moves {
                self.emit_renamed_event(old, new);
            }
        }
        if let Some(first) = first {
            self.report(format!("{failed} notes could not be updated: {first}"), cx);
        }
        Ok(renamed)
    }

    /// Shows the tab numbered `number`, counting from one. Nine is the last tab.
    fn select_numbered(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) {
        let group = self.groups.focused();
        let index = {
            let mut tabs = self.available_tab_indexes(group);
            if number == 9 { tabs.last() } else { tabs.nth(number.saturating_sub(1)) }
        };
        if let Some(index) = index {
            self.activate(index, window, cx);
        }
    }

    /// Puts the tabs in a new order: the active document stays active.
    fn move_tab(&mut self, group: GroupId, from: usize, to: usize, cx: &mut Context<Self>) {
        let to = self.pin_border(group, from, to);
        if from == to {
            return;
        }
        let (Some(start), Some(end)) = (self.tab_index(group, from), self.tab_index(group, to)) else { return };
        self.dismiss_tab_menu(cx);
        let tab = self.tabs.remove(start);
        self.tabs.insert(end, tab);
        let active = self.groups.active(group).map(|index| moved_index(index, from, to));
        self.groups.set_active(group, active);
        self.sync_active_index();
        self.refresh(cx);
        self.layout_changed(cx);
    }

    /// Starts a drag of `panel`'s splitter at `x`.
    fn begin_splitter_drag(&mut self, panel: Splitter, x: f32, window: &Window) {
        // Start from the visible edge without committing a temporary fit on the other side.
        let start_width = match panel {
            Splitter::Sidebar => self.fitted_width(Side::Left),
            Splitter::Links => self.fitted_width(Side::Right),
            Splitter::Group(id) => self.group_width(id, window).unwrap_or_default(),
            Splitter::GroupRow(id) => self.group_height(id, window).unwrap_or_default(),
            Splitter::Nested(index, _) => self.nested_size(index),
            Splitter::DockRow(side, row) => self.dock_height(side, row, window),
        };
        self.splitter_drag = Some(SplitterDrag { panel, start_x: x, start_width });
    }

    /// The window without the ribbon and the least width the document keeps.
    fn room_for_panels(&self, window: &Window) -> f32 {
        let ribbon = if self.ribbon_shown() { RIBBON_WIDTH } else { 0. };
        f32::from(window.viewport_size().width) - ribbon - self.groups.minimum_width().max(DOCUMENT_MIN_WIDTH)
    }

    /// Moves the dragged splitter to `x`: the panel keeps its least width and
    /// the document its own.
    fn drag_splitter(&mut self, position: gpui::Point<gpui::Pixels>, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = self.splitter_drag else { return };
        if let Splitter::Nested(index, row) = drag.panel {
            let position = if row { position.y } else { position.x };
            self.resize_nested(index, Some(drag.start_width + f32::from(position) - drag.start_x), cx);
            return;
        }
        if let Splitter::GroupRow(upper) = drag.panel {
            self.resize_group_rows(upper, Some(drag.start_width + f32::from(position.y) - drag.start_x), window, cx);
            return;
        }
        if let Splitter::DockRow(side, row) = drag.panel {
            self.resize_dock(side, row, Some(drag.start_width + f32::from(position.y) - drag.start_x), window, cx);
            return;
        }
        let x = f32::from(position.x);
        if let Splitter::Group(left) = drag.panel {
            self.drag_group_splitter(left, drag.start_width + x - drag.start_x, window, cx);
            return;
        }
        let fixed = self.room_for_panels(window) - SPLITTER_WIDTH;
        // The links panel is to the right of its splitter: it grows leftwards.
        let (delta, taken) = match drag.panel {
            Splitter::Sidebar => (
                x - drag.start_x,
                if self.dock_shown(Side::Right) { self.fitted_width(Side::Right) + SPLITTER_WIDTH } else { 0. },
            ),
            Splitter::Links => (drag.start_x - x, self.left_width()),
            Splitter::Group(_) | Splitter::GroupRow(_) | Splitter::Nested(..) | Splitter::DockRow(..) => return,
        };
        let max = (fixed - taken).max(settings::MIN_PANEL_WIDTH);
        let width = (drag.start_width + delta).clamp(settings::MIN_PANEL_WIDTH, max);
        let current = match drag.panel {
            Splitter::Sidebar => &mut self.sidebar_width,
            Splitter::Links => {
                self.right_width_set = true;
                &mut self.links_width
            }
            Splitter::Group(_) | Splitter::GroupRow(_) | Splitter::Nested(..) | Splitter::DockRow(..) => return,
        };
        if std::mem::replace(current, width) != width {
            self.layout_changed(cx);
        }
        cx.notify();
    }

    /// Ends a splitter drag: the widths stay in the settings file.
    fn end_splitter_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.splitter_drag.take() {
            if matches!(drag.panel, Splitter::Sidebar | Splitter::Links) {
                self.save_settings(cx);
            }
            cx.notify();
        }
    }

    /// A double click on a splitter: the panel goes back to its default width.
    fn reset_splitter(&mut self, panel: Splitter, window: &Window, cx: &mut Context<Self>) {
        let (current, width) = match panel {
            Splitter::Sidebar => (&mut self.sidebar_width, settings::SIDEBAR_WIDTH),
            Splitter::Links => {
                self.right_width_set = true;
                (&mut self.links_width, settings::LINKS_WIDTH)
            }
            Splitter::Group(left) => return self.equal_group_splitter(left, cx),
            Splitter::GroupRow(upper) => return self.resize_group_rows(upper, None, window, cx),
            Splitter::Nested(index, _) => return self.resize_nested(index, None, cx),
            Splitter::DockRow(side, row) => return self.resize_dock(side, row, None, window, cx),
        };
        if std::mem::replace(current, width) != width {
            self.layout_changed(cx);
        }
        self.save_settings(cx);
        cx.notify();
    }

    /// Shows the next tab, or with `forward` false the previous one. The ends wrap.
    fn step_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let group = self.groups.focused();
        let tabs: Vec<_> = self.available_tab_indexes(group).collect();
        if tabs.is_empty() {
            return;
        }
        let current = tabs.iter().position(|&index| Some(index) == self.active);
        let next = match (current, forward) {
            (Some(current), true) => (current + 1) % tabs.len(),
            (Some(current), false) => (current + tabs.len() - 1) % tabs.len(),
            (None, true) => 0,
            (None, false) => tabs.len() - 1,
        };
        if let Some(&index) = tabs.get(next) {
            self.activate(index, window, cx);
        }
    }

    fn graph_data(&self) -> GraphData {
        let start = Instant::now();
        let graph = match (self.graph_mode, self.graph_centre.as_ref()) {
            (GraphMode::Vault, _) => self.session.graph(&self.graph_settings.options),
            (GraphMode::Note, Some(centre)) => {
                self.session.local_graph(centre, self.graph_depth, &self.graph_settings.options)
            }
            (GraphMode::Note, None) => GraphData::default(),
        };
        // A term of "Search files" leaves the notes it matched and what they link to.
        let graph =
            if self.graph_applied.is_empty() { graph } else { graph_groups::keep_matching(graph, &self.graph_matches) };
        if std::env::var_os("OLIVIN_PERF").is_some() {
            eprintln!(
                "olivin perf: graph in {:?}, {} nodes, {} edges",
                start.elapsed(),
                graph.nodes.len(),
                graph.edges.len()
            );
        }
        graph
    }

    /// Folds a batch from the watcher into one session change and one refresh.
    fn apply_events(&mut self, events: Vec<VaultEvent>, cx: &mut Context<Self>) {
        let had_events = !events.is_empty();
        let mut combined = Change::default();
        let mut rescan = false;
        let has_agent = self.agent_host.is_some();
        let mut emitted: Vec<(&'static str, VaultPath)> = Vec::new();
        for event in events {
            rescan |= matches!(event, VaultEvent::Rescan);
            let existed = match &event {
                VaultEvent::Changed(path) if has_agent => self.exact_entry(path).is_some(),
                _ => false,
            };
            let before_rescan: Option<BTreeSet<VaultPath>> = (has_agent && matches!(event, VaultEvent::Rescan))
                .then(|| self.session.entries().iter().map(|entry| entry.path.clone()).collect());
            let paths: Vec<VaultPath> = match &event {
                VaultEvent::Changed(path) | VaultEvent::Removed(path) => vec![path.clone()],
                VaultEvent::Rescan => self.open_file_paths(),
            };
            match self.session.apply(&event) {
                Ok(change) => {
                    if has_agent {
                        match &event {
                            VaultEvent::Changed(path) => {
                                if !existed {
                                    emitted.push(("file.created", path.clone()));
                                } else if !change.is_empty() || path.kind() != FileKind::Note {
                                    emitted.push(("file.changed", path.clone()));
                                }
                            }
                            VaultEvent::Removed(_) => {
                                for removed in &change.paths {
                                    emitted.push(("file.deleted", removed.clone()));
                                }
                            }
                            VaultEvent::Rescan => {
                                if let Some(before) = &before_rescan {
                                    for touched in &change.paths {
                                        if !before.contains(touched) {
                                            emitted.push(("file.created", touched.clone()));
                                        } else if self.exact_entry(touched).is_none() {
                                            emitted.push(("file.deleted", touched.clone()));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    combined.entries |= change.entries;
                    combined.graph |= change.graph;
                    combined.paths.extend(change.paths);
                }
                Err(error) => self.report(format!("cannot read the vault: {error}"), cx),
            }
            for path in paths {
                self.disk_event(&path, cx);
            }
        }
        if rescan {
            self.queue_base_rescan();
            combined
                .paths
                .extend(self.tabs.iter().flat_map(|tab| tab.note_bases.iter().filter_map(|host| host.path().cloned())));
        }
        // Git can see edits that don't affect the index (such as an unchanged set of note links).
        if had_events && !combined.entries && combined.paths.is_empty() {
            self.refresh_git(cx);
        }
        self.changed(combined, cx);
        for (kind, path) in &emitted {
            self.emit_file_event(kind, path);
        }
    }

    /// Compares an open file with its copy on disk.
    fn disk_event(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(&Target::File(path.clone())) else { return };
        let Some(tab) = self.tabs.get(index) else { return };
        if tab.parked() {
            return;
        }
        let gone = tab.save.gone;
        let dirty = tab.save.dirty && !gone;
        let base = tab.save.base.clone();
        if matches!(tab.kind, TabKind::Widget(_)) {
            // Its document follows the file by `widgets_changed`.
            return;
        }
        if matches!(tab.kind, TabKind::File(_)) {
            return self.reload_file_tabs(path, cx);
        }
        let open = if matches!(tab.kind, TabKind::Base(_)) && !dirty {
            tab.save.base.as_deref().map(str::to_owned)
        } else {
            tab.document(cx).and_then(Result::ok)
        };
        let disk = match self.session.vault().read(path) {
            Ok(text) => text,
            Err(_) => return self.gone(path, cx),
        };
        if gone {
            self.update_save_state(&Target::File(path.clone()), |save| save.saved(true));
        }
        if dirty && base.as_deref() == Some(disk.as_str()) {
            // What Olivine wrote last, and the user typed on since then.
            return;
        }
        let change = open.as_deref().map_or(DiskChange::Reload, |open| live::disk_change(open, dirty, &disk));
        match change {
            DiskChange::Ignore => {}
            DiskChange::Reload => self.reload(index, path, &disk, cx),
            DiskChange::Conflict => self.report(format!("{} changed on disk", path.file_name()), cx),
        }
    }

    /// Takes the text from disk into an open tab that had no unsaved edits.
    fn reload(&mut self, index: usize, path: &VaultPath, text: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        match &tab.kind {
            TabKind::Note(_) => self.reload_note_copies(path, text, cx),
            TabKind::Base(_) => self.reload_base(path, text, cx),
            TabKind::Kanban(view) => {
                let view = view.clone();
                self.reload_kanban(&view, path, text, cx);
            }
            TabKind::Canvas(_) => match CanvasDoc::from_json(text) {
                Ok(doc) => self.set_board_doc(index, doc, cx),
                Err(error) => return self.report(format!("{path}: {error}"), cx),
            },
            TabKind::Graph(_)
            | TabKind::Web(_)
            | TabKind::Terminal(_)
            | TabKind::Agent(_)
            | TabKind::Tasks(_)
            | TabKind::Git(_)
            | TabKind::Panel(_)
            | TabKind::Empty
            | TabKind::File(_)
            | TabKind::Widget(_)
            | TabKind::Parked => return,
        }
        self.set_save_base(&Target::File(path.clone()), text);
    }

    /// Gives a whiteboard the texts of its file cards, reading only the files
    /// it does not have yet or that `again` says changed.
    fn show_file_texts(&mut self, index: usize, again: &[VaultPath], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let TabKind::Canvas(view) = &tab.kind else { return };
        let view = view.clone();
        let parts = card_parts(view.read(cx).doc());
        // Every key the board looks a text up by: each file, and each narrowing of it.
        let mut keys: Vec<String> = Vec::new();
        let mut files: Vec<String> = Vec::new();
        for (file, subpath) in &parts {
            if !files.contains(file) {
                files.push(file.clone());
            }
            for key in [file.clone(), part_key(file, subpath.as_deref())] {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
        let session = &self.session;
        let Some(tab) = self.tabs.get_mut(index) else { return };
        // A card that is gone takes its text with it, so a card added back is read again.
        let cached = tab.file_texts.len();
        tab.file_texts.retain(|key, _| keys.contains(key));
        let mut changed = tab.file_texts.len() != cached;
        // The files whose whole text the board was given again, so their parts are worked out anew.
        let mut reread: Vec<String> = Vec::new();
        for file in &files {
            if tab.file_texts.contains_key(file) && !again.iter().any(|path| path.as_str() == file) {
                continue;
            }
            let text = VaultPath::new(file)
                .filter(|path| path.kind() == FileKind::Note)
                .and_then(|path| session.read_note(&path).ok());
            reread.push(file.clone());
            match text {
                Some(text) => {
                    if tab.file_texts.get(file) != Some(&text) {
                        tab.file_texts.insert(file.clone(), text);
                        changed = true;
                    }
                }
                None => changed |= tab.file_texts.remove(file).is_some(),
            }
        }
        // A narrowed card shows one part of the note: a missing part shows the whole note.
        for (file, subpath) in &parts {
            let Some(subpath) = subpath.as_deref() else { continue };
            let key = part_key(file, Some(subpath));
            if tab.file_texts.contains_key(&key) && !reread.contains(file) {
                continue;
            }
            let Some(whole) = tab.file_texts.get(file).cloned() else { continue };
            let text = crate::embeds::part(&whole, Some(subpath.trim().trim_start_matches('#')))
                .and_then(|part| part.shown(&whole))
                .unwrap_or(whole);
            if tab.file_texts.get(&key) != Some(&text) {
                tab.file_texts.insert(key, text);
                changed = true;
            }
        }
        if !changed {
            return;
        }
        let texts: HashMap<String, String> =
            keys.iter().filter_map(|key| tab.file_texts.get(key).map(|text| (key.clone(), text.clone()))).collect();
        view.update(cx, |view, cx| view.set_file_texts(texts, cx));
    }

    /// Gives the editor of a note whatever its embeds show now: the picture on
    /// disk, the text of another note, or the name of another file.
    fn show_embeds(&mut self, index: usize, cx: &mut Context<Self>) {
        self.refresh_embeds(index, true, cx);
    }

    /// A file that was open is gone: keep it, marked unsaved, and say so.
    fn gone(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        self.update_save_state(&Target::File(path.clone()), SaveState::lost);
        self.report(format!("{} was removed on disk", path.file_name()), cx);
    }

    fn close_vault(&mut self, cx: &mut Context<Self>) {
        if self.save_before_leaving(cx) {
            self.sidebar.update(cx, |sidebar, _| sidebar.cancel_sort_read());
            cx.emit(WorkspaceEvent::CloseVault);
        }
    }

    fn sidebar_event(&mut self, event: &SidebarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SidebarEvent::Open(path) => self.open_path(path, window, cx),
            SidebarEvent::DropFile(path, at) => self.drop_tree_file(path, *at, window, cx),
            SidebarEvent::BookmarkFiles(paths) => self.bookmark_files(paths.iter().cloned(), cx),
            SidebarEvent::OpenRight(path) => self.open_file(path, true, window, cx),
            SidebarEvent::OpenNewTab(path) => self.open_menu_tab(path, window, cx),
            SidebarEvent::OpenInWindow(path) => self.open_in_window(path, window, cx),
            SidebarEvent::NewNote => self.create_default_note(window, cx),
            SidebarEvent::NewCanvas => self.create_canvas(None, "Untitled", window, cx),
            SidebarEvent::OpenGraph => self.open_graph(window, cx),
            SidebarEvent::SetSort(sort) => {
                self.sidebar.update(cx, |sidebar, cx| sidebar.set_sort(*sort, self.session.vault().root(), cx));
                if let Some((_, settings)) = &mut self.settings {
                    settings.tree_sort = *sort;
                }
                self.save_settings(cx);
            }
            SidebarEvent::CloseVault => self.close_vault(cx),
            SidebarEvent::Rename { from, name } => self.rename_path(from, name, cx),
            SidebarEvent::Move { from, into } => self.move_path(from, into.as_ref(), cx),
            SidebarEvent::Delete(path) => self.delete_path(path, window, cx),
            SidebarEvent::MergeNote(path) => self.pick_merge(path.clone(), window, cx),
            SidebarEvent::DuplicateFolder(path) => self.duplicate_folder(path, cx),
            SidebarEvent::CopyUrl(path) => self.copy_url(path, cx),
            SidebarEvent::Duplicate(path) => self.duplicate_file(path, window, cx),
            SidebarEvent::MoveTo(path) => self.pick_move(path, window, cx),
            SidebarEvent::CopyPath(path) => self.copy_path(path, false, cx),
            SidebarEvent::OpenDefaultApp(path) => self.open_in_default_app(path, cx),
            SidebarEvent::ShowInSystem(path) => self.show_in_system(path, cx),
            SidebarEvent::NewCanvasIn(folder) => self.create_canvas(folder.as_ref(), "Untitled", window, cx),
            SidebarEvent::NewBaseIn(folder) => self.create_base(Some(folder), window, cx),
            SidebarEvent::NewBoardIn(folder) => self.create_kanban(Some(folder.clone()), window, cx),
            SidebarEvent::ToggleBookmark { path, is_dir } => self.toggle_bookmark(path, *is_dir, cx),
            SidebarEvent::NewNoteIn(folder) => match self.session.create_note(folder.as_ref(), "Untitled") {
                Ok(path) => {
                    self.opened(path.clone(), cx, window);
                    let sidebar = self.sidebar.clone();
                    sidebar.update(cx, |sidebar, cx| sidebar.begin_rename(&path, window, cx));
                }
                Err(error) => self.report(format!("cannot create Untitled: {error}"), cx),
            },
            SidebarEvent::NewFolderIn(parent) => match self.session.create_folder(parent.as_ref(), "New folder") {
                Ok(path) => {
                    self.changed(Change { entries: true, ..Change::default() }, cx);
                    self.emit_file_event("file.created", &path);
                    let sidebar = self.sidebar.clone();
                    sidebar.update(cx, |sidebar, cx| sidebar.begin_rename(&path, window, cx));
                }
                Err(error) => self.report(format!("cannot create New folder: {error}"), cx),
            },
            SidebarEvent::AddToBoard(path) => {
                let board = self.active.and_then(|index| self.tabs.get(index));
                if let Some(Tab { kind: TabKind::Canvas(view), .. }) = board {
                    let view = view.clone();
                    let file = path.as_str().to_string();
                    view.update(cx, |view, cx| view.add_file_card(file, cx));
                }
            }
        }
    }

    fn create_note(&mut self, folder: Option<&VaultPath>, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.create_note_in(folder, name, false, window, cx);
    }

    fn create_note_in(
        &mut self,
        folder: Option<&VaultPath>,
        name: &str,
        right: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.session.create_note(folder, name) {
            Ok(path) => self.opened_in(path, right, cx, window),
            Err(error) => self.report(format!("cannot create {name}: {error}"), cx),
        }
    }

    fn create_canvas(&mut self, folder: Option<&VaultPath>, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.session.create_canvas(folder, name) {
            Ok(path) => {
                // A new canvas is an empty JSON document.
                self.wrote_file(&path, "", cx);
                self.opened(path, cx, window)
            }
            Err(error) => self.report(format!("cannot create {name}: {error}"), cx),
        }
    }

    /// A file the app just made: refresh what lists files, then show it.
    fn opened(&mut self, path: VaultPath, cx: &mut Context<Self>, window: &mut Window) {
        self.opened_in(path, false, cx, window);
    }

    fn opened_in(&mut self, path: VaultPath, right: bool, cx: &mut Context<Self>, window: &mut Window) {
        let change = Change { entries: true, graph: true, paths: vec![path.clone()] };
        self.changed(change, cx);
        self.emit_file_event("file.created", &path);
        self.open_file(&path, right, window, cx);
    }

    /// Creates a note called `target`, as a link or a graph node named it.
    fn create_named(
        &mut self,
        folder: Option<&VaultPath>,
        target: &str,
        right: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match note_place(folder, target) {
            Some((folder, name)) => self.create_note_in(folder.as_ref(), &name, right, window, cx),
            None => self.report(format!("cannot create a note called {target}"), cx),
        }
    }

    fn editor_event(
        &mut self,
        view: &Entity<Editor>,
        event: &EditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) =
            self.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Note(emitter) if emitter == view))
        else {
            return;
        };
        match event {
            EditorEvent::Changed => self.note_changed(index, view, cx),
            EditorEvent::SaveRequested => self.save_from_editor(index, cx),
            EditorEvent::LeadRequested => self.focus_inline_title(index, window, cx),
            EditorEvent::FoldsChanged => self.folds_changed(index, cx),
            EditorEvent::TableWidths(tables) => self.table_widths_changed(index, tables, cx),
            EditorEvent::TableWidthsFrom { widths, from } => {
                self.passage_table_widths_changed(index, view, from, widths, cx)
            }
            EditorEvent::EmbedsChanged => self.refresh_embeds(index, false, cx),
            EditorEvent::PassageEmbedsChanged => self.refresh_nested_embeds(index, cx),
            EditorEvent::NestedEmbedEdited { from, link, text } => self.edit_embed_from(from, link, text, cx),
            EditorEvent::HostBlocksChanged => self.refresh_base_blocks(index, cx),
            EditorEvent::EmbedEdited { link, text } => self.edit_embed(index, link, text, cx),
            EditorEvent::MentionEdited { id, text } => self.edit_mention(view, id, text, cx),
            EditorEvent::OpenMention(id) => self.open_mention(view, id, window, cx),
            EditorEvent::LinkHovered(hovered) => self.preview_hovered(view, hovered.as_ref(), window, cx),
            // A link of a passage belongs to the note the passage shows.
            EditorEvent::OpenLink(link) | EditorEvent::OpenLinkFrom { link, .. } => {
                let source = if let EditorEvent::OpenLinkFrom { from, .. } = event { Some(from) } else { None };
                let Some(from) = self.link_origin(index, view, source, cx) else { return };
                self.follow_note_link(&from, link, window, cx);
            }
            EditorEvent::Pasted(attachment) => {
                if let Some(note) = self.tabs.get(index).and_then(Tab::path).cloned() {
                    self.pasted_attachment(view, &note, attachment, cx);
                }
            }
            EditorEvent::Dropped(paths) => {
                if let Some(note) = self.tabs.get(index).and_then(Tab::path).cloned() {
                    self.dropped_attachments(view, &note, paths, cx);
                }
            }
            EditorEvent::OpenUrl(url) => self.open_note_url(url, window, cx),
            EditorEvent::TaskStatus { line, symbol } => self.task_status_chosen(index, *line, *symbol, cx),
            EditorEvent::Suggest(Some(request)) if matches!(request.kind, SuggestKind::Task { .. }) => {
                self.answer_task_suggestions(view, request, cx);
            }
            EditorEvent::Suggest(Some(request)) if request.kind == SuggestKind::Command => {
                let rows = crate::suggest::command_rows(&request.query, keys::hotkeys(cx));
                view.update(cx, |editor, cx| editor.set_suggestions(request, rows, cx));
            }
            EditorEvent::Suggest(Some(request)) => {
                let Some(from) = self.tabs.get(index).and_then(Tab::path).cloned() else { return };
                let recent: Vec<_> = self.history.recent().filter_map(Target::path).cloned().collect();
                let mut suggestions = std::mem::take(&mut self.suggestions);
                let rows = suggestions.answer(&self.session, &from, request, &recent, self.new_link(), |path| {
                    self.note_text(path, cx).ok()
                });
                self.suggestions = suggestions;
                view.update(cx, |editor, cx| editor.set_suggestions(request, rows, cx));
            }
            EditorEvent::SuggestionTaken { request, suggestion } => {
                let Some(from) = self.tabs.get(index).and_then(Tab::path).cloned() else { return };
                self.block_id_taken(&from, request, suggestion, cx);
            }
            EditorEvent::Command(id) => self.run_command(id, window, cx),
            // The status bar says which Vim mode the note is in.
            EditorEvent::VimModeChanged => cx.notify(),
            EditorEvent::Vim(request) => self.vim_host(index, view, request, window, cx),
            EditorEvent::LoadWebPicture { address, always_host } => self.load_web_picture(address, *always_host, cx),
            EditorEvent::LineNoteClicked(line) => self.line_note_clicked(view, *line, window, cx),
            // The editor's events grow with its features; what the workspace does not serve yet is not for it.
            _ => {}
        }
    }

    fn follow_note_link(&mut self, from: &VaultPath, link: &Link, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = window.modifiers();
        let right = modifiers.secondary() && modifiers.alt;
        match link_action(self.session.index(), from, link) {
            LinkAction::Open(path) => self.open_at_part(&path, link, right, window, cx),
            LinkAction::Create(target) => {
                let folder = self.configured_note_folder();
                self.create_named(folder.as_ref(), &target, right, window, cx);
            }
            LinkAction::Nothing => {}
        }
    }

    fn whiteboard_event(
        &mut self,
        view: &Entity<WhiteboardView>,
        event: &WhiteboardEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) =
            self.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Canvas(emitter) if emitter == view))
        else {
            return;
        };
        match event {
            WhiteboardEvent::Changed => {
                self.mirror_board(index, view, cx);
                if let Err(error) = self.save_drawings(index, cx) {
                    self.report(error, cx);
                }
                self.show_file_texts(index, &[], cx);
                self.show_file_images(index, &[], cx);
                self.edited(index, cx);
            }
            WhiteboardEvent::Typing => {
                self.mirror_board(index, view, cx);
                self.edited(index, cx);
            }
            WhiteboardEvent::OpenFile(file) => match VaultPath::new(file) {
                Some(path) => self.open_path(&path, window, cx),
                None => self.report(format!("cannot open {file}"), cx),
            },
            WhiteboardEvent::OpenPdf { file, page } => match VaultPath::new(file) {
                Some(path) => {
                    self.open_path(&path, window, cx);
                    self.open_pdf_fragment(&path, Some(&format!("page={page}")), cx);
                }
                None => self.report(format!("cannot open {file}"), cx),
            },
            // The browser of the system is the host's to open.
            WhiteboardEvent::OpenUrl(address) => self.open_board_address(address, window, cx),
            WhiteboardEvent::Menu { target, position } => self.open_board_menu(target.clone(), *position, window, cx),
            WhiteboardEvent::PickFile { kind, at } => self.pick_board_file(*kind, *at, window, cx),
            event => self.board_card_event(index, event, window, cx),
        }
    }

    fn node_activated(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match node_action(id) {
            NodeAction::Open(path) => self.open_path(&path, window, cx),
            NodeAction::Create(target) => self.create_named(None, &target, false, window, cx),
            NodeAction::Ignore => {}
        }
    }

    fn report(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.status = Some(message.into());
        cx.notify();
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((start, load_started, loaded)) = self.startup_pending.take() {
            let time = crate::root::StartupTime {
                before: load_started.saturating_duration_since(start),
                vault: loaded.saturating_duration_since(load_started),
                first_frame: loaded.elapsed(),
            };
            if let Some(notice) =
                time.notice(self.settings.as_ref().is_some_and(|(_, settings)| settings.startup_notice))
            {
                self.report(notice, cx);
            }
            self.startup_time = Some(time);
        }
        let translucent = self.settings.as_ref().is_some_and(|(_, settings)| settings.translucent_window);
        let background = if translucent {
            gpui::WindowBackgroundAppearance::Blurred
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        };
        self.set_background(background, window);
        self.panel_room = self.room_for_panels(window);
        self.preview_check();
        self.sync_web_address_fields(window, cx);
        for (index, tab) in self.tabs.iter().enumerate() {
            if let TabKind::File(view) = &tab.kind {
                let shown = self.tab_is_shown(index, tab);
                view.update(cx, |file, cx| file.set_visible(shown, cx));
            }
        }
        self.sync_web_visibility(cx);
        self.agent_frame(window, cx);
        self.background_frame(window, cx);
        let content = self.slides_element(cx).unwrap_or_else(|| self.render_workspace(window, cx));
        let dialog = self.agent_asks.dialog();
        if let Some(dialog) = dialog {
            // A sibling of the workspace chrome keeps its actions and key capture out of the dialog.
            window.focus(&dialog.read(cx).focus);
        }
        div()
            .size_full()
            .when_some(self.interface_family(), |root, family| root.font_family(family))
            .child(content)
            .children(dialog.cloned())
    }
}

impl Workspace {
    fn render_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        self.tab_drag.begin_frame();
        self.return_detached_tabs(window, cx);
        self.forget_missing_dock_note();
        if self.panel_shown(PanelKind::Search) {
            self.ensure_search(window, cx);
        }
        let left_shown = self.dock_shown(Side::Left);
        let links_shown = self.dock_shown(Side::Right);
        let modal = self
            .switcher
            .clone()
            .map(IntoElement::into_any_element)
            .or_else(|| self.palette.clone().map(IntoElement::into_any_element))
            .or_else(|| self.theme_picker.clone().map(IntoElement::into_any_element))
            .or_else(|| self.layouts.picker.clone().map(IntoElement::into_any_element))
            .or_else(|| self.property_rename.dialog.clone().map(IntoElement::into_any_element))
            .or_else(|| self.tag_rename.dialog.clone().map(IntoElement::into_any_element))
            .or_else(|| self.spelling.dialog.clone().map(IntoElement::into_any_element))
            .or_else(|| self.move_file.clone().map(IntoElement::into_any_element))
            .or_else(|| self.board_picker.clone().map(IntoElement::into_any_element))
            .or_else(|| self.delete_file.clone().map(IntoElement::into_any_element))
            .or_else(|| self.import_dialog.clone().map(IntoElement::into_any_element))
            .or_else(|| self.close_question.clone().map(IntoElement::into_any_element))
            .or_else(|| self.web_history_view.clone().map(IntoElement::into_any_element))
            .or_else(|| self.git.modal())
            .or_else(|| self.pdf_export_dialog(cx))
            .or_else(|| self.toolbar_dialog(cx))
            .or_else(|| self.assistant_dialog(window, cx));
        let widths = self.layout_groups(window);
        let (header, ribbon, centre) = (
            self.header(&widths, window, cx),
            self.ribbon_shown().then(|| self.ribbon(cx)),
            self.group_documents(&widths, window, cx),
        );
        let tab_menu = self.tab_menu(cx);
        let graph_menu = self.graph_menu(cx);
        let board_menu = self.board_menu(cx);
        let base_menu = self.base_menu(cx);
        let (left_splitter, right_splitter) = (
            self.splitter(Splitter::Sidebar, "splitter-left", cx),
            self.splitter(Splitter::Links, "splitter-right", cx),
        );

        let isolated = self.toolbar.note && self.note_shown();
        crate::commands::toolbar_actions(
            Self::pdf_actions(
                Self::task_actions(
                    Self::kanban_actions(
                        Self::base_actions(
                            Self::widget_actions(
                                Self::web_actions(
                                    Self::spelling_actions(
                                        Self::recorder_actions(
                                            Self::time_lapse_actions(
                                                Self::drawn_actions(Self::git_actions(div(), cx), cx),
                                                cx,
                                            ),
                                            cx,
                                        ),
                                        cx,
                                    ),
                                    cx,
                                ),
                                cx,
                            ),
                            cx,
                        ),
                        cx,
                    ),
                    cx,
                ),
                cx,
            ),
            cx,
        )
        .capture_key_down(
            cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| this.toolbar_key(event, window, cx)),
        )
        .flex()
        .flex_col()
        .size_full()
        .when(!self.settings.as_ref().is_some_and(|(_, settings)| settings.translucent_window), |root| {
            root.bg(theme.background)
        })
        .text_color(theme.text)
        .text_size(FONT_UI_SMALL)
        // The keys of the workspace are off while the settings are open.
        .when(
            self.settings_view.is_none()
                && self.recovery.view.is_none()
                && self.layouts.picker.is_none()
                && self.pdf_export.is_none()
                && self.property_rename.dialog.is_none()
                && self.tag_rename.dialog.is_none()
                && self.spelling.dialog.is_none()
                && self.move_file.is_none()
                && self.delete_file.is_none()
                && self.import_dialog.is_none()
                && self.close_question.is_none()
                && !self.git.modal_open()
                && self.about.is_none()
                && self.web_history_view.is_none()
                && self.toolbar.dialog.is_none()
                && !self.toolbar.assistant.is_open()
                && self.board_picker.is_none(),
            |this| this.key_context(keys::CONTEXT),
        )
        .on_action(cx.listener(|this, _: &keys::NewNote, window, cx| {
            this.create_default_note(window, cx);
        }))
        .on_action(cx.listener(|this, _: &keys::NewWhiteboard, window, cx| {
            this.create_canvas(None, "Untitled", window, cx);
        }))
        .on_action(cx.listener(|this, _: &keys::ImportNotes, window, cx| this.import_notes(window, cx)))
        .on_action(cx.listener(|this, _: &keys::DockNote, window, cx| this.dock_note(window, cx)))
        .on_action(cx.listener(|this, _: &keys::AiAssistant, window, cx| this.assistant_open("custom", window, cx)))
        .on_action(cx.listener(|this, _: &keys::AiBoardCard, window, cx| this.assistant_board(false, window, cx)))
        .on_action(cx.listener(|this, _: &keys::AiBoardWhole, window, cx| this.assistant_board(true, window, cx)))
        .on_action(
            cx.listener(|this, _: &keys::AssistantProperties, window, cx| this.assistant_properties_open(window, cx)),
        )
        .on_action(cx.listener(|this, _: &keys::InlineCompletion, _, cx| this.inline_now(cx)))
        .on_action(cx.listener(|this, _: &keys::AiImprove, window, cx| this.assistant_open("improve", window, cx)))
        .on_action(cx.listener(|this, _: &keys::AiTest, _, cx| this.assistant_test(cx)))
        .on_action(cx.listener(|this, _: &keys::CloseTab, window, cx| {
            if let Some(index) = this.active {
                this.close_tab(index, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &keys::TogglePin, _, cx| this.toggle_pin(cx)))
        .on_action(cx.listener(|this, _: &keys::StackedTabs, window, cx| this.toggle_stacked_tabs(window, cx)))
        .on_action(
            cx.listener(|this, _: &keys::CloseOthers, window, cx| this.close_many_of_active(Many::Others, window, cx)),
        )
        .on_action(cx.listener(|this, _: &keys::CloseToRight, window, cx| {
            this.close_many_of_active(Many::ToTheRight, window, cx)
        }))
        .on_action(cx.listener(|this, _: &keys::CloseAll, window, cx| this.close_many_of_active(Many::All, window, cx)))
        .on_action(cx.listener(|this, _: &keys::ReopenTab, window, cx| this.reopen_closed_tab(window, cx)))
        .on_action(cx.listener(|this, _: &keys::NewTab, window, cx| this.new_tab(this.groups.focused(), window, cx)))
        .on_action(cx.listener(|this, _: &keys::DetachTab, window, cx| this.detach_active(window, cx)))
        .on_action(cx.listener(|this, _: &keys::DropHtmlSelection, window, cx| this.open_html_drop(window, cx)))
        .on_action(cx.listener(|this, _: &keys::CloseVault, _, cx| {
            this.close_vault(cx);
        }))
        .on_action(cx.listener(|this, _: &keys::OpenGraph, window, cx| this.open_graph(window, cx)))
        .on_action(cx.listener(|this, _: &keys::OpenQuickly, window, cx| this.toggle_switcher(window, cx)))
        .on_action(cx.listener(|this, _: &keys::OpenPalette, window, cx| this.toggle_palette(window, cx)))
        .on_action(cx.listener(|this, _: &keys::ChangeTheme, window, cx| this.toggle_theme_picker(window, cx)))
        .on_action(cx.listener(|this, _: &keys::DailyToday, window, cx| this.daily_today(window, cx)))
        .on_action(cx.listener(|this, _: &keys::DailyPrevious, window, cx| this.daily_step(false, window, cx)))
        .on_action(cx.listener(|this, _: &keys::DailyNext, window, cx| this.daily_step(true, window, cx)))
        .on_action(cx.listener(|this, _: &keys::InsertTemplate, window, cx| this.insert_template(window, cx)))
        .on_action(cx.listener(|this, _: &keys::InsertDate, _, cx| this.insert_datetime(false, cx)))
        .on_action(cx.listener(|this, _: &keys::InsertTime, _, cx| this.insert_datetime(true, cx)))
        .on_action(cx.listener(|this, _: &keys::Search, window, cx| this.toggle_search(window, cx)))
        .on_action(cx.listener(|this, _: &keys::ShowBookmarks, window, cx| this.show_bookmarks(window, cx)))
        .on_action(cx.listener(|this, _: &keys::BookmarkCurrentView, _, cx| this.bookmark_active(cx)))
        .on_action(cx.listener(|this, _: &keys::BookmarkCurrentSearch, _, cx| this.bookmark_search(cx)))
        .on_action(cx.listener(|this, _: &keys::BookmarkHeading, _, cx| this.bookmark_heading(cx)))
        .on_action(cx.listener(|this, _: &keys::BookmarkBlock, _, cx| this.bookmark_block(cx)))
        .on_action(cx.listener(|this, _: &keys::MergeNote, window, cx| this.merge_active(window, cx)))
        .on_action(cx.listener(|this, _: &keys::ExtractSelection, window, cx| this.pick_extract(false, window, cx)))
        .on_action(cx.listener(|this, _: &keys::ExtractHeading, window, cx| this.pick_extract(true, window, cx)))
        .on_action(cx.listener(|this, _: &keys::RenameFile, window, cx| {
            if let Some(Tab { target: Target::File(path), .. }) = this.active.and_then(|index| this.tabs.get(index)) {
                let path = path.clone();
                let sidebar = this.sidebar.clone();
                sidebar.update(cx, |sidebar, cx| sidebar.begin_rename(&path, window, cx));
            }
        }))
        .on_action(cx.listener(|this, _: &keys::ToggleGraphMode, _, cx| this.toggle_graph_mode(cx)))
        .on_action(cx.listener(|this, _: &keys::ToggleLinksPanel, window, cx| this.toggle_links(window, cx)))
        .on_action(cx.listener(|this, _: &keys::NextTab, window, cx| this.step_tab(true, window, cx)))
        .on_action(cx.listener(|this, _: &keys::PreviousTab, window, cx| this.step_tab(false, window, cx)))
        .on_action(cx.listener(|this, _: &keys::SplitRight, window, cx| {
            this.move_active_to_group(Direction::Right, true, window, cx)
        }))
        .on_action(cx.listener(|this, _: &keys::MoveTabRight, window, cx| {
            this.move_active_to_group(Direction::Right, false, window, cx)
        }))
        .on_action(cx.listener(|this, _: &keys::MoveTabLeft, window, cx| {
            this.move_active_to_group(Direction::Left, false, window, cx)
        }))
        .on_action(
            cx.listener(|this, _: &keys::FocusGroupRight, window, cx| {
                this.focus_neighbour(Direction::Right, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &keys::FocusGroupLeft, window, cx| this.focus_neighbour(Direction::Left, window, cx)),
        )
        .on_action(cx.listener(|this, _: &keys::SplitDown, window, cx| {
            this.move_active_to_group(Direction::Down, true, window, cx)
        }))
        .on_action(cx.listener(|this, _: &keys::MoveTabDown, window, cx| {
            this.move_active_to_group(Direction::Down, false, window, cx)
        }))
        .on_action(cx.listener(|this, _: &keys::MoveTabUp, window, cx| {
            this.move_active_to_group(Direction::Up, false, window, cx)
        }))
        .on_action(
            cx.listener(|this, _: &keys::FocusGroupBelow, window, cx| {
                this.focus_neighbour(Direction::Down, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &keys::FocusGroupAbove, window, cx| this.focus_neighbour(Direction::Up, window, cx)),
        )
        .on_action(cx.listener(|this, _: &keys::Tab1, window, cx| this.select_numbered(1, window, cx)))
        .on_action(cx.listener(|this, _: &keys::Tab2, window, cx| this.select_numbered(2, window, cx)))
        .on_action(cx.listener(|this, _: &keys::Tab3, window, cx| this.select_numbered(3, window, cx)))
        .on_action(cx.listener(|this, _: &keys::Tab4, window, cx| this.select_numbered(4, window, cx)))
        .on_action(cx.listener(|this, _: &keys::Tab5, window, cx| this.select_numbered(5, window, cx)))
        .on_action(cx.listener(|this, _: &keys::Tab6, window, cx| this.select_numbered(6, window, cx)))
        .on_action(cx.listener(|this, _: &keys::Tab7, window, cx| this.select_numbered(7, window, cx)))
        .on_action(cx.listener(|this, _: &keys::Tab8, window, cx| this.select_numbered(8, window, cx)))
        .on_action(cx.listener(|this, _: &keys::Tab9, window, cx| this.select_numbered(9, window, cx)))
        .on_action(cx.listener(|this, _: &keys::ToggleTheme, _, cx| this.toggle_theme(cx)))
        .on_action(cx.listener(|this, _: &keys::ToggleEditorMode, _, cx| this.toggle_editor_mode(cx)))
        .on_action(cx.listener(|this, _: &keys::OpenTerminal, window, cx| this.open_terminal(window, cx)))
        .on_action(cx.listener(|this, _: &crate::commands::actions::AgentOpen, window, cx| this.open_agent(window, cx)))
        .on_action(cx.listener(|this, _: &crate::commands::actions::AgentNew, window, cx| this.new_agent(window, cx)))
        .on_action(cx.listener(|this, _: &crate::commands::actions::AgentOpenTab, window, cx| {
            this.open_agent_tab(window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::AgentAskSelection, window, cx| {
            this.ask_agent_selection(window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::AgentStop, _, cx| this.stop_agent(cx)))
        .on_action(cx.listener(|this, _: &keys::FontSizeIncrease, window, cx| {
            this.settings_event(&SettingsEvent::FontSize(this.font_size + 1), window, cx);
        }))
        .on_action(cx.listener(|this, _: &keys::FontSizeDecrease, window, cx| {
            this.settings_event(&SettingsEvent::FontSize(this.font_size - 1), window, cx);
        }))
        .on_action(cx.listener(|this, _: &keys::FontSizeReset, window, cx| {
            this.settings_event(&SettingsEvent::FontSize(settings::DEFAULT_FONT_SIZE), window, cx);
        }))
        .on_action(cx.listener(|this, _: &keys::GoBack, window, cx| this.go_back(window, cx)))
        .on_action(cx.listener(|this, _: &keys::GoForward, window, cx| this.go_forward(window, cx)))
        .on_action(cx.listener(|this, _: &keys::OpenSettings, window, cx| this.toggle_settings(window, cx)))
        .on_action(cx.listener(|this, _: &crate::commands::actions::RenameTag, window, cx| {
            this.tag_dialog(None, false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::DeleteTag, window, cx| {
            this.tag_dialog(None, true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::OpenFileRecovery, window, cx| {
            this.open_recovery(window, cx);
        }))
        .on_action(cx.listener(|this, _: &keys::GitToggle, window, cx| this.toggle_git(window, cx)))
        .on_action(cx.listener(|this, _: &keys::GitOpenSettings, window, cx| this.open_git_settings(window, cx)))
        .on_action(cx.listener(|this, _: &crate::commands::actions::GitSync, _, cx| {
            this.run_git(git::Run::Sync, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::GitCommit, _, cx| {
            this.run_git(git::Run::Commit, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::GitPull, _, cx| {
            this.run_git(git::Run::Pull, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::GitPush, _, cx| {
            this.run_git(git::Run::Push, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::GitInit, _, cx| {
            this.run_git(git::Run::Init, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::GitShowChanges, window, cx| {
            if this.require_git(cx) {
                this.show_panel(PanelKind::Git, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::About, window, cx| {
            this.open_about(window, cx);
        }))
        .on_action(cx.listener(|this, _: &keys::ExportNotePdf, window, cx| this.begin_pdf_export(window, cx)))
        .on_action(cx.listener(|this, _: &keys::StartPresentation, window, cx| {
            this.start_slides(this.active_note(), window, cx);
        }))
        .on_action(cx.listener(|this, _: &keys::RandomNote, window, cx| this.open_random_note(window, cx)))
        .on_action(cx.listener(|this, _: &keys::NewUniqueNote, window, cx| this.new_unique_note(window, cx)))
        .on_action(cx.listener(|this, _: &keys::ToggleMentions, _, cx| this.toggle_mentions(cx)))
        .on_action(cx.listener(|this, _: &keys::CopyBlockLink, _, cx| this.copy_block(false, cx)))
        .on_action(cx.listener(|this, _: &keys::CopyBlockEmbed, _, cx| this.copy_block(true, cx)))
        .on_action(cx.listener(|this, _: &crate::commands::actions::ManageLayouts, window, cx| {
            this.manage_layouts(window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::ResetPanels, window, cx| {
            this.reset_panels(window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::CopyPath, _, cx| {
            this.copy_active_path(false, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::CopyFullPath, _, cx| {
            this.copy_active_path(true, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::RevealInNavigation, window, cx| {
            this.reveal_active_file(window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::ShowInSystem, _, cx| {
            this.show_active_in_system(cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::OpenDefaultApp, _, cx| {
            this.open_active_in_default_app(cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::DeleteFile, window, cx| {
            this.delete_active_file(window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::Duplicate, window, cx| {
            this.duplicate_active_file(window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::MoveFile, window, cx| {
            this.move_active_file(window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::JumpToGroup, window, cx| {
            this.jump_to_group(window, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::CanvasSelect, _, cx| {
            this.board_tool(Tool::Select, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::CanvasConnector, _, cx| {
            this.board_tool(Tool::Connector, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::CanvasShape, _, cx| {
            this.board_tool(Tool::Shape(Shape::Card), cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::CanvasMindMap, _, cx| {
            this.board_tool(Tool::MindMap, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::CanvasPen, _, cx| {
            this.board_tool(Tool::Pen, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::CanvasHighlighter, _, cx| {
            this.board_tool(Tool::Highlighter, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::commands::actions::CanvasEraser, _, cx| {
            this.board_tool(Tool::Eraser, cx);
        }))
        .when(!isolated, |root| root.child(header))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_1()
                .min_h(px(0.))
                .overflow_hidden()
                .children(ribbon)
                .when(left_shown, |body| {
                    body.child(
                        div()
                            .w(px(self.fitted_width(Side::Left)))
                            .h_full()
                            .flex_shrink_0()
                            .track_focus(&self.chrome)
                            .child(self.dock_body(Side::Left, window, cx)),
                    )
                    .child(left_splitter)
                })
                .child(if isolated { self.isolated_note(window, cx) } else { centre })
                .when(links_shown, |this| {
                    this.child(right_splitter).child(
                        div().w(px(self.fitted_width(Side::Right))).h_full().flex_shrink_0().child(self.dock_body(
                            Side::Right,
                            window,
                            cx,
                        )),
                    )
                }),
        )
        .children(self.tab_drag_layer(cx))
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
            if this.splitter_drag.is_some() {
                this.drag_splitter(event.position, window, cx);
            }
        }))
        .on_scroll_wheel(cx.listener(|this, _, _, cx| this.preview_close(cx)))
        .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_splitter_drag(cx)))
        .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_splitter_drag(cx)))
        .capture_key_down(cx.listener(|this, event, _, cx| this.tab_menu_key(event, cx)))
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.drag_tab(event.position, cx)))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, event: &MouseUpEvent, window, cx| this.end_tab_drag(event.position, window, cx)),
        )
        .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, window, cx| this.end_tab_drag_out(window, cx)))
        .capture_key_down(cx.listener(|this, event, _, cx| this.tab_drag_key(event, cx)))
        .children(graph_menu)
        .children(board_menu)
        .children(base_menu)
        .children(tab_menu)
        .children(self.task_overlay(window, cx))
        .children(self.toolbar_menu(cx))
        .children(self.title_bar.popup_element(olivin_ui::theme(cx), window))
        .children(self.title_bar.resize_edges(window))
        .children(self.conflict_element(window, cx))
        .children(self.settings_view.clone())
        .children(self.recovery.view.clone())
        .children(self.about.clone())
        .children(self.preview_element(cx))
        .when_some(modal, |this, modal| {
            this.child(gpui::deferred(
                div()
                    .absolute()
                    .inset_0()
                    .child(div().absolute().inset_0().bg(theme.scrim).occlude().on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, window, cx| this.dismiss_modal(window, cx)),
                    ))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .pt(px(MODAL_TOP))
                            .child(div().occlude().child(modal)),
                    ),
            ))
        })
        .into_any_element()
    }
}

#[cfg(test)]
impl Workspace {
    pub(crate) fn told_files_for_test(&self) -> Vec<std::path::PathBuf> {
        self.told_files.borrow().clone()
    }

    pub(crate) fn chrome_colors_for_test(&self, cx: &App) -> [gpui::Hsla; 6] {
        let theme = olivin_ui::theme(cx);
        [
            crate::chrome_color(theme.surface, cx),
            crate::chrome_color(theme.surface, cx),
            crate::chrome_color(theme.tab_strip, cx),
            crate::chrome_color(theme.surface, cx),
            crate::chrome_color(theme.surface, cx),
            theme.background,
        ]
    }

    pub(crate) fn clear_status_for_test(&mut self) {
        self.status = None;
    }
    pub(crate) fn startup_notice_for_test(&self) -> bool {
        self.settings.as_ref().is_some_and(|(_, settings)| settings.startup_notice)
    }

    /// The tab titles and dirty marks, as the tab bar shows them, plus the active one.
    pub(crate) fn tabs_for_test(&self) -> Vec<(String, bool)> {
        self.tabs.iter().map(|tab| (tab.title(), tab.save.dirty)).collect()
    }

    pub(crate) fn view_titles_for_test(&self) -> Vec<String> {
        self.tabs.iter().filter(|tab| !tab.parked()).map(Tab::title).collect()
    }

    pub(crate) fn active_for_test(&self) -> Option<usize> {
        self.active
    }

    /// The last error or warning; `None` while the status bar shows the note count.
    pub(crate) fn status_for_test(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// The breadcrumb of the active tab, as the view header shows it.
    pub(crate) fn breadcrumb_for_test(&self) -> String {
        self.crumbs().into_iter().map(|(_, text)| text).collect::<Vec<String>>().join(" ")
    }

    /// What the status box says, the last message first.
    pub(crate) fn status_entries_for_test(&self, cx: &App) -> Vec<String> {
        self.status_entries(cx).into_iter().map(|(text, _)| text).chain(self.git_status_label()).collect()
    }

    pub(crate) fn sidebar_for_test(&self) -> &Entity<Sidebar> {
        &self.sidebar
    }

    /// The text of the active tab, when it is a note.
    pub(crate) fn text_for_test(&self, cx: &App) -> Option<String> {
        match &self.tabs.get(self.active?)?.kind {
            TabKind::Note(view) => Some(view.read(cx).text().to_string()),
            _ => None,
        }
    }

    /// How many cards the active whiteboard has.
    pub(crate) fn nodes_for_test(&self, cx: &App) -> Option<usize> {
        match &self.tabs.get(self.active?)?.kind {
            TabKind::Canvas(view) => Some(view.read(cx).doc().nodes.len()),
            _ => None,
        }
    }

    /// The file the active tab shows, unless it is the graph.
    pub(crate) fn active_path_for_test(&self) -> Option<String> {
        self.tabs.get(self.active?).and_then(Tab::path).map(|path| path.as_str().to_string())
    }

    /// The editor of the active tab, when it is a note.
    pub(crate) fn note_for_test(&self) -> Option<&Entity<Editor>> {
        match &self.tabs.get(self.active?)?.kind {
            TabKind::Note(view) => Some(view),
            _ => None,
        }
    }

    /// The options of every open note editor, in tab order.
    pub(crate) fn note_options_for_test(&self, cx: &App) -> Vec<EditorOptions> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.read(cx).options()),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn note_scales_for_test(&self, cx: &App) -> Vec<f32> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.read(cx).scale()),
                _ => None,
            })
            .collect()
    }

    /// Whether every open note editor hides the front matter, in tab order.
    pub(crate) fn note_properties_hidden_for_test(&self, cx: &App) -> Vec<bool> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.read(cx).properties_hidden()),
                _ => None,
            })
            .collect()
    }

    /// Whether every open note editor takes Vim keys, in tab order.
    pub(crate) fn note_vim_keys_for_test(&self, cx: &App) -> Vec<bool> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.read(cx).vim_keys()),
                _ => None,
            })
            .collect()
    }

    /// Whether every open note editor converts pasted HTML, in tab order.
    pub(crate) fn note_html_paste_for_test(&self, cx: &App) -> Vec<bool> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.read(cx).html_paste()),
                _ => None,
            })
            .collect()
    }

    /// The strict line breaks of every open note editor, in tab order.
    pub(crate) fn note_strict_line_breaks_for_test(&self, cx: &App) -> Vec<bool> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.read(cx).strict_line_breaks()),
                _ => None,
            })
            .collect()
    }

    /// The width of a tab of every open note editor, in tab order.
    pub(crate) fn note_tab_widths_for_test(&self, cx: &App) -> Vec<u8> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.read(cx).tab_width()),
                _ => None,
            })
            .collect()
    }

    /// How often the window was asked for its background.
    pub(crate) fn background_requests_for_test(&self) -> usize {
        self.background_requests
    }

    /// The mode of every open note editor, in tab order.
    #[cfg(test)]
    pub(crate) fn note_modes_for_test(&self, cx: &App) -> Vec<Mode> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.read(cx).mode()),
                _ => None,
            })
            .collect()
    }

    /// Prefer the focused graph when there are two.
    pub(crate) fn graph_for_test(&self) -> Option<&Entity<GraphView>> {
        match &self.tabs.get(self.index_of(&Target::Graph)?)?.kind {
            TabKind::Graph(view) => Some(view),
            _ => None,
        }
    }

    /// The links panel.
    pub(crate) fn links_for_test(&self) -> &Entity<LinksPanel> {
        &self.links
    }

    /// The outline panel.
    pub(crate) fn outline_for_test(&self) -> &Entity<Outline> {
        &self.outline
    }

    /// The footnotes panel.
    pub(crate) fn footnotes_for_test(&self) -> &Entity<Footnotes> {
        &self.footnotes
    }

    /// The tab of the right panel on screen.
    pub(crate) fn tags_for_test(&self) -> &Entity<TagsPanel> {
        &self.tags
    }

    #[cfg(test)]
    pub(crate) fn properties_for_test(&self) -> &Entity<PropertiesPanel> {
        &self.properties
    }

    #[cfg(test)]
    pub(crate) fn right_tab_for_test(&self) -> settings::RightTab {
        self.right_tab
    }

    /// Whether the links panel is on screen.
    pub(crate) fn links_shown_for_test(&self) -> bool {
        self.links_shown
    }

    /// The embeds an editor was last given, as `olivin-editor` keeps the rest private.
    pub(crate) fn embeds_for_test(&self) -> &[(Link, olivin_editor::Embed)] {
        &self.embeds_trace
    }

    /// What the file watcher calls with a batch of events.
    pub(crate) fn apply_events_for_test(&mut self, events: Vec<VaultEvent>, cx: &mut Context<Self>) {
        self.apply_events(events, cx);
    }

    /// The ids of the graph the graph view was last given.
    pub(crate) fn graph_ids_for_test(&self) -> Vec<String> {
        let mut ids: Vec<String> =
            self.graph_trace.graph.iter().flat_map(|graph| graph.nodes.iter().map(|node| node.id.clone())).collect();
        ids.sort();
        ids
    }

    /// How many times the graph view was given a graph.
    pub(crate) fn graph_sets_for_test(&self) -> usize {
        self.graph_trace.sets
    }

    pub(crate) fn graph_mode_for_test(&self) -> GraphMode {
        self.graph_mode
    }

    pub(crate) fn graph_bar_for_test(&self) -> &Entity<GraphBar> {
        &self.graph_bar
    }

    /// How many times graph.json was written.
    pub(crate) fn graph_writes_for_test(&self) -> usize {
        self.graph_trace.writes
    }

    /// The links of the graph the view was last given, as the ids they join.
    pub(crate) fn graph_edges_for_test(&self) -> Vec<(String, String)> {
        let Some(graph) = self.graph_trace.graph.as_ref() else { return Vec::new() };
        graph
            .edges
            .iter()
            .filter_map(|edge| {
                let source = graph.nodes.get(edge.source as usize)?.id.clone();
                let target = graph.nodes.get(edge.target as usize)?.id.clone();
                Some((source, target))
            })
            .collect()
    }

    /// The rows of the menu of a node, while it is open.
    pub(crate) fn graph_menu_rows_for_test(&self) -> Vec<&'static str> {
        let Some(menu) = self.graph_menu.as_ref() else { return Vec::new() };
        graph_menu::menu_rows(menu.id()).iter().map(|(label, _)| *label).collect()
    }

    /// The texts given to the whiteboard's file cards, when one is open.
    pub(crate) fn board_texts_for_test(&self) -> HashMap<String, String> {
        self.tabs
            .iter()
            .find_map(|tab| match &tab.kind {
                TabKind::Canvas(_) => Some(tab.file_texts.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The quick switcher, while it is on screen.
    pub(crate) fn switcher_for_test(&self) -> Option<&Entity<Switcher>> {
        self.switcher.as_ref()
    }

    pub(crate) fn session_for_test(&self) -> &Session {
        &self.session
    }

    pub(crate) fn settings_view_for_test(&self) -> Option<&Entity<SettingsView>> {
        self.settings_view.as_ref()
    }

    pub(crate) fn palette_for_test(&self) -> Option<&Entity<Palette>> {
        self.palette.as_ref()
    }

    pub(crate) fn theme_picker_for_test(&self) -> Option<&Entity<ThemePicker>> {
        self.theme_picker.as_ref()
    }

    /// The search panel, while it is on screen.
    pub(crate) fn search_for_test(&self) -> Option<&Entity<SearchPanel>> {
        self.search.as_ref().filter(|_| self.panel_shown(PanelKind::Search))
    }

    /// The text the search panel holds, while it is on screen.
    pub(crate) fn search_query_for_test(&self, cx: &App) -> String {
        self.search.as_ref().map(|panel| panel.read(cx).query().to_owned()).unwrap_or_default()
    }

    /// The whiteboard view, whichever tab it is in.
    pub(crate) fn whiteboard_for_test(&self) -> Option<&Entity<WhiteboardView>> {
        self.active.and_then(|index| self.tabs.get(index)).into_iter().chain(self.tabs.iter()).find_map(
            |tab| match &tab.kind {
                TabKind::Canvas(view) => Some(view),
                _ => None,
            },
        )
    }

    /// The widths of the sidebar and of the links panel.
    pub(crate) fn panel_widths_for_test(&self) -> (f32, f32) {
        (self.sidebar_width, self.links_width)
    }
}

/// The path `from` becomes when it is renamed to `name`: a file keeps its
/// extension, a folder takes the name as it is.
fn rename_target(from: &VaultPath, name: &str, is_dir: bool) -> Option<VaultPath> {
    let name = name.trim();
    if name.contains(['/', '\\']) {
        return None;
    }
    let new_name = match (is_dir, from.extension()) {
        (false, Some(extension)) => format!("{name}.{extension}"),
        _ => name.to_string(),
    };
    match from.parent() {
        Some(parent) => parent.join(&new_name),
        None => VaultPath::new(&new_name),
    }
}

/// Whether `path` is `root` or lies inside it.
fn below(path: &VaultPath, root: &VaultPath) -> bool {
    path == root || path.as_str().starts_with(&format!("{}/", root.as_str()))
}

/// Where `target` is in `tabs`, if it is there.
fn position<T: Borrow<Target>>(tabs: &[T], target: &Target) -> Option<usize> {
    tabs.iter().position(|tab| tab.borrow() == target)
}

/// The index to keep active after closing tab `closing` of `len` tabs: the
/// neighbour on the right, or the last tab when the closed one was the last.
fn active_after_close(len: usize, active: Option<usize>, closing: usize) -> Option<usize> {
    let active = active?;
    if active < closing {
        Some(active)
    } else if active > closing {
        Some(active - 1)
    } else if closing + 1 < len {
        Some(closing)
    } else {
        len.checked_sub(2)
    }
}

/// The index tab `index` takes when the tab at `from` moves to `to`.
fn moved_index(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && index <= to {
        index - 1
    } else if to <= index && index < from {
        index + 1
    } else {
        index
    }
}

/// The ribbon button of the agent window, there only while an agent is on.
const AGENT_RIBBON: (&str, &str, &str) = ("agent", "ribbon-agent", "Agent");

/// What the tab bar calls a tab.
fn title(target: &Target) -> String {
    match target {
        Target::File(path)
            if path.kind() == FileKind::Note || base_tab::is_base(path) || olivin_widgets::is_widget(path) =>
        {
            path.stem().to_string()
        }
        Target::File(path) => path.file_name().to_string(),
        Target::Graph => "Graph".to_string(),
        Target::Web(address) => web_tab::address_title(address),
        Target::Terminal(_) => "Terminal".to_string(),
        Target::Agent(_) => "Agent".to_string(),
        Target::Tasks(kind) => task_tab::title(*kind),
        Target::Git(target) => target.title(),
        Target::Empty => "New tab".to_string(),
        Target::Panel(panel) => panel.chrome().2.to_owned(),
    }
}

/// The icon a tab shows before its title, when its kind has one.
fn tab_icon(target: &Target) -> Option<IconName> {
    match target {
        Target::File(path) if path.kind() == FileKind::Canvas => Some(IconName::Layout),
        Target::File(path) if base_tab::is_base(path) => Some(IconName::Table),
        Target::File(path) if olivin_widgets::is_widget(path) => Some(IconName::Extensions),
        Target::Graph => Some(IconName::RepoForked),
        Target::Web(_) => Some(IconName::Window),
        Target::Terminal(_) => Some(IconName::Terminal),
        Target::Agent(_) => Some(IconName::Robot),
        Target::Tasks(_) => Some(IconName::Checklist),
        Target::Git(_) => Some(IconName::SourceControl),
        Target::File(_) | Target::Empty => None,
        Target::Panel(panel) => Some(panel.chrome().0),
    }
}

/// What a piece of the breadcrumb is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Crumb {
    /// A folder the place is in.
    Folder,
    /// The slash between two pieces.
    Separator,
    /// The place itself.
    Name,
}

/// The breadcrumb of a place: its folders, then its name.
fn crumbs(target: &Target) -> Vec<(Crumb, String)> {
    let path = match target {
        Target::Graph => return vec![(Crumb::Name, "Graph".to_string())],
        Target::Web(address) => return vec![(Crumb::Name, web_tab::address_title(address))],
        Target::Terminal(_) | Target::Agent(_) | Target::Tasks(_) => return vec![(Crumb::Name, title(target))],
        Target::Git(_) => return vec![(Crumb::Name, title(target))],
        Target::Empty => return vec![(Crumb::Name, "New tab".to_string())],
        Target::Panel(panel) => return vec![(Crumb::Name, panel.chrome().2.to_owned())],
        Target::File(path) => path,
    };
    let segments: Vec<&str> = path.as_str().split('/').filter(|part| !part.is_empty()).collect();
    let Some((_, folders)) = segments.split_last() else {
        return Vec::new();
    };
    let mut parts: Vec<(Crumb, String)> = Vec::new();
    for folder in folders {
        parts.push((Crumb::Folder, (*folder).to_string()));
        parts.push((Crumb::Separator, "/".to_string()));
    }
    parts.push((Crumb::Name, title(target)));
    parts
}

/// The name of a theme mode, as the user reads it.
fn mode_name(mode: &ThemeMode) -> &str {
    match mode {
        ThemeMode::System => "System",
        ThemeMode::Dark => "Dark",
        ThemeMode::Light => "Light",
        ThemeMode::Named(name) => name,
    }
}

/// An icon button of the ribbon that says what it does.
fn ribbon_button(id: &str, name: IconName, what: impl Into<SharedString> + 'static, theme: &Theme) -> Stateful<Div> {
    chrome_icon_button(id, name, theme, theme.text_muted, theme.text).tooltip(olivin_ui::tooltip(what))
}

/// The files a whiteboard shows on file cards, and how far each card is
/// narrowed, without repeats, in document order.
fn card_parts(doc: &CanvasDoc) -> Vec<(String, Option<String>)> {
    let mut parts: Vec<(String, Option<String>)> = Vec::new();
    for node in &doc.nodes {
        if node.kind != NodeType::File {
            continue;
        }
        let Some(file) = &node.file else { continue };
        let subpath = node.subpath.as_ref().map(|subpath| subpath.trim()).filter(|subpath| !subpath.is_empty());
        let part = (file.clone(), subpath.map(str::to_string));
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    parts
}

/// The key a whiteboard looks a card's text up by: the file, and the heading
/// or block the card is narrowed to.
fn part_key(file: &str, subpath: Option<&str>) -> String {
    match subpath {
        Some(subpath) => format!("{file}{subpath}"),
        None => file.to_string(),
    }
}

/// What activating a graph node does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum NodeAction {
    /// The node is a file in the vault.
    Open(VaultPath),
    /// The node is a link to a note that does not exist yet: create it.
    Create(String),
    /// A tag, or something that is not a path: nothing to open.
    Ignore,
}

/// Reads a [`olivin_core::GraphNode::id`].
fn node_action(id: &str) -> NodeAction {
    if let Some(target) = id.strip_prefix('?') {
        return NodeAction::Create(target.to_string());
    }
    if id.starts_with('#') {
        return NodeAction::Ignore;
    }
    match VaultPath::new(id) {
        Some(path) => NodeAction::Open(path),
        None => NodeAction::Ignore,
    }
}

/// What a click on a link in a note does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LinkAction {
    /// The link points at a file that exists.
    Open(VaultPath),
    /// The link names a note that does not exist yet: create it.
    Create(String),
    /// There is no target: nothing to do.
    Nothing,
}

/// Resolves `link`, which was written in `from`.
fn link_action(index: &LinkIndex, from: &VaultPath, link: &Link) -> LinkAction {
    let target = link.target.trim();
    if target.is_empty() {
        return if link.heading.is_some() { LinkAction::Open(from.clone()) } else { LinkAction::Nothing };
    }
    match index.resolve(target, from) {
        Some(path) => LinkAction::Open(path.clone()),
        None => LinkAction::Create(target.to_string()),
    }
}

/// Where a note called `target` goes: the folder `target` names, or else
/// `folder`, or else the root of the vault.
///
/// `None` when the target names no file at all.
fn note_place(folder: Option<&VaultPath>, target: &str) -> Option<(Option<VaultPath>, String)> {
    let target = target.trim();
    if target.is_empty() {
        return None;
    }
    match target.rsplit_once('/') {
        Some((parent, name)) if !name.is_empty() => {
            let parent = parent.trim().trim_start_matches('/');
            let parent = if parent.is_empty() { None } else { Some(VaultPath::new(parent)?) };
            Some((parent, name.to_string()))
        }
        _ => Some((folder.cloned(), target.to_string())),
    }
}

/// The warnings from loading the vault as one line, when there are any.
fn warnings_line(warnings: &[String]) -> Option<String> {
    if warnings.is_empty() {
        return None;
    }
    Some(warnings.join("; "))
}

#[cfg(test)]
mod workspace_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_core::LinkKind;

    fn path(name: &str) -> VaultPath {
        VaultPath::new(name).expect(name)
    }

    fn file(name: &str) -> Target {
        Target::File(path(name))
    }

    fn link(target: &str) -> Link {
        Link { kind: LinkKind::Wiki, target: target.to_string(), heading: None, alias: None, embed: false, range: 0..0 }
    }

    #[test]
    fn position_finds_the_tab_of_a_target() {
        let tabs = [file("a.md"), Target::Graph, file("b.canvas")];
        assert_eq!(position(&tabs, &file("b.canvas")), Some(2));
        assert_eq!(position(&tabs, &Target::Graph), Some(1));
        assert_eq!(position(&tabs, &file("c.md")), None);
    }

    #[test]
    fn closing_a_tab_keeps_a_neighbour_active() {
        assert_eq!(active_after_close(3, Some(0), 0), Some(0));
        assert_eq!(active_after_close(3, Some(2), 2), Some(1));
        assert_eq!(active_after_close(3, Some(0), 2), Some(0));
        assert_eq!(active_after_close(3, Some(2), 0), Some(1));
        assert_eq!(active_after_close(1, Some(0), 0), None);
        assert_eq!(active_after_close(2, Some(0), 0), Some(0));
        assert_eq!(active_after_close(3, None, 1), None);
    }

    #[test]
    fn moving_a_tab_keeps_the_other_tabs_indexes_in_step() {
        assert_eq!(moved_index(0, 0, 2), 2);
        assert_eq!(moved_index(1, 0, 2), 0);
        assert_eq!(moved_index(2, 0, 2), 1);
        assert_eq!(moved_index(0, 2, 0), 1);
        assert_eq!(moved_index(1, 2, 0), 2);
        assert_eq!(moved_index(1, 1, 1), 1);
    }

    #[test]
    fn renaming_a_file_keeps_its_extension() {
        assert_eq!(rename_target(&path("notes/idea.md"), "plan", false), Some(path("notes/plan.md")));
        assert_eq!(rename_target(&path("idea.canvas"), "board", false), Some(path("board.canvas")));
        assert_eq!(rename_target(&path("notes"), "drafts", true), Some(path("drafts")));
        assert_eq!(rename_target(&path("notes"), "..", true), None);
        assert_eq!(rename_target(&path("notes/idea.md"), "subfolder/plan", false), None);
    }

    #[test]
    fn below_covers_a_path_and_its_children() {
        assert!(below(&path("notes"), &path("notes")));
        assert!(below(&path("notes/a.md"), &path("notes")));
        assert!(!below(&path("notes2/a.md"), &path("notes")));
    }

    #[test]
    fn titles_name_what_a_tab_shows() {
        assert_eq!(title(&file("notes/idea.md")), "idea");
        assert_eq!(title(&file("boards/plan.canvas")), "plan.canvas");
        assert_eq!(title(&Target::Graph), "Graph");
    }

    #[test]
    fn node_action_reads_graph_ids() {
        assert_eq!(node_action("notes/a.md"), NodeAction::Open(path("notes/a.md")));
        assert_eq!(node_action("?missing note"), NodeAction::Create("missing note".to_string()));
        assert_eq!(node_action("#tag"), NodeAction::Ignore);
        assert_eq!(node_action(""), NodeAction::Ignore);
    }

    #[test]
    fn link_action_resolves_or_creates_a_note() {
        let mut index = LinkIndex::new();
        index.add_file(path("notes/a.md"));
        let from = path("notes/b.md");
        assert_eq!(link_action(&index, &from, &link("a")), LinkAction::Open(path("notes/a.md")));
        assert_eq!(link_action(&index, &from, &link("missing")), LinkAction::Create("missing".to_string()));
        assert_eq!(link_action(&index, &from, &link("")), LinkAction::Nothing);
        assert_eq!(link_action(&index, &from, &link("  ")), LinkAction::Nothing);
    }

    #[test]
    fn note_place_keeps_the_folder_a_target_names() {
        let from = path("notes/deep/a.md");
        let folder = from.parent();
        assert_eq!(note_place(folder.as_ref(), "new"), Some((Some(path("notes/deep")), "new".to_string())));
        assert_eq!(note_place(folder.as_ref(), "ideas/new"), Some((Some(path("ideas")), "new".to_string())));
        assert_eq!(note_place(None, "new"), Some((None, "new".to_string())));
        assert_eq!(note_place(None, " /new "), Some((None, "new".to_string())));
        assert_eq!(note_place(None, "  "), None);
    }

    #[test]
    fn warnings_line_joins_the_warnings() {
        assert_eq!(warnings_line(&[]), None);
        assert_eq!(warnings_line(&["a: bad".to_string()]), Some("a: bad".to_string()));
        assert_eq!(warnings_line(&["a".to_string(), "b".to_string()]), Some("a; b".to_string()));
    }

    #[test]
    fn save_state_tracks_the_last_change() {
        let mut save = SaveState::default();
        assert!(!save.dirty);
        let first = save.changed();
        assert!(save.dirty);
        let second = save.changed();
        assert!(!save.due(first));
        assert!(save.due(second));
        save.saved(true);
        assert!(!save.dirty);
        assert!(!save.due(second));
        save.changed();
        save.saved(false);
        assert!(save.dirty);
    }
}
