//! The user's settings, one small JSON file beside the vault list.

use std::path::{Path, PathBuf};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

use olivin_editor::{EditorOptions, Mode};
use olivin_index::{Boosts, FieldWeights, LinkFormat, Recency, SearchSort};
use olivin_ui::{Hue, ThemeCatalog, ThemeMode};
use olivin_vault::Trash;

use crate::search_panel::{sort_from_key, sort_key};
use crate::tree_sort::TreeSort;

pub(crate) fn font_family(name: &str) -> Option<gpui::SharedString> {
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned().into())
}

/// The default width of the sidebar (or the search panel in its place).
pub(crate) const SIDEBAR_WIDTH: f32 = 260.;
/// The default width of the links panel.
pub(crate) const LINKS_WIDTH: f32 = 240.;
/// The narrowest a panel can be made, and the widest.
pub(crate) const MIN_PANEL_WIDTH: f32 = 40.;
pub(crate) const DEFAULT_FONT_SIZE: u32 = 16;
pub(crate) const DEFAULT_TERMINAL_FONT_SIZE: u8 = 13;
pub(crate) const MIN_FONT_SIZE: u32 = 1;
pub(crate) const DEFAULT_BACKGROUND_WIDGETS: u32 = 6;
pub(crate) const DEFAULT_INDENT_WIDTH: u8 = 4;
pub(crate) const MIN_INDENT_WIDTH: u8 = 1;

/// The key of the agent window's setting, which the agent API must not see.
pub(crate) const AGENT_WINDOW: &str = "agent_window";

/// The ribbon button names, settings row keys and titles, in ribbon order.
pub(crate) const RIBBON_BUTTONS: [(&str, &str, &str); 6] = [
    ("switcher", "ribbon-switcher", "Quick switcher"),
    ("graph", "ribbon-graph", "Graph"),
    ("whiteboard", "ribbon-whiteboard", "New whiteboard"),
    ("web-viewer", "ribbon-web-viewer", "Web viewer"),
    ("terminal", "ribbon-terminal", "Terminal"),
    ("theme", "ribbon-theme", "Theme"),
];

pub(crate) fn link_format_name(format: LinkFormat) -> &'static str {
    match format {
        LinkFormat::Shortest => "shortest",
        LinkFormat::Relative => "relative",
        LinkFormat::Absolute => "absolute",
    }
}

pub(crate) fn accent_name(accent: Option<Hue>) -> &'static str {
    accent.map_or("default", Hue::as_str)
}

/// The style of the window's frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WindowFrame {
    /// The frame of the app: the header reaches into the title bar.
    #[default]
    Custom,
    /// The frame of the operating system, above the header.
    Native,
}

pub(crate) fn window_frame_name(frame: WindowFrame) -> &'static str {
    match frame {
        WindowFrame::Custom => "custom",
        WindowFrame::Native => "native",
    }
}

/// The tab the right panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RightTab {
    #[default]
    Links,
    Outline,
    Tags,
    Properties,
    Footnotes,
    Git,
    GitHistory,
}

impl RightTab {
    /// The name of the tab, as the settings file spells it.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Links => "links",
            Self::Outline => "outline",
            Self::Tags => "tags",
            Self::Properties => "properties",
            Self::Footnotes => "footnotes",
            Self::Git => "git",
            Self::GitHistory => "git-history",
        }
    }

    /// The tab a name stands for, unless no version of the app knows it.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "links" => Some(Self::Links),
            "outline" => Some(Self::Outline),
            "tags" => Some(Self::Tags),
            "properties" => Some(Self::Properties),
            "footnotes" => Some(Self::Footnotes),
            "git" => Some(Self::Git),
            "git-history" => Some(Self::GitHistory),
            _ => None,
        }
    }
}

/// Where a deleted file goes, as the settings file spells it.
pub(crate) fn trash_name(trash: Trash) -> &'static str {
    match trash {
        Trash::Vault => "vault",
        Trash::System => "system",
        Trash::Permanent => "permanent",
    }
}

/// The trash a name stands for, unless no version of the app knows it.
pub(crate) fn trash_from_name(name: &str) -> Option<Trash> {
    match name {
        "vault" => Some(Trash::Vault),
        "system" => Some(Trash::System),
        "permanent" => Some(Trash::Permanent),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Search {
    pub typos: bool,
    pub weights: FieldWeights,
    pub boosts: Boosts,
    pub pdf: bool,
    pub office: bool,
    pub images: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            typos: true,
            weights: FieldWeights::default(),
            boosts: Boosts::default(),
            pdf: false,
            office: false,
            images: false,
        }
    }
}

pub(crate) struct Weight {
    pub key: &'static str,
    pub title: &'static str,
    pub field: fn(&mut FieldWeights) -> &mut u16,
}

pub(crate) const WEIGHTS: [Weight; 8] = [
    Weight { key: "name", title: "File name", field: |w| &mut w.name },
    Weight { key: "aliases", title: "Aliases", field: |w| &mut w.aliases },
    Weight { key: "directory", title: "Directory", field: |w| &mut w.directory },
    Weight { key: "heading1", title: "Heading 1", field: |w| &mut w.heading1 },
    Weight { key: "heading2", title: "Heading 2", field: |w| &mut w.heading2 },
    Weight { key: "heading3", title: "Headings 3 to 6", field: |w| &mut w.heading3 },
    Weight { key: "tags", title: "Tags", field: |w| &mut w.tags },
    Weight { key: "body", title: "Body", field: |w| &mut w.body },
];

fn search_from_json(json: &serde_json::Value) -> Search {
    let mut search = Search::default();
    let flag = |key: &str, default| json.get(key).and_then(serde_json::Value::as_bool).unwrap_or(default);
    search.typos = flag("search_typos", search.typos);
    search.pdf = flag("search_pdf", false);
    search.office = flag("search_office", false);
    search.images = flag("search_images", false);
    if let Some(weights) = json.get("search_weights") {
        for weight in WEIGHTS {
            if let Some(n) =
                weights.get(weight.key).and_then(serde_json::Value::as_u64).and_then(|n| u16::try_from(n).ok())
            {
                *(weight.field)(&mut search.weights) = n;
            }
        }
    }
    search.boosts.recency = match json.get("search_recency").and_then(serde_json::Value::as_str) {
        Some("day") => Recency::Day,
        Some("week") => Recency::Week,
        Some("month") => Recency::Month,
        _ => Recency::Off,
    };
    if let Some(folders) = json.get("search_downranked") {
        search.boosts.downranked = serde_json::from_value::<Vec<olivin_core::VaultPath>>(folders.clone())
            .unwrap_or_default()
            .into_iter()
            .map(String::from)
            .collect();
    }
    search
}

