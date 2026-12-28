//! The settings: a modal with the sections at the left and the settings of the
//! open one at the right. It holds a copy of what it shows, tells the workspace
//! what changed and the workspace applies and saves it. Contract:
//! `docs/contracts.md`, "settings view".

use std::collections::BTreeSet;

use gpui::{
    AnyElement, App, BoxShadow, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding,
    KeyDownEvent, Keystroke, MouseButton, SharedString, Stateful, Subscription, Window, actions, deferred, div, point,
    prelude::*, px,
};
use olivin_core::VaultPath;
use olivin_editor::{Editor, EditorOptions, Mode};
use olivin_index::LinkFormat;
use olivin_ui::{
    FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, Hue, IconName, RADIUS_M, RADIUS_S, Theme, ThemeMode, icon,
    icon_button, theme,
};
use olivin_vault::{AttachmentPlace, NewNotePlace, Trash, VaultConfig, format, now};

use crate::commands::{self, Command, Hotkeys};
use crate::named;
use crate::settings;

#[path = "settings_agent_window.rs"]
pub(crate) mod agent_window;
#[path = "settings_agents.rs"]
mod agents;
#[path = "settings_appearance.rs"]
pub(crate) mod appearance;
#[path = "settings_editor.rs"]
mod editor;
#[path = "settings_features.rs"]
mod features;
#[path = "settings_files.rs"]
mod files;
#[path = "settings_general.rs"]
mod general;
#[path = "settings_hotkeys.rs"]
mod hotkeys;
#[path = "settings_interface.rs"]
mod interface;
#[path = "settings_kanban.rs"]
mod kanban;
#[path = "settings_search.rs"]
mod search;
#[path = "settings_tasks.rs"]
mod tasks;
#[path = "settings_toolbar.rs"]
mod toolbar;

pub(crate) use agents::AgentsInitial;
#[cfg(test)]
pub(crate) use agents::RuleList;

actions!(settings_view, [CloseSettings, CommitField, EscapeSettings, FocusSearch]);

/// The key context of the modal. While a key is awaited, `Capturing` is added.
const CONTEXT: &str = "Settings";
const IDLE: &str = "Settings && !Capturing";
pub(crate) const WIDTH: f32 = 860.;
pub(crate) const HEIGHT: f32 = 600.;
pub(crate) const MARGIN: f32 = 32.;
const FIELD_WIDTH: f32 = 220.;
/// The bar at the top of the right part, which holds the close button.
const CLOSE_BAR: f32 = 44.;
const TOGGLE: (f32, f32) = (34., 18.);
const KNOB: f32 = 14.;

/// Binds the keys of the modal. Call once at startup.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", EscapeSettings, Some(IDLE)),
        KeyBinding::new("secondary-,", CloseSettings, Some(IDLE)),
        KeyBinding::new("secondary-f", FocusSearch, Some(IDLE)),
        KeyBinding::new("enter", CommitField, Some(IDLE)),
    ]);
}

/// What the modal tells the workspace.
pub(crate) enum SettingsEvent {
    Close,
    ReviewTaskNotesFiles,
    Search(settings::Search),
    EditorMode(Mode),
    EditorOptions(EditorOptions),
    MentionsInNote(bool),
    PagePreview(bool),
    LoadWebPictures(bool),
    WebViewerLinks(bool),
    ConfirmDelete(bool),
    TabHeader(bool),
    Ribbon(bool),
    TranslucentWindow(bool),
    StartupNotice(bool),
    ModeInStatus(bool),
    FileIcons(bool),
    Toolbar(Box<crate::workspace::toolbar::Config>),
    InlineTitle(bool),
    FocusNewTabs(bool),
    RibbonButton {
        name: &'static str,
        shown: bool,
    },
    Theme(ThemeMode),
    LinkFormat(LinkFormat),
    WindowFrame(settings::WindowFrame),
    UpdateLinks(bool),
    UseWikilinks(bool),
    FontSize(u32),
    MaxBackgroundWidgets(u32),
    InterfaceFont(String),
    TextFont(String),
    MonospaceFont(String),
    WebSaveFolder(String),
    WebAdblock(bool),
    WebAdblockLists(String),
    WebAdblockRules(String),
    WebAdblockAllowed(String),
    /// Load every filter list now.
    WebAdblockUpdate,
    WebHistory(bool),
    WebHistoryAtEnd(bool),
    WebSavePictures(bool),
    TerminalShell(String),
    TerminalRestore(bool),
    TerminalRestoreLines(Option<usize>),
    TerminalSessions(String),
    TerminalFontSize(u8),
    AllFileTypes(bool),
    PropertiesHidden(bool),
    StrictLineBreaks(bool),
    ConvertPastedHtml(bool),
    VimKeys(bool),
    IndentVisualWidth(u8),
    Accent(Option<Hue>),
    DeletedFiles(Trash),
    Config(Box<VaultConfig>),
    Hotkeys(Hotkeys),
    ViewRecovery,
    ClearRecovery,
    GitInit,
    GitRemote(String),
    AgentsToggled,
    RebuildIndex,
    /// The stored object of a feature changed (`Settings::kanban` …): the whole new object.
    Feature(settings::Feature, serde_json::Map<String, serde_json::Value>),
    /// The whole new setting `agent_window` (`settings_agent_window.rs`).
    AgentWindow(serde_json::Map<String, serde_json::Value>),
}

