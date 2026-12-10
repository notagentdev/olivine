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
use olivin_ui::{
    FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_M, RADIUS_S, Theme, ThemeMode, icon_button, theme,
    theme_catalog,
};
use olivin_vault::{AttachmentPlace, NewNotePlace, Trash, VaultConfig, format, now};

use crate::commands::{self, Command, Hotkeys};
use crate::named;
use crate::palette::key_chips;

#[path = "settings_agents.rs"]
mod agents;

pub(crate) use agents::AgentsInitial;
#[cfg(test)]
pub(crate) use agents::RuleList;

actions!(settings_view, [CloseSettings, CommitField]);

/// The key context of the modal. While a key is awaited, `Capturing` is added.
const CONTEXT: &str = "Settings";
const IDLE: &str = "Settings && !Capturing";
pub(crate) const WIDTH: f32 = 860.;
pub(crate) const HEIGHT: f32 = 600.;
pub(crate) const MARGIN: f32 = 32.;
const FIELD_WIDTH: f32 = 220.;
const TOGGLE: (f32, f32) = (34., 18.);
const KNOB: f32 = 14.;

/// Binds the keys of the modal. Call once at startup.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseSettings, Some(IDLE)),
        KeyBinding::new("secondary-,", CloseSettings, Some(IDLE)),
        KeyBinding::new("enter", CommitField, Some(IDLE)),
    ]);
}

/// What the modal tells the workspace.
pub(crate) enum SettingsEvent {
    Close,
    EditorMode(Mode),
    EditorOptions(EditorOptions),
    MentionsInNote(bool),
    PagePreview(bool),
    LoadWebPictures(bool),
    WebViewerLinks(bool),
    Theme(ThemeMode),
    DeletedFiles(Trash),
    Config(Box<VaultConfig>),
    Hotkeys(Hotkeys),
    ViewRecovery,
    ClearRecovery,
    AgentsToggled,
}

/// What the modal starts from.
pub(crate) struct Initial {
    pub editor_mode: Mode,
    pub editor_options: EditorOptions,
    pub mentions_in_note: bool,
    pub page_preview: bool,
    pub load_web_pictures: bool,
    pub web_viewer_links: bool,
    pub theme: ThemeMode,
    pub deleted_files: Trash,
    pub config: VaultConfig,
    pub hotkeys: Hotkeys,
    pub agents: Option<AgentsInitial>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Section {
    Editor,
    Files,
    Appearance,
    Hotkeys,
    Daily,
    Templates,
    Unique,
    Recovery,
    Agents,
}

const SECTIONS: [(Section, &str, &str); 9] = [
    (Section::Editor, "editor", "Editor"),
    (Section::Files, "files", "Files and links"),
    (Section::Appearance, "appearance", "Appearance"),
    (Section::Hotkeys, "hotkeys", "Hotkeys"),
    (Section::Daily, "daily", "Daily notes"),
    (Section::Templates, "templates", "Templates"),
    (Section::Unique, "unique", "Unique notes"),
    (Section::Recovery, "recovery", "File recovery"),
    (Section::Agents, "agents", "Agents"),
];

/// A text field of the modal.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum FieldId {
    NewFolder,
    AttachFolder,
    AttachSub,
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
    Filter,
}

const FIELDS: [FieldId; 15] = [
    FieldId::NewFolder,
    FieldId::AttachFolder,
    FieldId::AttachSub,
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
    FieldId::Filter,
];

impl FieldId {
    /// The name the test selector is made of, and the placeholder of the field.
    fn name(self) -> (&'static str, &'static str) {
        match self {
            Self::NewFolder => ("new-folder", "Folder, e.g. Inbox"),
            Self::AttachFolder => ("attachments-folder", "Folder, e.g. Files"),
            Self::AttachSub => ("attachments-sub", "Name, e.g. attachments"),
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
            Self::Filter => ("filter", "Filter"),
        }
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
        FieldId::Filter => String::new(),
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
        FieldId::Filter => true,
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
    theme: ThemeMode,
    config: VaultConfig,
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
        for id in FIELDS {
            let text = text_of(id, &initial.config);
            let editor = cx.new(|cx| Editor::single_line(text, id.name().1, cx));
            let handle = editor.read(cx).focus_handle(cx);
            // The preview and the border follow the field.
            subscriptions.push(cx.observe(&editor, |_, _, cx| cx.notify()));
            subscriptions.push(cx.on_focus(&handle, window, |_, _, cx| cx.notify()));
            if id != FieldId::Filter {
                subscriptions.push(cx.on_blur(&handle, window, move |this, _, cx| this.commit(id, cx)));
            }
            fields.push((id, editor));
        }
        Self {
            focus: cx.focus_handle(),
            capture: cx.focus_handle(),
            section: Section::Editor,
            editor_mode: initial.editor_mode,
            editor_options: initial.editor_options,
            mentions_in_note: initial.mentions_in_note,
            page_preview: initial.page_preview,
            load_web_pictures: initial.load_web_pictures,
            web_viewer_links: initial.web_viewer_links,
            theme: initial.theme,
            new_place: new_place(&initial.config),
            attachment_place: attachment_place(&initial.config),
            deleted_files: initial.deleted_files,
            config: initial.config,
            hotkeys: initial.hotkeys,
            fields,
            errors: BTreeSet::new(),
            waiting: None,
            confirm_clear: false,
            agents: initial.agents.map(|init| agents::AgentsSection::new(init, window, cx)),
            _subscriptions: subscriptions,
        }
    }