/// What the app keeps between windows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    pub theme: ThemeMode,
    pub editor_mode: Mode,
    pub sidebar_width: f32,
    pub links_width: f32,
    pub right_tab: RightTab,
    pub tree_sort: TreeSort,
    /// Where a deleted file goes: the vault's trash, the system's, or nowhere.
    pub deleted_files: Trash,
    /// Whether a note shows the blocks that link to it below its text.
    pub mentions_in_note: bool,
    /// Whether a link shows what it leads to when the pointer rests on it.
    pub page_preview: bool,
    pub load_web_pictures: bool,
    pub web_viewer_links: bool,
    /// Whether the web viewer keeps the pages it showed, by day, in the app's data folder.
    pub web_history: bool,
    /// Whether the app forgets every page the web viewer showed when it ends.
    pub web_history_clear_end: bool,
    /// The folder a page saved from the web viewer goes into; empty means the vault's root.
    pub web_save_folder: String,
    /// Ad blocking in the web viewer.
    pub web_adblock: bool,
    /// Filter lists beside EasyList and EasyPrivacy, one address a line.
    pub web_adblock_lists: String,
    /// The user's own filter rules, one a line.
    pub web_adblock_rules: String,
    /// Hosts whose pages keep their ads, one a line.
    pub web_adblock_allowed: String,
    /// Whether saving a page takes its pictures into the vault too.
    pub web_save_pictures: bool,
    /// The hosts whose web pictures load while "Load pictures from the web" is off ("Always from <host>").
    pub web_picture_hosts: Vec<String>,
    /// The web pages a link card on a whiteboard shows at once ("Always show this page").
    pub board_pages: Vec<String>,
    pub hotkeys: BTreeMap<String, Option<String>>,
    /// Whether the search compares the terms with their case.
    pub search_match_case: bool,
    pub search: Search,
    /// The order the search results come in.
    pub search_sort: SearchSort,
    /// Whether the search panel explains the query above the results.
    pub search_explain: bool,
    /// Whether the search panel hides the matching lines under their notes.
    pub search_collapse: bool,
    /// Whether the search panel shows the lines around every match.
    pub search_more_context: bool,
    pub readable_line_length: bool,
    pub line_numbers: bool,
    pub indentation_guides: bool,
    pub pair_brackets: bool,
    pub pair_markdown: bool,
    /// Whether the text under a heading folds away.
    pub fold_headings: bool,
    /// Whether the items under a list item fold away.
    pub fold_indent: bool,
    /// Whether Enter continues a list and keeps the numbers of an ordered one right.
    pub smart_lists: bool,
    /// Whether Tab puts a tab character instead of four spaces.
    pub indent_with_tabs: bool,
    /// The width of a tab character, in spaces.
    pub indent_visual_width: u8,
    /// Whether a soft line break is drawn as a space in the Reading view.
    pub strict_line_breaks: bool,
    /// Whether Paste turns the HTML of the clipboard into Markdown.
    pub convert_pasted_html: bool,
    /// Whether the note editors take Vim keys.
    pub vim_keys: bool,
    /// Whether a delete asks before a file or a folder goes.
    pub confirm_delete: bool,
    /// Whether every tab shows its header.
    pub tab_header: bool,
    /// Whether the strip of buttons at the left edge of the window is drawn.
    pub ribbon: bool,
    pub translucent_window: bool,
    pub startup_notice: bool,
    /// How many widgets run in the background before the next one has to ask.
    pub max_background_widgets: u32,
    pub ribbon_hidden: BTreeSet<&'static str>,
    pub ribbon_order: Vec<&'static str>,
    pub mode_in_status: bool,
    pub file_icons: bool,
    pub editing_toolbar: crate::workspace::toolbar::Config,
    pub inline_title: bool,
    pub focus_new_tabs: bool,
    pub link_format: LinkFormat,
    pub update_links: bool,
    pub use_wikilinks: bool,
    pub interface_font: String,
    pub text_font: String,
    pub monospace_font: String,
    pub terminal_shell: String,
    /// Whether terminal tabs and their output come back after a restart.
    pub terminal_restore: bool,
    /// Lines of output to restore; `None` is all the scrollback holds.
    pub terminal_restore_lines: Option<usize>,
    /// The program that keeps sessions running: a name of `olivin_terminal::SessionProgram`.
    pub terminal_sessions: String,
    pub terminal_font_size: u8,
    pub all_file_types: bool,
    pub font_size: u32,
    /// Whether the front matter block is hidden in the note editors.
    pub properties_hidden: bool,
    pub accent: Option<Hue>,
    /// The frame the window opens with at the next start of the app.
    pub window_frame: WindowFrame,
    /// The global Kanban settings, as stored under `kanban` (`kanban_tab.rs`, `settings_kanban.rs` read them).
    pub kanban: serde_json::Map<String, serde_json::Value>,
    /// The Tasks settings, as stored under `tasks` (`task_tab.rs`, `settings_tasks.rs`).
    pub tasks: serde_json::Map<String, serde_json::Value>,
    /// The task note settings, as stored under `task_notes` (`task_tab.rs`, `settings_tasks.rs`).
    pub task_notes: serde_json::Map<String, serde_json::Value>,
    /// The PDF settings, as stored under `pdf` (`pdf_tab.rs`, `settings_files.rs`).
    pub pdf: serde_json::Map<String, serde_json::Value>,
    /// The agents of the agent window, as stored under `agent_window` (`agent_window.rs`): per agent id
    /// `{"on": bool, "program": text}`. The agent API neither reads nor writes it.
    pub agent_window: serde_json::Map<String, serde_json::Value>,
    /// The system notifications, as stored under `notifications` (`notifications.rs`): `enabled` and the switch
    /// of each kind, `reminders`, `alerts` and `asks`.
    pub notifications: serde_json::Map<String, serde_json::Value>,
}

/// A feature whose settings are stored as one object of the settings file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Feature {
    Kanban,
    Tasks,
    TaskNotes,
    Pdf,
    Notifications,
}

impl Feature {
    pub(crate) const ALL: [Self; 5] = [Self::Kanban, Self::Tasks, Self::TaskNotes, Self::Pdf, Self::Notifications];
}

/// The stored objects of all features, as the settings view holds them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Features {
    pub kanban: serde_json::Map<String, serde_json::Value>,
    pub tasks: serde_json::Map<String, serde_json::Value>,
    pub task_notes: serde_json::Map<String, serde_json::Value>,
    pub pdf: serde_json::Map<String, serde_json::Value>,
    pub notifications: serde_json::Map<String, serde_json::Value>,
}

impl Features {
    pub(crate) fn get(&self, feature: Feature) -> &serde_json::Map<String, serde_json::Value> {
        match feature {
            Feature::Kanban => &self.kanban,
            Feature::Tasks => &self.tasks,
            Feature::TaskNotes => &self.task_notes,
            Feature::Pdf => &self.pdf,
            Feature::Notifications => &self.notifications,
        }
    }

    pub(crate) fn get_mut(&mut self, feature: Feature) -> &mut serde_json::Map<String, serde_json::Value> {
        match feature {
            Feature::Kanban => &mut self.kanban,
            Feature::Tasks => &mut self.tasks,
            Feature::TaskNotes => &mut self.task_notes,
            Feature::Pdf => &mut self.pdf,
            Feature::Notifications => &mut self.notifications,
        }
    }
}

impl Settings {
    /// The stored objects of all features.
    pub(crate) fn features(&self) -> Features {
        Features {
            kanban: self.kanban.clone(),
            tasks: self.tasks.clone(),
            task_notes: self.task_notes.clone(),
            pdf: self.pdf.clone(),
            notifications: self.notifications.clone(),
        }
    }