/// What the modal starts from.
pub(crate) struct Initial {
    pub search: settings::Search,
    pub ocr_dir: Option<std::path::PathBuf>,
    pub editor_mode: Mode,
    pub editor_options: EditorOptions,
    pub mentions_in_note: bool,
    pub page_preview: bool,
    pub load_web_pictures: bool,
    pub web_viewer_links: bool,
    pub web_history: bool,
    pub web_history_clear_end: bool,
    pub web_save_pictures: bool,
    pub web_save_folder: String,
    pub web_adblock: bool,
    pub web_adblock_lists: String,
    pub web_adblock_rules: String,
    pub web_adblock_allowed: String,
    pub confirm_delete: bool,
    pub tab_header: bool,
    pub ribbon: bool,
    pub translucent_window: bool,
    pub startup_notice: bool,
    pub max_background_widgets: u32,
    pub startup_time: Option<String>,
    pub ribbon_hidden: BTreeSet<&'static str>,
    pub mode_in_status: bool,
    pub file_icons: bool,
    pub editing_toolbar: crate::workspace::toolbar::Config,
    pub inline_title: bool,
    pub focus_new_tabs: bool,
    pub theme: ThemeMode,
    pub link_format: LinkFormat,
    pub window_frame: settings::WindowFrame,
    pub update_links: bool,
    pub use_wikilinks: bool,
    pub font_size: u32,
    pub interface_font: String,
    pub text_font: String,
    pub monospace_font: String,
    pub terminal_shell: String,
    pub terminal_restore: bool,
    pub terminal_restore_lines: Option<usize>,
    pub terminal_sessions: String,
    pub terminal_font_size: u8,
    pub all_file_types: bool,
    pub properties_hidden: bool,
    pub strict_line_breaks: bool,
    pub convert_pasted_html: bool,
    pub vim_keys: bool,
    pub indent_visual_width: u8,
    pub deleted_files: Trash,
    pub config: VaultConfig,
    pub git_branch: Option<Result<String, olivin_vault::GitError>>,
    pub git_origin: String,
    /// The stored objects of the features.
    pub features: settings::Features,
    pub hotkeys: Hotkeys,
    pub agents: Option<AgentsInitial>,
    /// The setting `agent_window`, and what the workspace found so far (`settings_agent_window.rs`).
    pub agent_window: serde_json::Map<String, serde_json::Value>,
    pub agent_programs: Option<agent_window::Found>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Section {
    General,
    Editor,
    Toolbar,
    Search,
    Files,
    Appearance,
    Interface,
    Hotkeys,
    Daily,
    Templates,
    Unique,
    Recovery,
    Git,
    Terminal,
    Kanban,
    Tasks,
    TaskNotes,
    Agents,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Options,
    CoreFeatures,
}

type SectionEntry = (Section, &'static str, &'static str, IconName, Group);
const SECTIONS: [SectionEntry; 18] = [
    (Section::General, "general", "General", IconName::Info, Group::Options),
    (Section::Editor, "editor", "Editor", IconName::Edit, Group::Options),
    (Section::Toolbar, "editing-toolbar", "Editing toolbar", IconName::Bold, Group::Options),
    (Section::Search, "search", "Search", IconName::Search, Group::Options),
    (Section::Files, "files", "Files and links", IconName::Files, Group::Options),
    (Section::Appearance, "appearance", "Appearance", IconName::ColorMode, Group::Options),
    (Section::Interface, "interface", "Interface", IconName::Window, Group::Options),
    (Section::Hotkeys, "hotkeys", "Hotkeys", IconName::Code, Group::Options),
    (Section::Agents, "agents", "Agents", IconName::CircuitBoard, Group::Options),
    (Section::Daily, "daily", "Daily notes", IconName::Calendar, Group::CoreFeatures),
    (Section::Templates, "templates", "Templates", IconName::Copy, Group::CoreFeatures),
    (Section::Unique, "unique", "Unique notes", IconName::NewFile, Group::CoreFeatures),
    (Section::Recovery, "recovery", "File recovery", IconName::History, Group::CoreFeatures),
    (Section::Git, "git", "Git", IconName::GitMerge, Group::CoreFeatures),
    (Section::Terminal, "terminal", "Terminal", IconName::Terminal, Group::CoreFeatures),
    (Section::Kanban, "kanban", "Kanban", IconName::Layout, Group::CoreFeatures),
    (Section::Tasks, "tasks", "Tasks", IconName::Checklist, Group::CoreFeatures),
    (Section::TaskNotes, "task-notes", "Task notes", IconName::Tasklist, Group::CoreFeatures),
];

pub(crate) enum Item {
    /// Starts a new card; the text stands above it.
    Heading(&'static str),
    /// One setting. `key` names it: `settings-row-<key>` is its selector.
    Row { key: &'static str, title: &'static str, help: &'static str, control: AnyElement },
    /// What is no row: the list of hotkeys with its filter, the blocks of the page "Agents".
    Custom(AnyElement),
}

impl Item {
    fn row(key: &'static str, title: &'static str, help: &'static str, control: impl IntoElement) -> Self {
        Self::Row { key, title, help, control: control.into_any_element() }
    }
}

/// A text field of the modal.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum FieldId {
    NewFolder,
    AttachFolder,
    AttachSub,
    ExcludedFiles,
    InterfaceFont,
    TextFont,
    MonospaceFont,
    TerminalShell,
    TerminalRestoreLines,
    TerminalFontSize,
    WebSaveFolder,
    AdblockLists,
    AdblockRules,
    AdblockAllowed,
    DailyFormat,
    DailyFolder,
    DailyTemplate,
    TemplateFolder,
    TemplateDate,
    TemplateTime,
    UniqueFormat,
    UniqueFolder,
    UniqueTemplate,
    RecoveryEvery,
    RecoveryKeep,
    GitRemote,
    GitAutoMinutes,
    GitMessage,
    Weight(&'static str),
    Downranked,
    Filter,
    Search,
}

const FIELDS: [FieldId; 31] = [
    FieldId::Downranked,
    FieldId::NewFolder,
    FieldId::AttachFolder,
    FieldId::AttachSub,
    FieldId::ExcludedFiles,
    FieldId::InterfaceFont,
    FieldId::TextFont,
    FieldId::MonospaceFont,
    FieldId::TerminalShell,
    FieldId::TerminalRestoreLines,
    FieldId::TerminalFontSize,
    FieldId::WebSaveFolder,
    FieldId::AdblockLists,
    FieldId::AdblockRules,
    FieldId::AdblockAllowed,
    FieldId::DailyFormat,
    FieldId::DailyFolder,
    FieldId::DailyTemplate,
    FieldId::TemplateFolder,
    FieldId::TemplateDate,
    FieldId::TemplateTime,
    FieldId::UniqueFormat,
    FieldId::UniqueFolder,
    FieldId::UniqueTemplate,
    FieldId::RecoveryEvery,
    FieldId::RecoveryKeep,
    FieldId::GitRemote,
    FieldId::GitAutoMinutes,
    FieldId::GitMessage,
    FieldId::Filter,
    FieldId::Search,
];

impl FieldId {
    /// The name the test selector is made of, and the placeholder of the field.
    fn name(self) -> (&'static str, &'static str) {
        match self {
            Self::NewFolder => ("new-folder", "Folder, e.g. Inbox"),
            Self::AttachFolder => ("attachments-folder", "Folder, e.g. Files"),
            Self::AttachSub => ("attachments-sub", "Name, e.g. attachments"),
            Self::ExcludedFiles => ("excluded-files", "Archive, Projects/Old"),
            Self::InterfaceFont => ("interface-font", "Default"),
            Self::TextFont => ("text-font", "Default"),
            Self::MonospaceFont => ("monospace-font", "Default"),
            Self::TerminalShell => ("terminal-shell", "User's shell"),
            Self::TerminalRestoreLines => ("terminal-restore-lines", "All"),
            Self::TerminalFontSize => ("terminal-font-size", "13"),
            Self::WebSaveFolder => ("web-save-folder", "Folder, e.g. Clips"),
            Self::AdblockLists => ("web-adblock-lists", ""),
            Self::AdblockRules => ("web-adblock-rules", ""),
            Self::AdblockAllowed => ("web-adblock-allowed", ""),
            Self::DailyFormat => ("daily-format", "YYYY-MM-DD"),
            Self::DailyFolder => ("daily-folder", "Vault folder"),
            Self::DailyTemplate => ("daily-template", "No template"),
            Self::TemplateFolder => ("templates-folder", "No template folder"),
            Self::TemplateDate => ("templates-date", "YYYY-MM-DD"),
            Self::TemplateTime => ("templates-time", "HH:mm"),
            Self::UniqueFormat => ("unique-format", "YYYYMMDDHHmm"),
            Self::UniqueFolder => ("unique-folder", "Vault folder"),
            Self::UniqueTemplate => ("unique-template", "No template"),
            Self::RecoveryEvery => ("recovery-every", "Minutes"),
            Self::RecoveryKeep => ("recovery-keep", "Days"),
            Self::GitRemote => ("git-remote", "No remote"),
            Self::GitAutoMinutes => ("git-auto-minutes", "Minutes"),
            Self::GitMessage => ("git-message", "Notes {{date}} {{time}}"),
            Self::Weight(key) => (key, "0–20"),
            Self::Downranked => ("downranked", ""),
            Self::Filter => ("filter", "Filter"),
            Self::Search => ("search", "Search settings…"),
        }
    }

    fn is_saved(self) -> bool {
        !matches!(self, Self::Filter | Self::Search)
    }

    /// Whether the field holds one entry a line.
    fn is_lines(self) -> bool {
        matches!(self, Self::Downranked | Self::AdblockLists | Self::AdblockRules | Self::AdblockAllowed)
    }

    /// Whether the text is a date format, and so has a line under it with today in it.
    fn is_date_format(self) -> bool {
        matches!(self, Self::DailyFormat | Self::TemplateDate | Self::TemplateTime | Self::UniqueFormat)
    }
}

/// Where new notes or attachments go: the choice, which is more than the vault can hold
/// while its path is still to be typed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Place {
    Vault,
    Same,
    Sub,
    Folder,
}

fn new_place(config: &VaultConfig) -> Place {
    match config.new_notes {
        NewNotePlace::VaultRoot => Place::Vault,
        NewNotePlace::SameFolder => Place::Same,
        NewNotePlace::Folder(_) => Place::Folder,
    }
}

fn attachment_place(config: &VaultConfig) -> Place {
    match config.attachments {
        AttachmentPlace::VaultRoot => Place::Vault,
        AttachmentPlace::SameFolder => Place::Same,
        AttachmentPlace::Subfolder(_) => Place::Sub,
        AttachmentPlace::Folder(_) => Place::Folder,
    }
}

/// What the field shows for the value in `config`.
fn text_of(id: FieldId, config: &VaultConfig) -> String {
    let path = |path: &Option<VaultPath>| path.as_ref().map(|path| path.as_str().to_string()).unwrap_or_default();
    match id {
        FieldId::NewFolder => match &config.new_notes {
            NewNotePlace::Folder(folder) => folder.as_str().to_string(),
            _ => String::new(),
        },
        FieldId::AttachFolder => match &config.attachments {
            AttachmentPlace::Folder(folder) => folder.as_str().to_string(),
            _ => String::new(),
        },
        FieldId::AttachSub => match &config.attachments {
            AttachmentPlace::Subfolder(name) => name.clone(),
            _ => String::new(),
        },
        FieldId::ExcludedFiles => config.excluded.join(", "),
        FieldId::DailyFormat => config.daily.format.clone(),
        FieldId::DailyFolder => path(&config.daily.folder),
        FieldId::DailyTemplate => path(&config.daily.template),
        FieldId::TemplateFolder => path(&config.templates.folder),
        FieldId::TemplateDate => config.templates.date_format.clone(),
        FieldId::TemplateTime => config.templates.time_format.clone(),
        FieldId::UniqueFormat => config.unique.format.clone(),
        FieldId::UniqueFolder => path(&config.unique.folder),
        FieldId::UniqueTemplate => path(&config.unique.template),
        FieldId::RecoveryEvery => config.recovery.every_minutes.to_string(),
        FieldId::RecoveryKeep => config.recovery.keep_days.to_string(),
        FieldId::GitAutoMinutes => config.git.auto_minutes.to_string(),
        FieldId::GitMessage => config.git.message.clone(),
        FieldId::InterfaceFont
        | FieldId::TextFont
        | FieldId::MonospaceFont
        | FieldId::GitRemote
        | FieldId::Filter
        | FieldId::TerminalShell
        | FieldId::TerminalRestoreLines
        | FieldId::TerminalFontSize
        | FieldId::WebSaveFolder
        | FieldId::AdblockLists
        | FieldId::AdblockRules
        | FieldId::AdblockAllowed
        | FieldId::Weight(_)
        | FieldId::Downranked
        | FieldId::Search => String::new(),
    }
}

/// Puts `text` into `config` as the field says; `false` when the type cannot hold it.
fn apply(id: FieldId, text: &str, config: &mut VaultConfig) -> bool {
    let text = text.trim();
    let path = || VaultPath::new(text);
    // An empty path is "none"; one with `..` is wrong.
    let optional = || if text.is_empty() { Some(None) } else { path().map(Some) };
    let format = || (!text.is_empty()).then(|| text.to_string());
    let count = || text.parse::<u32>().ok().filter(|count| *count > 0);
    match id {
        FieldId::NewFolder => set(path(), |folder| config.new_notes = NewNotePlace::Folder(folder)),
        FieldId::AttachFolder => set(path(), |folder| config.attachments = AttachmentPlace::Folder(folder)),
        FieldId::AttachSub => {
            set(path(), |name| config.attachments = AttachmentPlace::Subfolder(name.as_str().to_string()))
        }
        FieldId::ExcludedFiles => {
            let mut seen = std::collections::BTreeSet::new();
            config.excluded = text
                .split(',')
                .map(|entry| entry.replace('\\', "/"))
                .map(|entry| entry.trim_matches(|c: char| c == '/' || c.is_whitespace()).to_owned())
                .filter(|entry| !entry.is_empty() && seen.insert(entry.clone()))
                .collect();
            true
        }
        FieldId::DailyFormat => set(format(), |format| config.daily.format = format),
        FieldId::DailyFolder => set(optional(), |folder| config.daily.folder = folder),
        FieldId::DailyTemplate => set(optional(), |template| config.daily.template = template),
        FieldId::TemplateFolder => set(optional(), |folder| config.templates.folder = folder),
        FieldId::TemplateDate => set(format(), |format| config.templates.date_format = format),
        FieldId::TemplateTime => set(format(), |format| config.templates.time_format = format),
        FieldId::UniqueFormat => set(format(), |format| config.unique.format = format),
        FieldId::UniqueFolder => set(optional(), |folder| config.unique.folder = folder),
        FieldId::UniqueTemplate => set(optional(), |template| config.unique.template = template),
        FieldId::RecoveryEvery => set(count(), |count| config.recovery.every_minutes = count),
        FieldId::RecoveryKeep => set(count(), |count| config.recovery.keep_days = count),
        FieldId::GitAutoMinutes => set(text.parse::<u32>().ok(), |minutes| config.git.auto_minutes = minutes),
        FieldId::GitMessage => {
            config.git.message = format().unwrap_or_else(|| olivin_vault::GitSync::default().message);
            true
        }
        FieldId::InterfaceFont
        | FieldId::TextFont
        | FieldId::MonospaceFont
        | FieldId::GitRemote
        | FieldId::Filter
        | FieldId::TerminalShell
        | FieldId::TerminalRestoreLines
        | FieldId::TerminalFontSize
        | FieldId::WebSaveFolder
        | FieldId::AdblockLists
        | FieldId::AdblockRules
        | FieldId::AdblockAllowed
        | FieldId::Weight(_)
        | FieldId::Downranked
        | FieldId::Search => true,
    }
}

fn set<T>(value: Option<T>, put: impl FnOnce(T)) -> bool {
    value.map(put).is_some()
}

/// A key press as the settings file spells it: `secondary` is Cmd on macOS and Ctrl elsewhere.
/// `None` for a modifier alone, and for a letter without any modifier (it could not be typed any more).
fn spell(stroke: &Keystroke) -> Option<String> {
    let modifiers = stroke.modifiers;
    if matches!(stroke.key.as_str(), "shift" | "control" | "alt" | "platform" | "function") {
        return None;
    }
    let (secondary, other) = if cfg!(target_os = "macos") {
        (modifiers.platform, modifiers.control.then_some("ctrl"))
    } else {
        (modifiers.control, modifiers.platform.then_some("super"))
    };
    let modified = secondary || other.is_some() || modifiers.alt || modifiers.function;
    if stroke.key.chars().count() == 1 && !modified {
        return None;
    }
    let parts = [
        secondary.then_some("secondary"),
        other,
        modifiers.alt.then_some("alt"),
        modifiers.shift.then_some("shift"),
        modifiers.function.then_some("fn"),
        Some(stroke.key.as_str()),
    ];
    let key = parts.into_iter().flatten().collect::<Vec<_>>().join("-");
    commands::is_key(&key).then_some(key)
}

/// One row of the hotkeys: a command, its key, and whether another command has the same key.
pub(crate) struct HotRow {
    pub id: &'static str,
    pub title: &'static str,
    pub key: Option<String>,
    pub clash: bool,
}

pub(crate) struct SettingsView {
    sections_scroll: gpui::ScrollHandle,
    body_scroll: gpui::ScrollHandle,
    search: settings::Search,
    ocr_dir: Option<std::path::PathBuf>,
    download: search::Download,
    focus: FocusHandle,
    /// Takes the focus while a key is awaited.
    capture: FocusHandle,
    section: Section,
    editor_mode: Mode,
    editor_options: EditorOptions,
    mentions_in_note: bool,
    page_preview: bool,
    load_web_pictures: bool,
    web_viewer_links: bool,
    web_history: bool,
    web_history_clear_end: bool,
    web_save_pictures: bool,
    web_adblock: bool,
    confirm_delete: bool,
    tab_header: bool,
    ribbon: bool,
    translucent_window: bool,
    startup_notice: bool,
    max_background_widgets: u32,
    startup_time: Option<String>,
    ribbon_hidden: BTreeSet<&'static str>,
    mode_in_status: bool,
    file_icons: bool,
    toolbar: toolbar::Page,
    inline_title: bool,
    focus_new_tabs: bool,
    theme: ThemeMode,
    link_format: LinkFormat,
    window_frame: settings::WindowFrame,
    update_links: bool,
    use_wikilinks: bool,
    font_size: u32,
    terminal_restore: bool,
    terminal_sessions: String,
    all_file_types: bool,
    properties_hidden: bool,
    strict_line_breaks: bool,
    convert_pasted_html: bool,
    vim_keys: bool,
    indent_visual_width: u8,
    config: VaultConfig,
    git_branch: Option<Result<String, olivin_vault::GitError>>,
    git_origin: String,
    hotkeys: Hotkeys,
    new_place: Place,
    attachment_place: Place,
    deleted_files: Trash,
    fields: Vec<(FieldId, Entity<Editor>)>,
    /// The fields whose text the type could not hold.
    errors: BTreeSet<FieldId>,
    /// The command whose key is awaited.
    waiting: Option<&'static str>,
    confirm_clear: bool,
    agents: Option<agents::AgentsSection>,
    /// The card "Agent window" of the page "Agents".
    agent_window: agent_window::Page,
    /// The stored objects of the features (`feature`, `set_feature`).
    features: settings::Features,
    /// The state of the page "Kanban" (`settings_kanban.rs`).
    kanban_page: kanban::Page,
    /// The state of the pages "Tasks" and "Task notes" (`settings_tasks.rs`).
    tasks_page: tasks::Page,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SettingsView {
    pub(crate) fn new(initial: Initial, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = Vec::new();
        let mut fields = Vec::new();
        let weights = settings::WEIGHTS.map(|weight| FieldId::Weight(weight.key));
        for id in FIELDS.into_iter().chain(weights) {
            let text = match id {
                FieldId::Weight(key) => search::weight_text(initial.search.weights, key),
                FieldId::Downranked => initial.search.boosts.downranked.join("\n"),
                FieldId::InterfaceFont => initial.interface_font.clone(),
                FieldId::TextFont => initial.text_font.clone(),
                FieldId::MonospaceFont => initial.monospace_font.clone(),
                FieldId::TerminalShell => initial.terminal_shell.clone(),
                FieldId::TerminalRestoreLines => {
                    initial.terminal_restore_lines.map(|lines| lines.to_string()).unwrap_or_default()
                }
                FieldId::WebSaveFolder => initial.web_save_folder.clone(),
                FieldId::AdblockLists => initial.web_adblock_lists.clone(),
                FieldId::AdblockRules => initial.web_adblock_rules.clone(),
                FieldId::AdblockAllowed => initial.web_adblock_allowed.clone(),
                FieldId::TerminalFontSize => initial.terminal_font_size.to_string(),
                FieldId::GitRemote => initial.git_origin.clone(),
                _ => text_of(id, &initial.config),
            };
            let editor = cx.new(|cx| {
                if id.is_lines() {
                    let mut editor = Editor::new(text, cx);
                    editor.set_mode(Mode::Source, cx);
                    editor
                } else {
                    Editor::single_line(text, id.name().1, cx)
                }
            });
            let handle = editor.read(cx).focus_handle(cx);
            // The preview and the border follow the field.
            subscriptions.push(cx.observe(&editor, |_, _, cx| cx.notify()));
            subscriptions.push(cx.on_focus(&handle, window, |_, _, cx| cx.notify()));
            if id == FieldId::Downranked {
                // Enter inserts a line in this editor rather than committing the field.
                subscriptions.push(cx.subscribe(&editor, move |this, _, event, cx| {
                    if matches!(event, olivin_editor::EditorEvent::Changed) {
                        this.commit(id, cx);
                    }
                }));
            } else if id.is_saved() {
                subscriptions.push(cx.on_blur(&handle, window, move |this, _, cx| this.commit(id, cx)));
            }
            fields.push((id, editor));
        }
        Self {
            focus: cx.focus_handle(),
            capture: cx.focus_handle(),
            sections_scroll: gpui::ScrollHandle::new(),
            body_scroll: gpui::ScrollHandle::new(),
            section: Section::General,
            search: initial.search,
            ocr_dir: initial.ocr_dir,
            download: search::Download::Idle,
            editor_mode: initial.editor_mode,
            editor_options: initial.editor_options,
            mentions_in_note: initial.mentions_in_note,
            page_preview: initial.page_preview,
            load_web_pictures: initial.load_web_pictures,
            web_viewer_links: initial.web_viewer_links,
            web_history: initial.web_history,
            web_history_clear_end: initial.web_history_clear_end,
            web_save_pictures: initial.web_save_pictures,
            web_adblock: initial.web_adblock,
            confirm_delete: initial.confirm_delete,
            tab_header: initial.tab_header,
            ribbon: initial.ribbon,
            translucent_window: initial.translucent_window,
            startup_notice: initial.startup_notice,
            max_background_widgets: initial.max_background_widgets,
            startup_time: initial.startup_time,
            ribbon_hidden: initial.ribbon_hidden,
            mode_in_status: initial.mode_in_status,
            file_icons: initial.file_icons,
            toolbar: toolbar::Page::new(initial.editing_toolbar, cx),
            inline_title: initial.inline_title,
            focus_new_tabs: initial.focus_new_tabs,
            theme: initial.theme,
            link_format: initial.link_format,
            window_frame: initial.window_frame,
            update_links: initial.update_links,
            use_wikilinks: initial.use_wikilinks,
            font_size: initial.font_size,
            terminal_restore: initial.terminal_restore,
            terminal_sessions: initial.terminal_sessions,
            all_file_types: initial.all_file_types,
            properties_hidden: initial.properties_hidden,
            strict_line_breaks: initial.strict_line_breaks,
            convert_pasted_html: initial.convert_pasted_html,
            vim_keys: initial.vim_keys,
            indent_visual_width: initial.indent_visual_width,
            new_place: new_place(&initial.config),
            attachment_place: attachment_place(&initial.config),
            deleted_files: initial.deleted_files,
            config: initial.config,
            git_branch: initial.git_branch,
            git_origin: initial.git_origin,
            hotkeys: initial.hotkeys,
            fields,
            errors: BTreeSet::new(),
            waiting: None,
            confirm_clear: false,
            agents: initial.agents.map(|init| agents::AgentsSection::new(init, window, cx)),
            agent_window: agent_window::Page::new(initial.agent_window, initial.agent_programs, window, cx),
            kanban_page: kanban::Page::new(&initial.features, window, cx),
            tasks_page: tasks::Page::new(&initial.features, window, cx),
            features: initial.features,
            _subscriptions: subscriptions,
        }
    }

    /// The stored object of a feature, as the page shows it.
    pub(crate) fn feature(&self, feature: settings::Feature) -> &serde_json::Map<String, serde_json::Value> {
        self.features.get(feature)
    }

    /// Sets one value of a feature's object and sends the whole object to the workspace, which stores it.
    pub(crate) fn set_feature(
        &mut self,
        feature: settings::Feature,
        key: &str,
        value: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        let object = self.features.get_mut(feature);
        object.insert(key.to_owned(), value);
        cx.emit(SettingsEvent::Feature(feature, object.clone()));
        cx.notify();
    }

    fn editor(&self, id: FieldId) -> Option<&Entity<Editor>> {
        self.fields.iter().find(|(field, _)| *field == id).map(|(_, editor)| editor)
    }

    pub(crate) fn text(&self, id: FieldId, cx: &App) -> String {
        self.editor(id).map(|editor| editor.read(cx).text().to_string()).unwrap_or_default()
    }

    /// Takes the settings of the vault as they are now. A field the user is typing in keeps its text.
    pub(crate) fn sync_config(&mut self, config: &VaultConfig, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.config, config.clone());
        for (id, editor) in &self.fields {
            let (before, now) = (text_of(*id, &old), text_of(*id, config));
            if before != now && editor.read(cx).text() == before {
                editor.update(cx, |editor, cx| editor.set_text(now, cx));
            }
        }
        if new_place(&old) != new_place(config) {
            self.new_place = new_place(config);
        }
        if attachment_place(&old) != attachment_place(config) {
            self.attachment_place = attachment_place(config);
        }
        cx.notify();
    }