    fn editor(&self, id: FieldId) -> Option<&Entity<Editor>> {
        self.fields.iter().find(|(field, _)| *field == id).map(|(_, editor)| editor)
    }

    pub(crate) fn text(&self, id: FieldId, cx: &App) -> String {
        self.editor(id).map(|editor| editor.read(cx).text().to_string()).unwrap_or_default()
    }

    /// Writes what the field says, when the type can hold it; marks the field when not.
    fn commit(&mut self, id: FieldId, cx: &mut Context<Self>) {
        let mut config = self.config.clone();
        if apply(id, &self.text(id, cx), &mut config) {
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
        cx.emit(SettingsEvent::Close);
    }

    fn open(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_focused(window, cx);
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

    /// The commands the filter leaves, by title or by key, with their keys.
    fn hot_rows(&self, cx: &App) -> Vec<HotRow> {
        let filter = self.text(FieldId::Filter, cx).trim().to_lowercase();
        let keys: Vec<_> =
            commands::all().iter().map(|command| (command, commands::key_of(command, &self.hotkeys))).collect();
        let same = |a: &str, b: &str| key_chips(a) == key_chips(b);
        keys.iter()
            .filter(|(command, key)| {
                command.title.to_lowercase().contains(&filter)
                    || key.as_deref().is_some_and(|key| key.to_lowercase().contains(&filter))
            })
            .map(|(command, key)| HotRow {
                id: command.id,
                title: command.title,
                clash: key.as_deref().is_some_and(|key| {
                    keys.iter().filter(|(_, other)| other.as_deref().is_some_and(|other| same(key, other))).count() > 1
                }),
                key: key.clone(),
            })
            .collect()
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
        named(div(), format!("settings-field-{}", id.name().0))
            .flex()
            .items_center()
            .w(px(FIELD_WIDTH))
            .h(px(28.))
            .px(px(8.))
            .rounded(RADIUS_S)
            .bg(theme.background)
            .border_1()
            .border_color(border)
            .children(self.editor(id).cloned())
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

    fn rows(&mut self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = theme(cx).clone();
        let row = |title: &'static str, help: &'static str, control: AnyElement| -> AnyElement {
            settings_row(title, help, control, &theme)
        };
        let group = |buttons: Vec<Stateful<Div>>| div().flex().flex_wrap().justify_end().gap_1().children(buttons);
        let stack = |buttons: Div, field: Option<Stateful<Div>>| {
            div().flex().flex_col().items_end().gap_2().child(buttons).children(field).into_any_element()
        };
        match self.section {
            Section::Editor => {
                let mode = self.editor_mode;
                let buttons = vec![
                    self.button(
                        "settings-mode-live",
                        "Live Preview",
                        mode == Mode::LivePreview,
                        |this, _, cx| this.set_mode(Mode::LivePreview, cx),
                        cx,
                    ),
                    self.button(
                        "settings-mode-source",
                        "Source",
                        mode == Mode::Source,
                        |this, _, cx| this.set_mode(Mode::Source, cx),
                        cx,
                    ),
                    self.button(
                        "settings-mode-reading",
                        "Reading",
                        mode == Mode::Reading,
                        |this, _, cx| this.set_mode(Mode::Reading, cx),
                        cx,
                    ),
                ];
                vec![
                    row(
                        "Default editing mode",
                        "How notes open: Live Preview hides the Markdown, Source shows all of it.",
                        group(buttons).into_any_element(),
                    ),
                    row(
                        "Linked mentions in the note",
                        "Show the blocks that link to a note below its text.",
                        self.switch(
                            "settings-mentions",
                            self.mentions_in_note,
                            |this, _, cx| this.toggle_mentions(cx),
                            cx,
                        )
                        .into_any_element(),
                    ),
                    row(
                        "Page preview",
                        "Show what a link leads to when the pointer rests on it (in Live Preview and Source with the secondary key down).",
                        self.switch(
                            "settings-page-preview",
                            self.page_preview,
                            |this, _, cx| this.toggle_page_preview(cx),
                            cx,
                        )
                        .into_any_element(),
                    ),
                    row(
                        "Readable line length",
                        "Keep the text column narrow even in a wide window.",
                        self.editor_switch("settings-readable-line-length", |o| &mut o.readable_line_length, cx),
                    ),
                    row(
                        "Show line numbers",
                        "Number the source lines to the left of the text while editing.",
                        self.editor_switch("settings-line-numbers", |o| &mut o.line_numbers, cx),
                    ),
                    row(
                        "Show indentation guides",
                        "Draw a vertical line from each parent item to its nested items.",
                        self.editor_switch("settings-indentation-guides", |o| &mut o.indentation_guides, cx),
                    ),
                    row(
                        "Auto-pair brackets",
                        "Close brackets and quotes as you type or wrap selected text in them.",
                        self.editor_switch("settings-pair-brackets", |o| &mut o.pair_brackets, cx),
                    ),
                    row(
                        "Auto-pair Markdown syntax",
                        "Wrap selected text in Markdown marks and close backticks as you type.",
                        self.editor_switch("settings-pair-markdown", |o| &mut o.pair_markdown, cx),
                    ),
                ]
            }
            Section::Files => {
                let place = self.new_place;
                let new = vec![
                    self.button(
                        "settings-new-vault",
                        "Vault folder",
                        place == Place::Vault,
                        |this, _, cx| this.choose_new(Place::Vault, cx),
                        cx,
                    ),
                    self.button(
                        "settings-new-same",
                        "Same folder as current file",
                        place == Place::Same,
                        |this, _, cx| this.choose_new(Place::Same, cx),
                        cx,
                    ),
                    self.button(
                        "settings-new-folder",
                        "A folder",
                        place == Place::Folder,
                        |this, _, cx| this.choose_new(Place::Folder, cx),
                        cx,
                    ),
                ];
                let place = self.attachment_place;
                let attachments = vec![
                    self.button(
                        "settings-attachments-vault",
                        "Vault folder",
                        place == Place::Vault,
                        |this, _, cx| this.choose_attachments(Place::Vault, cx),
                        cx,
                    ),
                    self.button(
                        "settings-attachments-same",
                        "Same folder as current file",
                        place == Place::Same,
                        |this, _, cx| this.choose_attachments(Place::Same, cx),
                        cx,
                    ),
                    self.button(
                        "settings-attachments-sub",
                        "Subfolder under current folder",
                        place == Place::Sub,
                        |this, _, cx| this.choose_attachments(Place::Sub, cx),
                        cx,
                    ),
                    self.button(
                        "settings-attachments-folder",
                        "A folder",
                        place == Place::Folder,
                        |this, _, cx| this.choose_attachments(Place::Folder, cx),
                        cx,
                    ),
                ];
                let new_field = (self.new_place == Place::Folder).then(|| self.field(FieldId::NewFolder, window, cx));
                let attachment_field = match self.attachment_place {
                    Place::Sub => Some(self.field(FieldId::AttachSub, window, cx)),
                    Place::Folder => Some(self.field(FieldId::AttachFolder, window, cx)),
                    _ => None,
                };
                let deleted = [
                    ("settings-deleted-vault", "Olivine trash (.trash folder)", Trash::Vault),
                    ("settings-deleted-system", "System trash", Trash::System),
                    ("settings-deleted-permanent", "Permanently delete", Trash::Permanent),
                ]
                .into_iter()
                .map(|(key, label, trash)| {
                    self.button(
                        key,
                        label,
                        self.deleted_files == trash,
                        move |this, _, cx| this.set_deleted_files(trash, cx),
                        cx,
                    )
                })
                .collect::<Vec<_>>();
                vec![
                    row("Default location for new notes", "Where a new note is made.", stack(group(new), new_field)),
                    row(
                        "Default location for new attachments",
                        "Where pasted and dropped files are put.",
                        stack(group(attachments), attachment_field),
                    ),
                    row("Deleted files", "Where a deleted file goes.", group(deleted).into_any_element()),
                    row(
                        "Load pictures from the web",
                        "The server of a picture learns that the note was opened.",
                        self.switch(
                            "settings-web-pictures",
                            self.load_web_pictures,
                            |this, _, cx| this.toggle_web_pictures(cx),
                            cx,
                        )
                        .into_any_element(),
                    ),
                    row(
                        "Open web links in the web viewer",
                        "Open web pages in a tab instead of in the default browser.",
                        self.switch(
                            "settings-web-viewer-links",
                            self.web_viewer_links,
                            |this, _, cx| this.toggle_web_viewer_links(cx),
                            cx,
                        )
                        .into_any_element(),
                    ),
                ]
            }
            Section::Appearance => {
                let catalog = theme_catalog(cx);
                let modes: Vec<_> = catalog.names().map(|name| catalog.mode(name)).collect();
                std::iter::once(ThemeMode::System)
                    .chain(modes)
                    .map(|mode| {
                        let name = mode.as_str();
                        let key = format!("settings-theme-{name}");
                        let label = if mode == ThemeMode::System { "System" } else { name }.to_owned();
                        self.button(
                            &key,
                            label,
                            self.theme == mode,
                            move |this, _, cx| this.set_theme(mode.clone(), cx),
                            cx,
                        )
                        .w_full()
                        .h(px(36.))
                        .flex()
                        .items_center()
                        .into_any_element()
                    })
                    .collect()
            }
            Section::Hotkeys => self.hotkey_rows(window, cx),
            Section::Daily => vec![
                row(
                    "Date format",
                    "How the name of a daily note is written.",
                    self.field_with_preview(FieldId::DailyFormat, window, cx),
                ),
                row(
                    "New file location",
                    "The folder daily notes are made in.",
                    self.field_with_preview(FieldId::DailyFolder, window, cx),
                ),
                row(
                    "Template file location",
                    "The note a new daily note starts from.",
                    self.field_with_preview(FieldId::DailyTemplate, window, cx),
                ),
                row(
                    "Open daily note on startup",
                    "Open today's note when the vault opens.",
                    self.switch(
                        "settings-daily-open",
                        self.config.daily.open_at_start,
                        |this, _, cx| this.write(|config| config.daily.open_at_start = !config.daily.open_at_start, cx),
                        cx,
                    )
                    .into_any_element(),
                ),
            ],
            Section::Templates => vec![
                row(
                    "Template folder location",
                    "The folder the templates are in.",
                    self.field_with_preview(FieldId::TemplateFolder, window, cx),
                ),
                row(
                    "Date format",
                    "How a template writes the date.",
                    self.field_with_preview(FieldId::TemplateDate, window, cx),
                ),
                row(
                    "Time format",
                    "How a template writes the time.",
                    self.field_with_preview(FieldId::TemplateTime, window, cx),
                ),
            ],
            Section::Unique => vec![
                row(
                    "Format",
                    "How the name of a unique note is written.",
                    self.field_with_preview(FieldId::UniqueFormat, window, cx),
                ),
                row(
                    "Folder",
                    "The folder unique notes are made in. Empty: where new notes go.",
                    self.field_with_preview(FieldId::UniqueFolder, window, cx),
                ),
                row(
                    "Template",
                    "The note a new unique note starts from.",
                    self.field_with_preview(FieldId::UniqueTemplate, window, cx),
                ),
            ],
            Section::Recovery => vec![
                row(
                    "Snapshots",
                    "Keep copies of notes while you work.",
                    self.switch(
                        "settings-recovery-on",
                        self.config.recovery.on,
                        |this, _, cx| this.write(|config| config.recovery.on = !config.recovery.on, cx),
                        cx,
                    )
                    .into_any_element(),
                ),
                row(
                    "Snapshot interval",
                    "Minutes between two snapshots of a note.",
                    self.field_with_preview(FieldId::RecoveryEvery, window, cx),
                ),
                row(
                    "History length",
                    "Days a snapshot is kept.",
                    self.field_with_preview(FieldId::RecoveryKeep, window, cx),
                ),
                row(
                    "Snapshot history",
                    "View or clear this vault’s snapshots.",
                    div()
                        .flex()
                        .gap_2()
                        .child(self.button(
                            "settings-recovery-view",
                            "View",
                            false,
                            |this, window, cx| {
                                this.commit_focused(window, cx);
                                cx.emit(SettingsEvent::ViewRecovery);
                            },
                            cx,
                        ))
                        .child(self.button(
                            if self.confirm_clear { "settings-recovery-confirm" } else { "settings-recovery-clear" },
                            if self.confirm_clear { "Clear all snapshots?" } else { "Clear" },
                            self.confirm_clear,
                            |this, _, cx| {
                                if this.confirm_clear {
                                    cx.emit(SettingsEvent::ClearRecovery);
                                }
                                this.confirm_clear = !this.confirm_clear;
                                cx.notify();
                            },
                            cx,
                        ))
                        .into_any_element(),
                ),
            ],
            Section::Agents => self.agent_rows(window, cx),
        }
    }

    fn hotkey_rows(&mut self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = theme(cx).clone();
        let mut rows = vec![div().pb(px(8.)).child(self.field(FieldId::Filter, window, cx)).into_any_element()];
        for hot in self.hot_rows(cx) {
            let id = hot.id;
            let chips = match (&hot.key, self.waiting == Some(id)) {
                (_, true) => div().text_color(theme.accent_text).child("Press a key…"),
                (None, _) => div().text_color(theme.text_faint).child("Not set"),
                (Some(key), _) => div().flex().gap_1().children(key_chips(key).into_iter().map(|chip| {
                    div()
                        .bg(theme.control)
                        .rounded(RADIUS_S)
                        .px(px(6.))
                        .py(px(1.))
                        .text_color(if hot.clash { theme.error } else { theme.text_muted })
                        .child(chip)
                })),
            };
            let reset = format!("settings-hotkey-{id}-reset");
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(32.))
                    .child(div().text_color(theme.text).child(hot.title))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                named(div(), format!("settings-hotkey-{id}"))
                                    .px(px(4.))
                                    .py(px(2.))
                                    .rounded(RADIUS_S)
                                    .cursor_pointer()
                                    .text_size(FONT_UI_SMALLER)
                                    .hover(|style| style.bg(theme.surface_hover))
                                    .child(chips)
                                    .on_click(
                                        cx.listener(move |this, _, window, cx| this.wait_for_key(id, window, cx)),
                                    ),
                            )
                            .when(self.hotkeys.contains_key(id), |this| {
                                this.child(
                                    icon_button(SharedString::from(reset.clone()), IconName::Close, cx)
                                        .debug_selector(move || reset.clone())
                                        .size(px(22.))
                                        .on_click(cx.listener(move |this, _, _, cx| this.reset_key(id, cx))),
                                )
                            }),
                    )
                    .into_any_element(),
            );
        }
        rows
    }
}