    pub(crate) fn feature_mut(&mut self, feature: Feature) -> &mut serde_json::Map<String, serde_json::Value> {
        match feature {
            Feature::Kanban => &mut self.kanban,
            Feature::Tasks => &mut self.tasks,
            Feature::TaskNotes => &mut self.task_notes,
            Feature::Pdf => &mut self.pdf,
            Feature::Notifications => &mut self.notifications,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        let options = EditorOptions::default();
        Self {
            theme: ThemeMode::default(),
            editor_mode: Mode::default(),
            sidebar_width: SIDEBAR_WIDTH,
            links_width: LINKS_WIDTH,
            right_tab: RightTab::default(),
            tree_sort: TreeSort::default(),
            deleted_files: Trash::default(),
            mentions_in_note: true,
            page_preview: true,
            load_web_pictures: false,
            web_viewer_links: false,
            web_history: true,
            web_history_clear_end: false,
            web_save_folder: String::new(),
            web_save_pictures: false,
            web_adblock: true,
            web_adblock_lists: String::new(),
            web_adblock_rules: String::new(),
            web_adblock_allowed: String::new(),
            web_picture_hosts: Vec::new(),
            board_pages: Vec::new(),
            hotkeys: BTreeMap::new(),
            search_match_case: false,
            search: Search::default(),
            search_sort: SearchSort::default(),
            search_explain: false,
            search_collapse: false,
            search_more_context: false,
            readable_line_length: options.readable_line_length,
            line_numbers: options.line_numbers,
            indentation_guides: options.indentation_guides,
            pair_brackets: options.pair_brackets,
            pair_markdown: options.pair_markdown,
            fold_headings: options.fold_headings,
            fold_indent: options.fold_indent,
            smart_lists: options.smart_lists,
            indent_with_tabs: options.indent_with_tabs,
            indent_visual_width: DEFAULT_INDENT_WIDTH,
            strict_line_breaks: false,
            convert_pasted_html: true,
            vim_keys: false,
            confirm_delete: false,
            tab_header: true,
            ribbon: true,
            translucent_window: false,
            startup_notice: false,
            max_background_widgets: DEFAULT_BACKGROUND_WIDGETS,
            ribbon_hidden: BTreeSet::new(),
            ribbon_order: Vec::new(),
            mode_in_status: false,
            file_icons: true,
            editing_toolbar: Default::default(),
            inline_title: false,
            focus_new_tabs: true,
            link_format: LinkFormat::default(),
            update_links: true,
            use_wikilinks: true,
            interface_font: String::new(),
            text_font: String::new(),
            monospace_font: String::new(),
            terminal_shell: String::new(),
            terminal_restore: true,
            terminal_restore_lines: None,
            terminal_sessions: "off".into(),
            terminal_font_size: DEFAULT_TERMINAL_FONT_SIZE,
            all_file_types: true,
            font_size: DEFAULT_FONT_SIZE,
            properties_hidden: false,
            accent: None,
            window_frame: WindowFrame::default(),
            kanban: serde_json::Map::new(),
            agent_window: serde_json::Map::new(),
            tasks: serde_json::Map::new(),
            task_notes: serde_json::Map::new(),
            pdf: serde_json::Map::new(),
            notifications: serde_json::Map::new(),
        }
    }
}

impl Settings {
    pub(crate) fn editor_options(&self) -> EditorOptions {
        EditorOptions {
            readable_line_length: self.readable_line_length,
            line_numbers: self.line_numbers,
            indentation_guides: self.indentation_guides,
            pair_brackets: self.pair_brackets,
            pair_markdown: self.pair_markdown,
            fold_headings: self.fold_headings,
            fold_indent: self.fold_indent,
            smart_lists: self.smart_lists,
            indent_with_tabs: self.indent_with_tabs,
        }
    }

    pub(crate) fn set_editor_options(&mut self, options: EditorOptions) {
        self.readable_line_length = options.readable_line_length;
        self.line_numbers = options.line_numbers;
        self.indentation_guides = options.indentation_guides;
        self.pair_brackets = options.pair_brackets;
        self.pair_markdown = options.pair_markdown;
        self.fold_headings = options.fold_headings;
        self.fold_indent = options.fold_indent;
        self.smart_lists = options.smart_lists;
        self.indent_with_tabs = options.indent_with_tabs;
    }
}

/// The settings file: `<config dir>/olivin/settings.json`.
pub(crate) fn path() -> PathBuf {
    dirs::config_dir().map_or_else(|| PathBuf::from("settings.json"), |dir| dir.join("olivin").join("settings.json"))
}

#[cfg(test)]
pub(crate) fn load_from(file: &Path) -> Settings {
    load_with_themes(file, &ThemeCatalog::default())
}

/// The settings in `file`, or the defaults when the file is missing or broken.
pub(crate) fn load_with_themes(file: &Path, themes: &ThemeCatalog) -> Settings {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            from_json(&json, themes)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut settings = from_json(&serde_json::Value::Null, themes);
            settings.task_notes.insert("generate_mdbase_types".into(), true.into());
            settings
        }
        Err(_) => from_json(&serde_json::Value::Null, themes),
    }
}