    pub(crate) fn sync_git_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        self.config.git.on = on;
        cx.notify();
    }

    pub(crate) fn update_git(
        &mut self,
        branch: Option<Result<String, olivin_vault::GitError>>,
        origin: &str,
        cx: &mut Context<Self>,
    ) {
        self.git_branch = branch;
        if self.git_origin != origin
            && self.text(FieldId::GitRemote, cx) == self.git_origin
            && let Some(editor) = self.editor(FieldId::GitRemote)
        {
            editor.update(cx, |editor, cx| editor.set_text(origin.to_owned(), cx));
        }
        self.git_origin = origin.to_owned();
        cx.notify();
    }

    pub(crate) fn reject_busy_git_remote(&mut self, submitted: &str, cx: &mut Context<Self>) {
        let id = FieldId::GitRemote;
        if self.text(id, cx).trim() == submitted {
            let origin = self.git_origin.clone();
            self.sync_field(id, &origin, cx);
            self.errors.insert(id);
            cx.notify();
        }
    }

    /// Writes what the field says, when the type can hold it; marks the field when not.
    fn commit(&mut self, id: FieldId, cx: &mut Context<Self>) {
        if !id.is_saved() {
            return;
        }
        let text = self.text(id, cx);
        if matches!(id, FieldId::Weight(_) | FieldId::Downranked) {
            return self.commit_search(id, &text, cx);
        }
        if id == FieldId::GitRemote {
            let url = text.trim();
            if url != self.git_origin {
                self.errors.remove(&id);
                cx.emit(SettingsEvent::GitRemote(url.to_owned()));
                cx.notify();
            }
            return;
        }
        if id == FieldId::TerminalRestoreLines {
            let text = text.trim();
            let lines = text.parse::<usize>().ok();
            if text.is_empty() || lines.is_some() {
                self.errors.remove(&id);
                cx.emit(SettingsEvent::TerminalRestoreLines(lines));
            } else {
                self.errors.insert(id);
            }
            cx.notify();
            return;
        }
        if id == FieldId::TerminalFontSize {
            if let Ok(size) = text.trim().parse::<u8>()
                && size > 0
            {
                self.errors.remove(&id);
                self.sync_field(id, &size.to_string(), cx);
                cx.emit(SettingsEvent::TerminalFontSize(size));
            } else {
                self.errors.insert(id);
            }
            cx.notify();
            return;
        }
        let text_event: Option<fn(String) -> SettingsEvent> = match id {
            FieldId::InterfaceFont => Some(SettingsEvent::InterfaceFont),
            FieldId::TextFont => Some(SettingsEvent::TextFont),
            FieldId::MonospaceFont => Some(SettingsEvent::MonospaceFont),
            FieldId::TerminalShell => Some(SettingsEvent::TerminalShell),
            FieldId::WebSaveFolder => Some(SettingsEvent::WebSaveFolder),
            FieldId::AdblockLists => Some(SettingsEvent::WebAdblockLists),
            FieldId::AdblockRules => Some(SettingsEvent::WebAdblockRules),
            FieldId::AdblockAllowed => Some(SettingsEvent::WebAdblockAllowed),
            _ => None,
        };
        if let Some(event) = text_event {
            let value = text.trim().to_owned();
            self.sync_field(id, &value, cx);
            cx.emit(event(value));
            return;
        }
        let mut config = self.config.clone();
        if apply(id, &text, &mut config) {
            if id == FieldId::ExcludedFiles
                && let Some(editor) = self.editor(id)
            {
                let cleaned = text_of(id, &config);
                if text != cleaned {
                    editor.update(cx, |editor, cx| editor.set_text(cleaned, cx));
                }
            }
            self.errors.remove(&id);
            self.follow(id);
            self.store(config, cx);
        } else {
            self.errors.insert(id);
            cx.notify();
        }
    }