/// One setting: its name and what it does at the left, its control at the right.
fn settings_row(title: &'static str, help: &'static str, control: AnyElement, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .min_h(px(44.))
        .py(px(8.))
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .child(div().text_size(FONT_UI_SMALL).text_color(theme.text).child(title))
                .child(div().text_size(FONT_UI_SMALLER).text_color(theme.text_muted).child(help)),
        )
        .child(div().flex_none().max_w(px(380.)).child(control))
        .into_any_element()
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width - px(2. * MARGIN)).clamp(0., WIDTH);
        let height = f32::from(viewport.height - px(2. * MARGIN)).clamp(0., HEIGHT);
        let rows = self.rows(window, cx);
        let name = SECTIONS.iter().find(|(section, ..)| *section == self.section).map_or("", |(_, _, name)| name);
        let capturing = self.waiting.is_some();

        let sections =
            SECTIONS.iter().filter(|(section, ..)| *section != Section::Agents || self.agents.is_some()).fold(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(200.))
                    .p(px(8.))
                    .gap_1()
                    .border_r_1()
                    .border_color(theme.border),
                |column, (section, key, name)| {
                    let section = *section;
                    let open = self.section == section;
                    column.child(
                        named(div(), format!("settings-section-{key}"))
                            .h(px(30.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .rounded(RADIUS_S)
                            .cursor_pointer()
                            .text_size(FONT_UI_SMALL)
                            .when(open, |row| row.bg(theme.control))
                            .text_color(if open { theme.text } else { theme.text_muted })
                            .hover(|style| style.bg(if open { theme.control } else { theme.surface_hover }))
                            .child(*name)
                            .on_click(cx.listener(move |this, _, window, cx| this.open(section, window, cx))),
                    )
                },
            );
        let content = div()
            .relative()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .child(
                named(div(), "settings-body")
                    .size_full()
                    .overflow_y_scroll()
                    .p(px(24.))
                    .child(
                        div()
                            .mb(px(16.))
                            .text_size(FONT_UI_MEDIUM)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(name),
                    )
                    .children(rows),
            )
            .child(
                icon_button("settings-close", IconName::Close, cx)
                    .debug_selector(|| "settings-close".to_string())
                    .absolute()
                    .top(px(12.))
                    .right(px(12.))
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        let panel = div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseSettings, window, cx| this.close(window, cx)))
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
            .child(sections)
            .child(content)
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