/// Parses settings from a JSON value, filling missing or invalid fields with defaults.
pub(crate) fn from_json(json: &serde_json::Value, themes: &ThemeCatalog) -> Settings {
    let options = EditorOptions::default();
    let flag = |key, default| json.get(key).and_then(serde_json::Value::as_bool).unwrap_or(default);
    let object = |key| json.get(key).and_then(serde_json::Value::as_object).cloned().unwrap_or_default();
    Settings {
        theme: json.get("theme").and_then(|theme| theme.as_str()).map(|name| themes.mode(name)).unwrap_or_default(),
        editor_mode: match json.get("editor_mode").and_then(serde_json::Value::as_str) {
            Some("source") => Mode::Source,
            Some("reading") => Mode::Reading,
            _ => Mode::default(),
        },
        sidebar_width: width(json, "sidebar_width", SIDEBAR_WIDTH),
        links_width: width(json, "links_width", LINKS_WIDTH),
        right_tab: json
            .get("right_tab")
            .and_then(serde_json::Value::as_str)
            .and_then(RightTab::from_name)
            .unwrap_or_default(),
        tree_sort: json
            .get("tree_sort")
            .and_then(serde_json::Value::as_str)
            .and_then(TreeSort::from_name)
            .unwrap_or_default(),
        deleted_files: json
            .get("deleted_files")
            .and_then(serde_json::Value::as_str)
            .and_then(trash_from_name)
            .unwrap_or_default(),
        mentions_in_note: json.get("mentions_in_note").and_then(serde_json::Value::as_bool).unwrap_or(true),
        page_preview: json.get("page_preview").and_then(serde_json::Value::as_bool).unwrap_or(true),
        load_web_pictures: json.get("load_web_pictures").and_then(serde_json::Value::as_bool).unwrap_or(false),
        web_viewer_links: json.get("web_viewer_links").and_then(serde_json::Value::as_bool).unwrap_or(false),
        web_history: json.get("web_history").and_then(serde_json::Value::as_bool).unwrap_or(true),
        web_history_clear_end: json.get("web_history_clear_end").and_then(serde_json::Value::as_bool).unwrap_or(false),
        web_save_folder: json.get("web_save_folder").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
        web_save_pictures: json.get("web_save_pictures").and_then(serde_json::Value::as_bool).unwrap_or(false),
        web_adblock: json.get("web_adblock").and_then(serde_json::Value::as_bool).unwrap_or(true),
        web_adblock_lists: json
            .get("web_adblock_lists")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        web_adblock_rules: json
            .get("web_adblock_rules")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        web_adblock_allowed: json
            .get("web_adblock_allowed")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        web_picture_hosts: json
            .get("web_picture_hosts")
            .and_then(serde_json::Value::as_array)
            .map(|list| list.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect())
            .unwrap_or_default(),
        board_pages: json
            .get("board_pages")
            .and_then(serde_json::Value::as_array)
            .map(|list| list.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect())
            .unwrap_or_default(),
        hotkeys: json
            .get("hotkeys")
            .and_then(serde_json::Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(id, key)| match key {
                serde_json::Value::String(key) => Some((id.clone(), Some(key.clone()))),
                serde_json::Value::Null => Some((id.clone(), None)),
                _ => None,
            })
            .collect(),
        search_match_case: json.get("search_match_case").and_then(serde_json::Value::as_bool).unwrap_or(false),
        search: search_from_json(json),
        search_sort: json
            .get("search_sort")
            .and_then(serde_json::Value::as_str)
            .and_then(sort_from_key)
            .unwrap_or_default(),
        search_explain: json.get("search_explain").and_then(serde_json::Value::as_bool).unwrap_or(false),
        search_collapse: json.get("search_collapse").and_then(serde_json::Value::as_bool).unwrap_or(false),
        search_more_context: json.get("search_more_context").and_then(serde_json::Value::as_bool).unwrap_or(false),
        readable_line_length: flag("readable_line_length", options.readable_line_length),
        line_numbers: flag("line_numbers", options.line_numbers),
        indentation_guides: flag("indentation_guides", options.indentation_guides),
        pair_brackets: flag("pair_brackets", options.pair_brackets),
        pair_markdown: flag("pair_markdown", options.pair_markdown),
        fold_headings: flag("fold_headings", options.fold_headings),
        fold_indent: flag("fold_indent", options.fold_indent),
        smart_lists: flag("smart_lists", options.smart_lists),
        indent_with_tabs: flag("indent_with_tabs", options.indent_with_tabs),
        indent_visual_width: json.get("indent_visual_width").map_or(DEFAULT_INDENT_WIDTH, |value| {
            clamped(value, u64::from(DEFAULT_INDENT_WIDTH), u64::from(MIN_INDENT_WIDTH), u64::from(u8::MAX)) as u8
        }),
        strict_line_breaks: flag("strict_line_breaks", false),
        convert_pasted_html: flag("convert_pasted_html", true),
        vim_keys: flag("vim_keys", false),
        confirm_delete: flag("confirm_delete", false),
        tab_header: flag("tab_header", true),
        ribbon: flag("ribbon", true),
        translucent_window: flag("translucent_window", false),
        startup_notice: flag("startup_notice", false),
        max_background_widgets: json.get("max_background_widgets").map_or(DEFAULT_BACKGROUND_WIDGETS, |value| {
            clamped(value, u64::from(DEFAULT_BACKGROUND_WIDGETS), 0, u64::from(u32::MAX)) as u32
        }),
        ribbon_hidden: json
            .get("ribbon_hidden")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|value| {
                let name = value.as_str()?;
                RIBBON_BUTTONS.iter().find_map(|&(known, _, _)| (known == name).then_some(known))
            })
            .collect(),
        ribbon_order: {
            let mut seen = BTreeSet::new();
            json.get("ribbon_order")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|value| {
                    let name = value.as_str()?;
                    RIBBON_BUTTONS.iter().find_map(|&(known, _, _)| (known == name).then_some(known))
                })
                .filter(|name| seen.insert(*name))
                .collect()
        },
        mode_in_status: flag("mode_in_status", false),
        file_icons: flag("file_icons", true),
        editing_toolbar: json
            .get("editing_toolbar")
            .cloned()
            .and_then(crate::workspace::toolbar::Config::parse)
            .unwrap_or_default(),
        inline_title: flag("inline_title", false),
        focus_new_tabs: flag("focus_new_tabs", true),
        link_format: match json.get("link_format").and_then(serde_json::Value::as_str) {
            Some("relative") => LinkFormat::Relative,
            Some("absolute") => LinkFormat::Absolute,
            _ => LinkFormat::default(),
        },
        update_links: flag("update_links", true),
        use_wikilinks: flag("use_wikilinks", true),
        interface_font: json.get("interface_font").and_then(serde_json::Value::as_str).unwrap_or_default().into(),
        text_font: json.get("text_font").and_then(serde_json::Value::as_str).unwrap_or_default().into(),
        monospace_font: json.get("monospace_font").and_then(serde_json::Value::as_str).unwrap_or_default().into(),
        terminal_shell: json.get("terminal_shell").and_then(serde_json::Value::as_str).unwrap_or_default().into(),
        terminal_restore: flag("terminal_restore", true),
        terminal_restore_lines: json
            .get("terminal_restore_lines")
            .and_then(serde_json::Value::as_u64)
            .and_then(|lines| usize::try_from(lines).ok()),
        terminal_sessions: json.get("terminal_sessions").and_then(serde_json::Value::as_str).unwrap_or("off").into(),
        terminal_font_size: json
            .get("terminal_font_size")
            .and_then(serde_json::Value::as_u64)
            .and_then(|size| u8::try_from(size).ok())
            .filter(|&size| size > 0)
            .unwrap_or(DEFAULT_TERMINAL_FONT_SIZE),
        all_file_types: flag("all_file_types", true),
        font_size: json.get("font_size").map_or(DEFAULT_FONT_SIZE, |value| {
            clamped(value, u64::from(DEFAULT_FONT_SIZE), u64::from(MIN_FONT_SIZE), u64::from(u32::MAX)) as u32
        }),
        properties_hidden: json.get("properties_in_document").and_then(serde_json::Value::as_str) == Some("hidden"),
        accent: json.get("accent").and_then(serde_json::Value::as_str).and_then(Hue::from_name),
        window_frame: match json.get("window_frame").and_then(serde_json::Value::as_str) {
            Some("native") => WindowFrame::Native,
            _ => WindowFrame::default(),
        },
        kanban: object("kanban"),
        tasks: object("tasks"),
        task_notes: object("task_notes"),
        pdf: object("pdf"),
        agent_window: object("agent_window"),
        notifications: object("notifications"),
    }
}

/// A number from the file, kept within its limits: the default when it is not
/// a number, the nearest limit when it is outside them.
fn clamped(value: &serde_json::Value, default: u64, min: u64, max: u64) -> u64 {
    if let Some(number) = value.as_u64() {
        number.clamp(min, max)
    } else if value.is_i64() {
        min
    } else {
        default
    }
}

/// The name of an editing mode, as the settings file spells it.
fn editor_mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::LivePreview => "live",
        Mode::Source => "source",
        Mode::Reading => "reading",
    }
}

/// A panel width from the file: the default when it is not there, the least width when it is smaller. There is no
/// largest one: the window shows a wide panel as wide as it has room.
fn width(json: &serde_json::Value, key: &str, default: f32) -> f32 {
    json.get(key)
        .and_then(serde_json::Value::as_f64)
        .map(|width| width as f32)
        .filter(|width| width.is_finite())
        .map_or(default, |width| width.max(MIN_PANEL_WIDTH))
}