    /// Commits the field that has the focus: leaving a field writes it.
    fn commit_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.fields.iter().find(|(_, editor)| editor.read(cx).focus_handle(cx).is_focused(window));
        if let Some(id) = focused.map(|(id, _)| *id) {
            self.commit(id, cx);
            return;
        }
        self.commit_focused_agent_name(window, cx);
    }

    /// Commits on Enter: a vault field, a profile name, or a new agent rule.
    fn commit_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.fields.iter().find(|(_, editor)| editor.read(cx).focus_handle(cx).is_focused(window));
        if let Some(id) = focused.map(|(id, _)| *id) {
            self.commit(id, cx);
            return;
        }
        self.commit_focused_agent_enter(window, cx);
    }

    fn store(&mut self, config: VaultConfig, cx: &mut Context<Self>) {
        if config != self.config {
            self.config = config.clone();
            cx.emit(SettingsEvent::Config(Box::new(config)));
        }
        cx.notify();
    }

    fn write(&mut self, change: impl FnOnce(&mut VaultConfig), cx: &mut Context<Self>) {
        let mut config = self.config.clone();
        change(&mut config);
        self.store(config, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_focused(window, cx);
        // A theme previewed by the mouse under the pointer would stay on screen.
        appearance::put_back_preview(cx);
        cx.emit(SettingsEvent::Close);
    }

    fn clear_search(&self, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor(FieldId::Search).filter(|editor| !editor.read(cx).text().is_empty()) {
            editor.update(cx, |editor, cx| editor.set_text(String::new(), cx));
        }
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text(FieldId::Search, cx).is_empty() {
            self.close(window, cx);
        } else {
            self.commit_focused(window, cx);
            self.clear_search(cx);
            self.focus_search(window, cx);
        }
    }

    fn focus_search(&self, window: &mut Window, cx: &App) {
        if let Some(editor) = self.editor(FieldId::Search) {
            window.focus(&editor.read(cx).focus_handle(cx));
        }
    }

    pub(crate) fn open(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_focused(window, cx);
        self.clear_search(cx);
        appearance::put_back_preview(cx);
        if self.section != section {
            self.confirm_clear = false;
            self.clear_agent_confirm_remove();
        }
        self.section = section;
        self.waiting = None;
        if section == Section::Agents {
            self.reload_agents(window, cx);
        }
        cx.notify();
    }

    fn choose_new(&mut self, place: Place, cx: &mut Context<Self>) {
        self.new_place = place;
        match place {
            Place::Vault => self.write(|config| config.new_notes = NewNotePlace::VaultRoot, cx),
            Place::Same => self.write(|config| config.new_notes = NewNotePlace::SameFolder, cx),
            _ => self.commit_typed(FieldId::NewFolder, cx),
        }
    }

    fn choose_attachments(&mut self, place: Place, cx: &mut Context<Self>) {
        self.attachment_place = place;
        match place {
            Place::Vault => self.write(|config| config.attachments = AttachmentPlace::VaultRoot, cx),
            Place::Same => self.write(|config| config.attachments = AttachmentPlace::SameFolder, cx),
            Place::Sub => self.commit_typed(FieldId::AttachSub, cx),
            Place::Folder => self.commit_typed(FieldId::AttachFolder, cx),
        }
    }

    /// A choice that needs a path takes the one already typed; without one it waits for it.
    fn commit_typed(&mut self, id: FieldId, cx: &mut Context<Self>) {
        if self.text(id, cx).trim().is_empty() {
            cx.notify();
        } else {
            self.commit(id, cx);
        }
    }

    /// Notes a place was written by its field, so the choice follows.
    fn follow(&mut self, id: FieldId) {
        match id {
            FieldId::NewFolder => self.new_place = Place::Folder,
            FieldId::AttachFolder => self.attachment_place = Place::Folder,
            FieldId::AttachSub => self.attachment_place = Place::Sub,
            _ => {}
        }
    }

    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.editor_mode = mode;
        cx.emit(SettingsEvent::EditorMode(mode));
        cx.notify();
    }

    fn set_theme(&mut self, theme: ThemeMode, cx: &mut Context<Self>) {
        self.theme = theme.clone();
        cx.emit(SettingsEvent::Theme(theme));
        cx.notify();
    }

    pub(crate) fn sync_note_settings(&mut self, settings: &settings::Settings, cx: &mut Context<Self>) {
        self.link_format = settings.link_format;
        self.update_links = settings.update_links;
        self.use_wikilinks = settings.use_wikilinks;
        self.font_size = settings.font_size;
        self.properties_hidden = settings.properties_hidden;
        self.strict_line_breaks = settings.strict_line_breaks;
        self.convert_pasted_html = settings.convert_pasted_html;
        self.vim_keys = settings.vim_keys;
        self.indent_visual_width = settings.indent_visual_width;
        cx.notify();
    }

    pub(crate) fn sync_field(&mut self, id: FieldId, value: &str, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor(id)
            && editor.read(cx).text() != value
        {
            editor.update(cx, |editor, cx| editor.set_text(value.to_owned(), cx));
        }
    }

    pub(crate) fn sync_all_file_types(&mut self, show: bool, cx: &mut Context<Self>) {
        self.all_file_types = show;
        cx.notify();
    }

    pub(crate) fn sync_inline_title(&mut self, show: bool, cx: &mut Context<Self>) {
        self.inline_title = show;
        cx.notify();
    }

    fn set_deleted_files(&mut self, trash: Trash, cx: &mut Context<Self>) {
        self.deleted_files = trash;
        cx.emit(SettingsEvent::DeletedFiles(trash));
        cx.notify();
    }

    fn toggle_mentions(&mut self, cx: &mut Context<Self>) {
        self.mentions_in_note = !self.mentions_in_note;
        cx.emit(SettingsEvent::MentionsInNote(self.mentions_in_note));
        cx.notify();
    }

    fn toggle_page_preview(&mut self, cx: &mut Context<Self>) {
        self.page_preview = !self.page_preview;
        cx.emit(SettingsEvent::PagePreview(self.page_preview));
        cx.notify();
    }

    fn toggle_web_pictures(&mut self, cx: &mut Context<Self>) {
        self.load_web_pictures = !self.load_web_pictures;
        cx.emit(SettingsEvent::LoadWebPictures(self.load_web_pictures));
        cx.notify();
    }

    fn toggle_web_viewer_links(&mut self, cx: &mut Context<Self>) {
        self.web_viewer_links = !self.web_viewer_links;
        cx.emit(SettingsEvent::WebViewerLinks(self.web_viewer_links));
        cx.notify();
    }

    fn toggle_web_history(&mut self, cx: &mut Context<Self>) {
        self.web_history = !self.web_history;
        cx.emit(SettingsEvent::WebHistory(self.web_history));
        cx.notify();
    }

    fn toggle_web_history_at_end(&mut self, cx: &mut Context<Self>) {
        self.web_history_clear_end = !self.web_history_clear_end;
        cx.emit(SettingsEvent::WebHistoryAtEnd(self.web_history_clear_end));
        cx.notify();
    }

    fn toggle_web_save_pictures(&mut self, cx: &mut Context<Self>) {
        self.web_save_pictures = !self.web_save_pictures;
        cx.emit(SettingsEvent::WebSavePictures(self.web_save_pictures));
        cx.notify();
    }

    fn toggle_web_adblock(&mut self, cx: &mut Context<Self>) {
        self.web_adblock = !self.web_adblock;
        cx.emit(SettingsEvent::WebAdblock(self.web_adblock));
        cx.notify();
    }

    fn toggle_confirm_delete(&mut self, cx: &mut Context<Self>) {
        self.confirm_delete = !self.confirm_delete;
        cx.emit(SettingsEvent::ConfirmDelete(self.confirm_delete));
        cx.notify();
    }

    fn toggle_tab_header(&mut self, cx: &mut Context<Self>) {
        self.tab_header = !self.tab_header;
        cx.emit(SettingsEvent::TabHeader(self.tab_header));
        cx.notify();
    }

    fn toggle_ribbon(&mut self, cx: &mut Context<Self>) {
        self.ribbon = !self.ribbon;
        cx.emit(SettingsEvent::Ribbon(self.ribbon));
        cx.notify();
    }

    fn wait_for_key(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.waiting = Some(id);
        window.focus(&self.capture);
        cx.notify();
    }

    /// The key press that was awaited: `escape` leaves the key as it was, `backspace` takes it away.
    fn captured(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self.waiting.and_then(commands::find) else { return };
        let plain = !stroke.modifiers.modified();
        match stroke.key.as_str() {
            "escape" if plain => {}
            "backspace" if plain => self.set_key(command, None, cx),
            _ => match spell(stroke) {
                Some(key) => self.set_key(command, Some(key), cx),
                // A modifier alone, or a key that cannot be bound: keep waiting.
                None => return,
            },
        }
        self.waiting = None;
        window.focus(&self.focus);
        cx.notify();
    }

    /// Gives `command` this key; the default key is no entry in the file.
    fn set_key(&mut self, command: &Command, key: Option<String>, cx: &mut Context<Self>) {
        if key.as_deref() == command.key {
            self.hotkeys.remove(command.id);
        } else {
            self.hotkeys.insert(command.id.to_string(), key);
        }
        cx.emit(SettingsEvent::Hotkeys(self.hotkeys.clone()));
    }

    fn reset_key(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.hotkeys.remove(id).is_some() {
            cx.emit(SettingsEvent::Hotkeys(self.hotkeys.clone()));
            cx.notify();
        }
    }

    /// A plain button; the chosen one is `accent_text` on `control`.
    fn button(
        &self,
        key: &str,
        label: impl Into<SharedString>,
        chosen: bool,
        click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme(cx);
        named(div(), key)
            .px(px(10.))
            .py(px(4.))
            .rounded(RADIUS_S)
            .cursor_pointer()
            .whitespace_nowrap()
            .text_size(FONT_UI_SMALL)
            .when(chosen, |button| button.bg(theme.control))
            .text_color(if chosen { theme.accent_text } else { theme.text_muted })
            .hover(|style| style.bg(theme.control_hover))
            .child(label.into())
            .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
    }

    /// The switch of the graph filters.
    fn switch(
        &self,
        key: &str,
        on: bool,
        click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme(cx);
        named(div(), key)
            .flex()
            .items_center()
            .flex_shrink_0()
            .p(px(2.))
            .w(px(TOGGLE.0))
            .h(px(TOGGLE.1))
            .rounded_full()
            .cursor_pointer()
            .when(on, |this| this.justify_end())
            .bg(if on { theme.accent } else { theme.control })
            .child(div().flex_shrink_0().size(px(KNOB)).rounded_full().bg(if on {
                theme.on_accent
            } else {
                theme.text_muted
            }))
            .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
    }

    fn editor_switch(
        &self,
        key: &str,
        option: fn(&mut EditorOptions) -> &mut bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut options = self.editor_options;
        self.switch(
            key,
            *option(&mut options),
            move |this, _, cx| {
                let flag = option(&mut this.editor_options);
                *flag = !*flag;
                cx.emit(SettingsEvent::EditorOptions(this.editor_options));
                cx.notify();
            },
            cx,
        )
        .into_any_element()
    }

    /// The text field; its border is `error` while the type could not hold its text.
    fn field(&self, id: FieldId, window: &Window, cx: &App) -> Stateful<Div> {
        let theme = theme(cx);
        let focused = self.editor(id).is_some_and(|editor| editor.read(cx).focus_handle(cx).is_focused(window));
        let border = if self.errors.contains(&id) {
            theme.error
        } else if focused {
            theme.accent
        } else {
            theme.border
        };
        let prefix = match id {
            FieldId::InterfaceFont | FieldId::TextFont | FieldId::MonospaceFont | FieldId::GitRemote => "settings",
            _ => "settings-field",
        };
        let field = named(div(), format!("{prefix}-{}", id.name().0))
            .flex()
            .items_center()
            .w(px(FIELD_WIDTH))
            .h(px(28.))
            .px(px(8.))
            .rounded(RADIUS_S)
            .bg(theme.background)
            .border_1()
            .border_color(border)
            .when_else(
                id == FieldId::Search,
                |field| {
                    field
                        .gap_2()
                        .child(icon(IconName::Search).size(px(16.)).flex_shrink_0().text_color(theme.text_muted))
                        .child(div().flex_1().min_w(px(0.)).h_full().children(self.editor(id).cloned()))
                },
                |field| field.children(self.editor(id).cloned()),
            );
        if id == FieldId::GitRemote && self.errors.contains(&id) {
            div().id("git-remote-with-error").flex().flex_col().gap_1().child(field).child(
                named(div(), "settings-git-remote-error")
                    .w(px(FIELD_WIDTH))
                    .text_size(FONT_UI_SMALLER)
                    .text_color(theme.error)
                    .child("Git is busy. Remote not changed."),
            )
        } else {
            field
        }
    }

    /// What today looks like in the date format typed in the field.
    pub(crate) fn preview(&self, id: FieldId, cx: &App) -> String {
        format(&now(), self.text(id, cx).trim())
    }

    /// A field, and under it today in its format when it is one.
    fn field_with_preview(&self, id: FieldId, window: &Window, cx: &App) -> AnyElement {
        let theme = theme(cx);
        div()
            .flex()
            .flex_col()
            .items_end()
            .gap_1()
            .child(self.field(id, window, cx))
            .when(id.is_date_format(), |this| {
                this.child(
                    named(div(), format!("settings-preview-{}", id.name().0))
                        .text_size(FONT_UI_SMALLER)
                        .text_color(theme.text_muted)
                        .child(self.preview(id, cx)),
                )
            })
            .into_any_element()
    }

    fn items(&self, section: Section, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        match section {
            Section::General => self.general_items(cx),
            Section::Editor => self.editor_items(cx),
            Section::Toolbar => self.toolbar_items(window, cx),
            Section::Search => self.search_items(window, cx),
            Section::Files => self.files_items(window, cx),
            Section::Appearance => self.appearance_items(window, cx),
            Section::Interface => self.interface_items(cx),
            Section::Hotkeys => self.hotkey_items(window, cx),
            Section::Daily => self.daily_items(window, cx),
            Section::Templates => self.templates_items(window, cx),
            Section::Unique => self.unique_items(window, cx),
            Section::Recovery => self.recovery_items(window, cx),
            Section::Terminal => self.terminal_items(window, cx),
            Section::Git => self.git_items(window, cx),
            Section::Kanban => self.kanban_items(window, cx),
            Section::Tasks => self.tasks_items(window, cx),
            Section::TaskNotes => self.task_notes_items(window, cx),
            Section::Agents => {
                let mut items = vec![Item::Custom(self.agent_window_card(window, cx))];
                items.extend(self.agent_items(window, cx));
                items
            }
        }
    }

    fn sections(&self) -> impl Iterator<Item = SectionEntry> + '_ {
        SECTIONS.into_iter()
    }

    fn search_results(&self, query: &str, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let matches = |text: &str| text.to_lowercase().contains(query);
        let mut results = Vec::new();
        for (section, key, name, ..) in self.sections() {
            let items = self.items(section, window, cx);
            let custom_only = !items.is_empty() && items.iter().all(|item| matches!(item, Item::Custom(_)));
            if custom_only && matches(name) {
                results.push(Item::Heading(name));
                results.push(Item::row(
                    key,
                    name,
                    "",
                    self.button(
                        &format!("settings-open-{key}"),
                        "Open",
                        false,
                        move |this, window, cx| this.open(section, window, cx),
                        cx,
                    ),
                ));
            } else {
                let mut matching = items
                    .into_iter()
                    .filter(|item| matches!(item, Item::Row { title, help, .. } if matches(title) || matches(help)))
                    .peekable();
                if matching.peek().is_some() {
                    results.push(Item::Heading(name));
                    results.extend(matching);
                }
            }
        }
        results
    }

    fn section_list(&self, searching: bool, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme(cx).clone();
        let mut column = named(div(), "settings-sections")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(220.))
            .p(px(8.))
            .gap(px(12.))
            .overflow_y_scroll()
            .track_scroll(&self.sections_scroll)
            .border_r_1()
            .border_color(colors.border)
            .child(self.field(FieldId::Search, window, cx).w_full().h(px(30.)).flex_shrink_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus_search(window, cx);
                    window.prevent_default();
                }),
            ));
        for (group, key, title) in
            [(Group::Options, "options", "Options"), (Group::CoreFeatures, "core-features", "Core features")]
        {
            let mut list = div().flex().flex_col().flex_shrink_0().child(
                named(div(), format!("settings-group-{key}"))
                    .h(px(24.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .text_size(FONT_UI_SMALLER)
                    .text_color(colors.text_faint)
                    .child(title),
            );
            for (section, key, name, picture, _) in self.sections().filter(|entry| entry.4 == group) {
                let open = !searching && self.section == section;
                let color = if open { colors.text } else { colors.text_muted };
                list = list.child(
                    named(div(), format!("settings-section-{key}"))
                        .h(px(30.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded(RADIUS_S)
                        .cursor_pointer()
                        .text_size(FONT_UI_SMALL)
                        .when(open, |row| row.bg(colors.control))
                        .text_color(color)
                        .hover(|style| style.bg(if open { colors.control } else { colors.surface_hover }))
                        .child(icon(picture).size(px(16.)).flex_shrink_0().text_color(color))
                        .child(name)
                        .on_click(cx.listener(move |this, _, window, cx| this.open(section, window, cx))),
                );
            }
            column = column.child(list);
        }
        column
    }
}

fn button_group(buttons: Vec<Stateful<Div>>) -> Div {
    div().flex().flex_wrap().justify_end().gap_1().children(buttons)
}

/// One setting: its name and what it does at the left, its control at the right.
fn settings_row(title: &'static str, help: &'static str, control: AnyElement, theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .min_h(px(44.))
        .py(px(8.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .child(div().text_size(FONT_UI_SMALL).text_color(theme.text).child(title))
                .when(!help.is_empty(), |text| {
                    text.child(div().text_size(FONT_UI_SMALLER).text_color(theme.text_muted).child(help))
                }),
        )
        .child(div().flex_none().max_w(px(380.)).child(control))
}

fn draw_items(items: Vec<Item>, theme: &Theme) -> Vec<AnyElement> {
    let mut content = Vec::new();
    let mut rows = Vec::new();
    let mut heading = None;
    let card = |heading: Option<&str>, rows| {
        div()
            .flex()
            .flex_col()
            .when_some(heading, |card, title| {
                card.child(
                    div()
                        .mb(px(8.))
                        .text_size(FONT_UI_SMALL)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(title.to_owned()),
                )
            })
            .child(div().rounded(RADIUS_M).bg(theme.background).border_1().border_color(theme.border).children(rows))
            .into_any_element()
    };
    let mut items = items.into_iter().peekable();
    while let Some(item) = items.next() {
        match item {
            Item::Heading(title) => heading = Some(title),
            Item::Custom(element) => content.push(element),
            Item::Row { key, title, help, control } => {
                rows.push(
                    named(settings_row(title, help, control, theme), format!("settings-row-{key}"))
                        .px(px(12.))
                        .when(!rows.is_empty(), |row| row.border_t_1().border_color(theme.border))
                        .into_any_element(),
                );
                if !matches!(items.peek(), Some(Item::Row { .. })) {
                    content.push(card(heading.take(), std::mem::take(&mut rows)));
                }
            }
        }
    }
    content
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width - px(2. * MARGIN)).clamp(0., WIDTH);
        let height = f32::from(viewport.height - px(2. * MARGIN)).clamp(0., HEIGHT);
        let query = self.text(FieldId::Search, cx).trim().to_lowercase();
        let searching = !query.is_empty();
        let items =
            if searching { self.search_results(&query, window, cx) } else { self.items(self.section, window, cx) };
        let empty = searching && items.is_empty();
        let name = self.sections().find(|(section, ..)| *section == self.section).map_or("", |(_, _, name, ..)| name);
        let capturing = self.waiting.is_some();

        let sections = self.section_list(searching, window, cx);
        // The bar holds the close button, the page scrolls below it and is cut at its lower edge.
        let content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .child(
                named(div(), "settings-bar")
                    .flex_none()
                    .h(px(CLOSE_BAR))
                    .flex()
                    .items_start()
                    .justify_end()
                    .pt(px(12.))
                    .pr(px(12.))
                    .child(
                        icon_button("settings-close", IconName::Close, cx)
                            .debug_selector(|| "settings-close".to_string())
                            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                    ),
            )
            .child(
                named(div(), "settings-body")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&self.body_scroll)
                    .p(px(24.))
                    .when(!searching, |body| {
                        body.child(
                            div()
                                .mb(px(16.))
                                .text_size(FONT_UI_MEDIUM)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(name),
                        )
                    })
                    .when(empty, |body| {
                        body.child(
                            named(div(), "settings-no-results")
                                .text_size(FONT_UI_SMALL)
                                .text_color(theme.text_muted)
                                .child("No settings found."),
                        )
                    })
                    .child(div().flex().flex_col().gap(px(16.)).children(draw_items(items, &theme))),
            );
        let panel = div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseSettings, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &EscapeSettings, window, cx| this.escape(window, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| this.focus_search(window, cx)))
            .on_action(cx.listener(|this, _: &CommitField, window, cx| this.commit_enter(window, cx)))
            .occlude()
            .flex()
            .flex_row()
            .w(px(width))
            .h(px(height))
            .bg(theme.surface)
            .text_color(theme.text)
            .border_1()
            .border_color(theme.border)
            .rounded(RADIUS_M)
            .overflow_hidden()
            .shadow(vec![BoxShadow {
                color: theme.shadow,
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
            }])
            .relative()
            .child(sections)
            .child(olivin_ui::scrollbar("settings-sections-bar", gpui::Axis::Vertical, &self.sections_scroll))
            .child(content)
            .child(olivin_ui::scrollbar("settings-body-bar", gpui::Axis::Vertical, &self.body_scroll))
            // The element that takes the focus while a key is awaited.
            .child(div().track_focus(&self.capture).when(capturing, |this| this.key_context("Capturing")).on_key_down(
                cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.captured(&event.keystroke, window, cx);
                }),
            ));
        deferred(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(theme.scrim)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close(window, cx))),
                )
                .child(div().absolute().inset_0().flex().items_center().justify_center().child(panel)),
        )
    }
}

#[cfg(test)]
impl SettingsView {
    pub(crate) fn font_size_for_test(&self) -> u32 {
        self.font_size
    }

    #[cfg(test)]
    pub(crate) fn indent_visual_width_for_test(&self) -> u8 {
        self.indent_visual_width
    }

    #[cfg(test)]
    pub(crate) fn strict_line_breaks_for_test(&self) -> bool {
        self.strict_line_breaks
    }

    #[cfg(test)]
    pub(crate) fn convert_pasted_html_for_test(&self) -> bool {
        self.convert_pasted_html
    }

    #[cfg(test)]
    pub(crate) fn vim_keys_for_test(&self) -> bool {
        self.vim_keys
    }

    pub(crate) fn section_for_test(&self) -> Section {
        self.section
    }

    pub(crate) fn error_for_test(&self, id: FieldId) -> bool {
        self.errors.contains(&id)
    }

    pub(crate) fn waiting_for_test(&self) -> Option<&'static str> {
        self.waiting
    }

    pub(crate) fn hot_rows_for_test(&self, cx: &App) -> Vec<HotRow> {
        self.hot_rows(cx)
    }
}