/// Serializes `settings` to the JSON object stored in the settings file.
pub(crate) fn to_json(settings: &Settings) -> serde_json::Value {
    let search = &settings.search;
    let mut weights = search.weights;
    let weights =
        WEIGHTS.map(|weight| (weight.key, *(weight.field)(&mut weights))).into_iter().collect::<BTreeMap<_, _>>();
    let mut json = serde_json::json!({
        "theme": settings.theme.as_str(),
        "editor_mode": editor_mode_name(settings.editor_mode),
        "sidebar_width": settings.sidebar_width.round(),
        "links_width": settings.links_width.round(),
        "right_tab": settings.right_tab.as_str(),
        "tree_sort": settings.tree_sort.as_str(),
        "deleted_files": trash_name(settings.deleted_files),
        "mentions_in_note": settings.mentions_in_note,
        "page_preview": settings.page_preview,
        "load_web_pictures": settings.load_web_pictures,
        "web_viewer_links": settings.web_viewer_links,
        "hotkeys": settings.hotkeys,
        "search_match_case": settings.search_match_case,
        "search_sort": sort_key(settings.search_sort),
        "search_explain": settings.search_explain,
        "search_collapse": settings.search_collapse,
        "search_more_context": settings.search_more_context,
        "readable_line_length": settings.readable_line_length,
        "line_numbers": settings.line_numbers,
        "indentation_guides": settings.indentation_guides,
        "pair_brackets": settings.pair_brackets,
        "pair_markdown": settings.pair_markdown,
        "fold_headings": settings.fold_headings,
        "fold_indent": settings.fold_indent,
        "smart_lists": settings.smart_lists,
        "indent_with_tabs": settings.indent_with_tabs,
        "confirm_delete": settings.confirm_delete,
        "tab_header": settings.tab_header,
        "ribbon": settings.ribbon,
        "mode_in_status": settings.mode_in_status,
        "focus_new_tabs": settings.focus_new_tabs,
        "link_format": link_format_name(settings.link_format),
        "update_links": settings.update_links,
        "use_wikilinks": settings.use_wikilinks,
        "interface_font": settings.interface_font,
        "text_font": settings.text_font,
        "monospace_font": settings.monospace_font,
        "all_file_types": settings.all_file_types,
        "font_size": settings.font_size,
        "properties_in_document": if settings.properties_hidden { "hidden" } else { "source" },
        "accent": accent_name(settings.accent),
    });
    if let Some(fields) = json.as_object_mut() {
        let recency = match search.boosts.recency {
            Recency::Off => "off",
            Recency::Day => "day",
            Recency::Week => "week",
            Recency::Month => "month",
        };
        fields.insert("search_typos".into(), search.typos.into());
        fields.insert("search_weights".into(), serde_json::json!(weights));
        fields.insert("search_recency".into(), recency.into());
        fields.insert("search_downranked".into(), serde_json::json!(search.boosts.downranked));
        fields.insert("search_pdf".into(), search.pdf.into());
        fields.insert("search_office".into(), search.office.into());
        fields.insert("search_images".into(), search.images.into());
        fields.insert("window_frame".into(), window_frame_name(settings.window_frame).into());
        fields.insert("web_history".into(), settings.web_history.into());
        fields.insert("web_history_clear_end".into(), settings.web_history_clear_end.into());
        fields.insert("web_save_folder".into(), settings.web_save_folder.clone().into());
        fields.insert("web_save_pictures".into(), settings.web_save_pictures.into());
        fields.insert("web_adblock".into(), settings.web_adblock.into());
        fields.insert("web_adblock_lists".into(), settings.web_adblock_lists.clone().into());
        fields.insert("web_adblock_rules".into(), settings.web_adblock_rules.clone().into());
        fields.insert("web_adblock_allowed".into(), settings.web_adblock_allowed.clone().into());
        fields.insert("web_picture_hosts".into(), serde_json::json!(settings.web_picture_hosts));
        fields.insert("board_pages".into(), serde_json::json!(settings.board_pages));
        fields.insert("kanban".into(), settings.kanban.clone().into());
        fields.insert("tasks".into(), settings.tasks.clone().into());
        fields.insert("task_notes".into(), settings.task_notes.clone().into());
        fields.insert("pdf".into(), settings.pdf.clone().into());
        fields.insert("notifications".into(), settings.notifications.clone().into());
        fields.insert(AGENT_WINDOW.into(), settings.agent_window.clone().into());
        fields.insert("translucent_window".into(), settings.translucent_window.into());
        fields.insert("startup_notice".into(), settings.startup_notice.into());
        fields.insert("max_background_widgets".into(), settings.max_background_widgets.into());
        fields.insert("file_icons".into(), settings.file_icons.into());
        fields.insert("editing_toolbar".into(), serde_json::json!(settings.editing_toolbar));
        fields.insert("inline_title".into(), settings.inline_title.into());
        fields.insert("indent_visual_width".into(), settings.indent_visual_width.into());
        fields.insert("strict_line_breaks".into(), settings.strict_line_breaks.into());
        fields.insert("convert_pasted_html".into(), settings.convert_pasted_html.into());
        fields.insert("vim_keys".into(), settings.vim_keys.into());
        fields.insert("terminal_shell".into(), settings.terminal_shell.clone().into());
        fields.insert("terminal_restore".into(), settings.terminal_restore.into());
        match settings.terminal_restore_lines {
            Some(lines) => fields.insert("terminal_restore_lines".into(), lines.into()),
            None => fields.remove("terminal_restore_lines"),
        };
        fields.insert("terminal_sessions".into(), settings.terminal_sessions.clone().into());
        fields.insert("terminal_font_size".into(), settings.terminal_font_size.into());
        if !settings.ribbon_order.is_empty() {
            fields.insert("ribbon_order".into(), serde_json::json!(settings.ribbon_order));
        }
        if !settings.ribbon_hidden.is_empty() {
            let hidden: Vec<_> = RIBBON_BUTTONS
                .iter()
                .map(|&(name, _, _)| name)
                .filter(|name| settings.ribbon_hidden.contains(name))
                .collect();
            fields.insert("ribbon_hidden".into(), serde_json::json!(hidden));
        }
    }
    json
}

/// Writes `settings` whole to `file`, creating the folder around it when it is not there.
#[cfg(test)]
pub(crate) fn save_to(file: &Path, settings: &Settings) -> io::Result<()> {
    write_json(file, &to_json(settings))
}

/// Writes the values of `settings` that differ from `base` (the file as this window last read or
/// wrote it), and those the file lacks, into the file as it is now, keeping every other value, also
/// one Olivine does not know. Returns where a file that was not a JSON object was kept.
pub(crate) fn save_changes(file: &Path, base: &serde_json::Value, settings: &Settings) -> io::Result<Option<PathBuf>> {
    let mine = to_json(settings);
    let (mut fields, kept) = match std::fs::read_to_string(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => (serde_json::Map::new(), None),
        Err(error) => return Err(error),
        Ok(text) if text.trim().is_empty() => (serde_json::Map::new(), None),
        Ok(text) => match serde_json::from_str(&text) {
            Ok(serde_json::Value::Object(fields)) => (fields, None),
            _ => (serde_json::Map::new(), Some(keep_broken(file)?)),
        },
    };
    let keys: BTreeSet<&String> =
        mine.as_object().into_iter().chain(base.as_object()).flat_map(serde_json::Map::keys).collect();
    for key in keys {
        let value = mine.get(key);
        if value == base.get(key) && fields.contains_key(key) {
            continue;
        }
        match value {
            Some(value) => fields.insert(key.clone(), value.clone()),
            None => fields.remove(key),
        };
    }
    write_json(file, &serde_json::Value::Object(fields))?;
    Ok(kept)
}

/// Moves a settings file that is no JSON object aside under a free name, so no save writes over it.
fn keep_broken(file: &Path) -> io::Result<PathBuf> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let kept = (1..1000)
        .map(|number| file.with_file_name(format!("{name}.broken-{number}")))
        .find(|path| !path.exists())
        .unwrap_or_else(|| file.with_file_name(format!("{name}.broken")));
    std::fs::rename(file, &kept)?;
    Ok(kept)
}

/// Writes `json` through a temporary file in the same folder and a rename, so that no reader
/// (another window) ever sees half a file.
pub(crate) fn write_json(file: &Path, json: &serde_json::Value) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // A settings file that is a link (dotfiles) stays one: the file it points to is replaced.
    let file = &file.canonicalize().unwrap_or_else(|_| file.to_owned());
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let temporary = file.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&temporary, format!("{json:#}\n"))?;
    std::fs::rename(&temporary, file).inspect_err(|_| {
        std::fs::remove_file(&temporary).ok();
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = dir.path().join("olivin").join("settings.json");
        (dir, file)
    }

    /// A settings file the test writes itself, folder and all.
    fn written(file: &Path, text: &str) {
        std::fs::create_dir_all(file.parent().expect("the file's folder")).expect("the settings folder");
        std::fs::write(file, text).expect("the file is written");
    }

    #[test]
    fn task_type_preference_defaults_only_when_settings_are_missing() {
        let (_dir, file) = temporary();
        let fresh = load_from(&file);
        assert_eq!(fresh.task_notes.get("generate_mdbase_types"), Some(&serde_json::Value::Bool(true)));
        assert!(!file.exists());

        written(&file, r#"{"task_notes":{"tag":"work"}}"#);
        let legacy = load_from(&file);
        assert!(!legacy.task_notes.contains_key("generate_mdbase_types"));
        assert_eq!(legacy.task_notes.get("tag"), Some(&serde_json::json!("work")));

        written(&file, "not json");
        assert!(!load_from(&file).task_notes.contains_key("generate_mdbase_types"));
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(!load_from(&file).task_notes.contains_key("generate_mdbase_types"));
    }

    #[test]
    fn task_type_preference_preserves_choices_and_malformed_values() {
        let (_dir, file) = temporary();
        for value in
            [serde_json::json!(false), serde_json::json!(true), serde_json::json!("yes"), serde_json::Value::Null]
        {
            let json = serde_json::json!({"task_notes":{"generate_mdbase_types":value, "tag":"work"}});
            written(&file, &json.to_string());
            let settings = load_from(&file);
            assert_eq!(
                settings.task_notes.get("generate_mdbase_types"),
                json["task_notes"].get("generate_mdbase_types")
            );
            save_to(&file, &settings).unwrap();
            assert_eq!(load_from(&file).task_notes, settings.task_notes);
        }
    }

    #[test]
    fn the_page_preview_is_on_until_the_file_says_no() {
        let (_dir, file) = temporary();
        assert!(load_from(&file).page_preview);
        save_to(&file, &Settings { page_preview: false, ..Settings::default() }).expect("the settings are written");
        assert!(!load_from(&file).page_preview);
        written(&file, "{\"page_preview\": \"no\"}");
        assert!(load_from(&file).page_preview);
    }

    #[test]
    fn the_widths_the_editor_mode_and_the_theme_round_trip() {
        let (_dir, file) = temporary();
        let settings = Settings {
            theme: ThemeMode::Light,
            editor_mode: Mode::Source,
            sidebar_width: 360.,
            links_width: 200.,
            right_tab: RightTab::Outline,
            ..Settings::default()
        };
        save_to(&file, &settings).expect("the settings are written");
        assert_eq!(load_from(&file), settings);
    }

    #[test]
    fn the_mentions_in_the_note_are_on_until_the_file_says_no() {
        let (_dir, file) = temporary();
        written(&file, "{}");
        assert!(load_from(&file).mentions_in_note);
        save_to(&file, &Settings { mentions_in_note: false, ..Settings::default() }).expect("the settings are written");
        assert!(!load_from(&file).mentions_in_note);
    }

    #[test]
    fn a_file_without_the_editor_mode_is_live_preview() {
        let (_dir, file) = temporary();
        written(&file, "{\"theme\": \"dark\"}");
        assert_eq!(load_from(&file).editor_mode, Mode::LivePreview);
    }

    #[test]
    fn a_settings_file_without_editor_options_uses_the_defaults() {
        let (_dir, file) = temporary();
        written(&file, "{\"editor_mode\": \"source\"}");
        assert_eq!(load_from(&file).editor_options(), EditorOptions::default());
    }

    #[test]
    fn an_unknown_editor_mode_is_live_preview() {
        let (_dir, file) = temporary();
        written(&file, "{\"editor_mode\": \"sideways\"}");
        assert_eq!(load_from(&file).editor_mode, Mode::LivePreview);
    }

    #[test]
    fn a_saved_mode_reads_back() {
        let (_dir, file) = temporary();
        save_to(&file, &Settings { theme: ThemeMode::Dark, ..Settings::default() }).expect("the settings are written");
        assert_eq!(load_from(&file).theme, ThemeMode::Dark);
        save_to(&file, &Settings { theme: ThemeMode::System, ..Settings::default() })
            .expect("the settings are written");
        assert_eq!(load_from(&file).theme, ThemeMode::System);
    }

    #[test]
    fn a_missing_folder_is_created_on_save() {
        let (dir, file) = temporary();
        assert!(!dir.path().join("olivin").exists());
        save_to(&file, &Settings { theme: ThemeMode::Dark, ..Settings::default() }).expect("the settings are written");
        assert_eq!(load_from(&file).theme, ThemeMode::Dark);
    }

    #[test]
    fn a_broken_or_missing_file_is_the_defaults() {
        let (_dir, file) = temporary();
        assert_eq!(load_from(&file), Settings::default());
        written(&file, "{ not json");
        assert_eq!(load_from(&file), Settings::default());
    }

    #[test]
    fn theme_names_are_read_from_settings() {
        let (_dir, file) = temporary();
        for (name, mode) in [
            ("system", ThemeMode::System),
            ("dark", ThemeMode::Dark),
            ("light", ThemeMode::Light),
            ("dracula", ThemeMode::Named("dracula".into())),
            ("sepia", ThemeMode::Dark),
        ] {
            written(&file, &format!(r#"{{"theme": "{name}"}}"#));
            assert_eq!(load_from(&file).theme, mode);
        }
    }

    #[test]
    fn a_file_with_only_the_theme_has_the_default_widths() {
        let (_dir, file) = temporary();
        written(&file, "{\"theme\": \"dark\"}");
        assert_eq!(load_from(&file), Settings { theme: ThemeMode::Dark, ..Settings::default() });
    }

    #[test]
    fn missing_or_broken_search_values_use_defaults() {
        for json in [
            serde_json::json!({}),
            serde_json::json!({
                "search_typos": 0, "search_pdf": "yes", "search_office": null, "search_images": [],
                "search_weights": {"name": 65536, "aliases": -1, "tags": "2", "body": 1.5},
                "search_recency": "year", "search_downranked": ["Archive", false]
            }),
        ] {
            assert_eq!(search_from_json(&json), Search::default());
        }
    }

    #[test]
    fn the_search_options_round_trip() {
        let (_dir, file) = temporary();
        let settings = Settings {
            search_match_case: true,
            search: Search {
                typos: false,
                weights: FieldWeights { name: 0, body: 20, ..FieldWeights::default() },
                boosts: Boosts { recency: Recency::Week, downranked: vec!["Archive".into()] },
                pdf: true,
                office: true,
                images: true,
            },
            search_sort: SearchSort::NameDescending,
            search_explain: true,
            search_collapse: true,
            search_more_context: true,
            ..Settings::default()
        };
        save_to(&file, &settings).expect("the settings are written");
        assert_eq!(load_from(&file), settings);
    }

    #[test]
    fn a_file_without_the_search_options_has_them_off() {
        let (_dir, file) = temporary();
        written(&file, "{}");
        let settings = load_from(&file);
        assert!(!settings.search_match_case);
        assert_eq!(settings.search_sort, SearchSort::Relevance);
        assert!(!settings.search_explain);
        assert!(!settings.search_collapse);
        assert!(!settings.search_more_context);
    }

    #[test]
    fn the_trash_a_deleted_file_goes_to_round_trips() {
        let (_dir, file) = temporary();
        for trash in [Trash::Vault, Trash::System, Trash::Permanent] {
            save_to(&file, &Settings { deleted_files: trash, ..Settings::default() })
                .expect("the settings are written");
            assert_eq!(load_from(&file).deleted_files, trash);
        }
    }

    #[test]
    fn a_file_without_the_deleted_files_keeps_them_in_the_vault() {
        let (_dir, file) = temporary();
        written(&file, "{}");
        assert_eq!(load_from(&file).deleted_files, Trash::Vault);
        written(&file, "{\"deleted_files\": \"the sea\"}");
        assert_eq!(load_from(&file).deleted_files, Trash::Vault);
    }

    #[test]
    fn a_width_in_the_file_has_a_least_value_and_no_largest() {
        let (_dir, file) = temporary();
        written(&file, "{\"sidebar_width\": 20, \"links_width\": 4000}");
        let settings = load_from(&file);
        assert_eq!(settings.sidebar_width, MIN_PANEL_WIDTH);
        assert_eq!(settings.links_width, 4000.);
        written(&file, "{\"sidebar_width\": 1e300}");
        assert_eq!(load_from(&file).sidebar_width, SIDEBAR_WIDTH);
    }

    /// Settings switch key, default, and accessor.
    type Switch = (&'static str, bool, fn(&Settings) -> bool);
    const SWITCHES: [Switch; 16] = [
        ("fold_headings", true, |settings| settings.fold_headings),
        ("fold_indent", true, |settings| settings.fold_indent),
        ("smart_lists", true, |settings| settings.smart_lists),
        ("indent_with_tabs", true, |settings| settings.indent_with_tabs),
        ("strict_line_breaks", false, |settings| settings.strict_line_breaks),
        ("convert_pasted_html", true, |settings| settings.convert_pasted_html),
        ("vim_keys", false, |settings| settings.vim_keys),
        ("confirm_delete", false, |settings| settings.confirm_delete),
        ("tab_header", true, |settings| settings.tab_header),
        ("ribbon", true, |settings| settings.ribbon),
        ("translucent_window", false, |settings| settings.translucent_window),
        ("startup_notice", false, |settings| settings.startup_notice),
        ("mode_in_status", false, |settings| settings.mode_in_status),
        ("file_icons", true, |settings| settings.file_icons),
        ("inline_title", false, |settings| settings.inline_title),
        ("focus_new_tabs", true, |settings| settings.focus_new_tabs),
    ];

    #[test]
    fn a_file_without_the_switches_has_their_defaults() {
        let (_dir, file) = temporary();
        written(&file, "{}");
        let settings = load_from(&file);
        for (key, default, get) in SWITCHES {
            assert_eq!(get(&settings), default, "{key}");
            assert_eq!(get(&Settings::default()), default, "{key}");
        }
    }

    #[test]
    fn the_number_of_background_widgets_is_6_or_any_other() {
        let (_dir, file) = temporary();
        for (given, expected) in [
            ("null", 6),
            ("\"x\"", 6),
            ("0", 0),
            ("9", 9),
            ("99", 99),
            ("4294967295", u32::MAX),
            ("4294967296", u32::MAX),
        ] {
            written(&file, &format!("{{\"max_background_widgets\": {given}}}"));
            assert_eq!(load_from(&file).max_background_widgets, expected, "{given}");
        }
        assert_eq!(
            to_json(&Settings { max_background_widgets: 9, ..Settings::default() })["max_background_widgets"],
            9
        );
    }

    #[test]
    fn each_switch_reads_back_both_ways() {
        let (_dir, file) = temporary();
        for (key, default, get) in SWITCHES {
            for value in [!default, default] {
                written(&file, &format!("{{\"{key}\": {value}}}"));
                assert_eq!(get(&load_from(&file)), value, "{key}");
            }
        }
    }

    #[test]
    fn translucent_and_startup_notice_settings_round_trip() {
        let (_dir, file) = temporary();
        let settings = Settings { translucent_window: true, startup_notice: true, ..Settings::default() };
        save_to(&file, &settings).unwrap();
        let saved = read_json(&file);
        assert_eq!(saved["translucent_window"], true);
        assert_eq!(saved["startup_notice"], true);
        assert_eq!(load_from(&file), settings);
    }

    #[test]
    fn new_link_font_and_accent_settings_round_trip_through_the_file() {
        let (_dir, file) = temporary();
        written(&file, "{}");
        let defaults = load_from(&file);
        assert_eq!(defaults, Settings::default());
        let json = to_json(&defaults);
        assert_eq!(json["link_format"], "shortest");
        assert_eq!(json["update_links"], true);
        assert_eq!(json["font_size"], 16);
        assert_eq!(json["accent"], "default");

        for (link_format, name) in
            [(LinkFormat::Shortest, "shortest"), (LinkFormat::Relative, "relative"), (LinkFormat::Absolute, "absolute")]
        {
            for update_links in [false, true] {
                let settings = Settings { link_format, update_links, ..defaults.clone() };
                save_to(&file, &settings).unwrap();
                assert_eq!(read_json(&file)["link_format"], name);
                assert_eq!(read_json(&file)["update_links"], update_links);
                assert_eq!(load_from(&file), settings);
            }
        }
        for (font_size, accent) in (10..=30).zip(std::iter::once(None).chain(Hue::ALL.map(Some)).cycle()) {
            let settings = Settings { font_size, accent, ..defaults.clone() };
            save_to(&file, &settings).unwrap();
            let json = read_json(&file);
            assert_eq!(json["font_size"], font_size);
            assert_eq!(json["accent"], accent_name(accent));
            assert_eq!(load_from(&file), settings);
        }
    }

    #[test]
    fn properties_in_document_round_trips_and_unknown_values_are_source() {
        let (_dir, file) = temporary();
        written(&file, "{}");
        let defaults = load_from(&file);
        assert!(!defaults.properties_hidden);
        assert_eq!(to_json(&defaults)["properties_in_document"], "source");

        for hidden in [true, false] {
            let settings = Settings { properties_hidden: hidden, ..defaults.clone() };
            save_to(&file, &settings).unwrap();
            assert_eq!(read_json(&file)["properties_in_document"], if hidden { "hidden" } else { "source" });
            assert_eq!(load_from(&file), settings);
        }
        written(&file, r#"{"properties_in_document":"hidden"}"#);
        assert!(load_from(&file).properties_hidden);
        for given in [r#""source""#, r#""other""#, "true", "1", "null"] {
            written(&file, &format!("{{\"properties_in_document\":{given}}}"));
            assert!(!load_from(&file).properties_hidden, "{given}");
        }
    }

    #[test]
    fn invalid_hotkey_types_do_not_replace_disabled_or_custom_keys() {
        let (_dir, file) = temporary();
        written(&file, r#"{"hotkeys":{"bad":42,"disabled":null,"custom":"secondary-k"}}"#);
        let keys = load_from(&file).hotkeys;
        assert_eq!(keys.len(), 2);
        assert_eq!(keys["disabled"], None);
        assert_eq!(keys["custom"].as_deref(), Some("secondary-k"));
        assert_eq!(path().file_name().unwrap(), "settings.json");
    }

    #[test]
    fn the_feature_settings_round_trip_as_objects() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let mut settings = Settings::default();
        settings.kanban.insert("lane-width".into(), 272.into());
        settings.tasks.insert("global-filter".into(), "#task".into());
        settings.task_notes.insert("folder".into(), "Tasks".into());
        settings.pdf.insert("adapt-to-theme".into(), true.into());
        save_to(&file, &settings).unwrap();
        let loaded = load_from(&file);
        let mut features = loaded.features();
        assert_eq!(features.get(Feature::Kanban), &settings.kanban);
        features.get_mut(Feature::Kanban).clear();
        assert!(features.kanban.is_empty());
        assert_eq!(loaded.kanban, settings.kanban);
        assert_eq!(loaded.tasks, settings.tasks);
        assert_eq!(loaded.task_notes, settings.task_notes);
        assert_eq!(loaded.pdf, settings.pdf);
    }

    #[test]
    fn the_window_frame_round_trips_and_an_unknown_one_is_custom() {
        let (_dir, file) = temporary();
        written(&file, "{}");
        assert_eq!(to_json(&load_from(&file))["window_frame"], "custom");

        for (frame, name) in [(WindowFrame::Custom, "custom"), (WindowFrame::Native, "native")] {
            let settings = Settings { window_frame: frame, ..Settings::default() };
            save_to(&file, &settings).unwrap();
            assert_eq!(read_json(&file)["window_frame"], name);
            assert_eq!(load_from(&file).window_frame, frame);
        }
        for given in [r#""other""#, "true", "1", "null"] {
            written(&file, &format!("{{\"window_frame\":{given}}}"));
            assert_eq!(load_from(&file).window_frame, WindowFrame::Custom, "{given}");
        }
    }

    fn read_json(file: &Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    }

    #[test]
    fn unrecognized_names_read_safely_and_any_font_size_is_taken() {
        let (_dir, file) = temporary();
        written(&file, r#"{"link_format":"other","accent":"beige","font_size":16.5}"#);
        assert_eq!(load_from(&file), Settings::default());
        for (given, expected) in
            [("-1", 1), ("0", 1), ("9", 9), ("31", 31), ("200", 200), ("18446744073709551615", u32::MAX)]
        {
            written(&file, &format!("{{\"font_size\":{given}}}"));
            assert_eq!(load_from(&file).font_size, expected);
        }
    }

    #[test]
    fn any_indent_width_from_one_round_trips() {
        let (_dir, file) = temporary();
        written(&file, "{}");
        assert_eq!(load_from(&file).indent_visual_width, DEFAULT_INDENT_WIDTH);
        for width in 1..=u8::MAX {
            save_to(&file, &Settings { indent_visual_width: width, ..Settings::default() }).unwrap();
            assert_eq!(read_json(&file)["indent_visual_width"], width);
            assert_eq!(load_from(&file).indent_visual_width, width);
        }
        for (given, expected) in
            [("0", 1), ("1", 1), ("8", 8), ("16", 16), ("17", 17), ("255", 255), ("256", 255), ("-4", 1)]
        {
            written(&file, &format!("{{\"indent_visual_width\":{given}}}"));
            assert_eq!(load_from(&file).indent_visual_width, expected, "{given}");
        }
        for given in ["16.5", "\"4\"", "null"] {
            written(&file, &format!("{{\"indent_visual_width\":{given}}}"));
            assert_eq!(load_from(&file).indent_visual_width, DEFAULT_INDENT_WIDTH, "{given}");
        }
    }

    #[test]
    fn hidden_ribbon_buttons_keep_only_known_names_in_ribbon_order() {
        let (_dir, file) = temporary();
        written(&file, r#"{"ribbon_hidden":["theme",1,"whiteboard","other","graph","graph","switcher"]}"#);
        let settings = load_from(&file);
        save_to(&file, &settings).unwrap();
        assert_eq!(read_json(&file)["ribbon_hidden"], serde_json::json!(["switcher", "graph", "whiteboard", "theme"]));
        assert_eq!(load_from(&file), settings);

        written(&file, r#"{"ribbon_hidden":["other"]}"#);
        let settings = load_from(&file);
        assert!(settings.ribbon_hidden.is_empty());
        assert!(to_json(&settings).get("ribbon_hidden").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_settings_file_stays_a_link() {
        let (dir, file) = temporary();
        let real = dir.path().join("dotfiles").join("olivin.json");
        written(&real, r#"{"mine": 1}"#);
        std::fs::create_dir_all(file.parent().expect("the file's folder")).expect("the settings folder");
        std::os::unix::fs::symlink(&real, &file).expect("a link");
        save_changes(&file, &serde_json::Value::Null, &Settings::default()).expect("the settings are saved");
        assert!(file.is_symlink());
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&real).expect("the real file")).expect("JSON");
        assert_eq!(json["mine"], 1);
        assert_eq!(json["theme"], "system");
    }

    #[test]
    fn the_switches_round_trip_through_json() {
        let settings = Settings {
            fold_headings: false,
            fold_indent: false,
            smart_lists: false,
            indent_with_tabs: false,
            strict_line_breaks: true,
            convert_pasted_html: false,
            vim_keys: true,
            confirm_delete: true,
            tab_header: false,
            ribbon: false,
            mode_in_status: true,
            file_icons: false,
            inline_title: true,
            focus_new_tabs: false,
            translucent_window: true,
            startup_notice: true,
            ..Settings::default()
        };
        let json = to_json(&settings);
        let back = from_json(&json, &ThemeCatalog::default());
        for (key, default, get) in SWITCHES {
            assert_eq!(get(&settings), !default, "{key}");
            assert_eq!(json[key], !default, "{key}");
            assert_eq!(get(&back), !default, "{key}");
        }
    }
}
