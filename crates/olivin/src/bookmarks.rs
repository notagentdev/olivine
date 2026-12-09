//! Bookmarks: files, folders and searches the user wants at hand, kept in
//! `<vault>/.olivin/bookmarks.json`, and the panel that lists them in place of
//! the file tree. Contract: `docs/contracts.md`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Point, Render, SharedString, Stateful, UniformListScrollHandle, WeakEntity, Window, canvas, div,
    prelude::*, px, uniform_list,
};
use olivin_core::VaultPath;
use olivin_editor::Editor;
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon, icon_button, theme, tooltip};
use olivin_vault::{Entry, Vault};
use serde_json::{Map, Value};

use super::Workspace;
use crate::named;
use crate::sidebar::menu_at;
use crate::workspace::note_menu::{menu_item, menu_surface};

const FILE: &str = ".olivin/bookmarks.json";
const ROW_HEIGHT: f32 = 26.0;
const TOOLBAR_HEIGHT: f32 = 40.0;
const PADDING: f32 = 8.0;
const MENU: [&str; 4] = ["Rename", "Move up", "Move down", "Remove"];

/// What a bookmark points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    File(VaultPath),
    Folder(VaultPath),
    Search(String),
}

impl Kind {
    fn path(&self) -> Option<&VaultPath> {
        match self {
            Self::File(path) | Self::Folder(path) => Some(path),
            Self::Search(_) => None,
        }
    }

    /// The name a bookmark without a title has: the file or folder without `.md`, else the query.
    fn name(&self) -> String {
        match self {
            Self::File(path) | Self::Folder(path) => {
                let name = path.file_name();
                name.strip_suffix(".md").unwrap_or(name).to_owned()
            }
            Self::Search(query) => query.clone(),
        }
    }

    fn icon(&self) -> IconName {
        match self {
            Self::File(_) => IconName::File,
            Self::Folder(_) => IconName::Folder,
            Self::Search(_) => IconName::Search,
        }
    }
}

struct Bookmark {
    kind: Kind,
    title: Option<String>,
    /// The keys of the item this version does not know, written back as they were.
    rest: Map<String, Value>,
}

impl Bookmark {
    fn parse(value: &Value) -> Option<Self> {
        let map = value.as_object()?;
        let text = |key: &str| map.get(key).and_then(Value::as_str);
        let (kind, used) = match text("type")? {
            "file" => (Kind::File(VaultPath::new(text("path")?)?), "path"),
            "folder" => (Kind::Folder(VaultPath::new(text("path")?)?), "path"),
            "search" => (Kind::Search(text("query")?.to_owned()), "query"),
            _ => return None,
        };
        let title = text("title").filter(|title| !title.is_empty()).map(str::to_owned);
        let mut rest = map.clone();
        for key in ["type", used, "title"] {
            rest.remove(key);
        }
        Some(Self { kind, title, rest })
    }

    fn to_json(&self) -> Value {
        let mut map = self.rest.clone();
        let (kind, key, value) = match &self.kind {
            Kind::File(path) => ("file", "path", path.as_str()),
            Kind::Folder(path) => ("folder", "path", path.as_str()),
            Kind::Search(query) => ("search", "query", query.as_str()),
        };
        map.insert("type".into(), kind.into());
        map.insert(key.into(), value.into());
        if let Some(title) = &self.title {
            map.insert("title".into(), title.as_str().into());
        }
        Value::Object(map)
    }
}

/// The bookmarks of a vault, as the file holds them.
#[derive(Default)]
struct List {
    items: Vec<Bookmark>,
    /// The keys of the file this version does not know.
    rest: Map<String, Value>,
    /// Items of a kind this version does not know: not shown, kept at the end.
    foreign: Vec<Value>,
}

impl List {
    /// The file's bookmarks; one that cannot be read is no bookmarks and stays as it is until a write.
    fn load(vault: &Vault) -> Self {
        let json =
            file_path().and_then(|path| vault.read(&path).ok()).and_then(|text| serde_json::from_str(&text).ok());
        let Some(Value::Object(mut rest)) = json else { return Self::default() };
        let mut list = Self::default();
        if let Some(Value::Array(items)) = rest.remove("items") {
            for item in items {
                match Bookmark::parse(&item) {
                    Some(bookmark) => list.items.push(bookmark),
                    None => list.foreign.push(item),
                }
            }
        }
        list.rest = rest;
        list
    }

    fn save(&self, vault: &Vault) -> Result<(), String> {
        let mut map = self.rest.clone();
        let items = self.items.iter().map(Bookmark::to_json).chain(self.foreign.iter().cloned()).collect();
        map.insert("items".into(), Value::Array(items));
        let text = serde_json::to_string_pretty(&Value::Object(map)).map_err(|error| error.to_string())?;
        let path = file_path().ok_or("no path")?;
        vault.write(&path, &text).map_err(|error| error.to_string())
    }
}

/// The path of the bookmarks file.
fn file_path() -> Option<VaultPath> {
    VaultPath::new(FILE)
}

/// What the panel tells the workspace.
pub(super) enum BookmarksEvent {
    Open(Kind),
    /// A bookmark whose file is not in the vault any more was clicked.
    Gone(VaultPath),
    /// The button at the top: bookmark the active tab.
    AddActive,
    /// The list changed: it is to be written.
    Changed,
}

struct Row {
    kind: Kind,
    name: SharedString,
    gone: bool,
}

pub(super) struct BookmarksPanel {
    list: List,
    /// The files and folders of the list that the vault does not have.
    missing: HashSet<VaultPath>,
    rows: Rc<Vec<Row>>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// Where the panel was last drawn, in window coordinates.
    area: Rc<RefCell<Bounds<Pixels>>>,
    /// The bookmark whose menu is open, and where the menu sits.
    menu: Option<(usize, Point<Pixels>)>,
    /// The bookmark whose name is a field.
    rename: Option<(usize, Entity<Editor>)>,
}

impl EventEmitter<BookmarksEvent> for BookmarksPanel {}

impl BookmarksPanel {
    fn new(list: List, cx: &mut Context<Self>) -> Self {
        let mut panel = Self {
            list,
            missing: HashSet::new(),
            rows: Rc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            area: Rc::new(RefCell::new(Bounds::default())),
            menu: None,
            rename: None,
        };
        panel.rebuild();
        panel
    }

    fn rebuild(&mut self) {
        let rows = self.list.items.iter().map(|item| Row {
            kind: item.kind.clone(),
            name: item.title.clone().unwrap_or_else(|| item.kind.name()).into(),
            gone: item.kind.path().is_some_and(|path| self.missing.contains(path)),
        });
        self.rows = Rc::new(rows.collect());
    }

    /// Looks which files and folders of the list the vault has. Asked when the entries change.
    pub(super) fn set_entries(&mut self, entries: &[Entry], cx: &mut Context<Self>) {
        let present: HashSet<&VaultPath> = entries.iter().map(|entry| &entry.path).collect();
        self.missing = self
            .list
            .items
            .iter()
            .filter_map(|item| item.kind.path())
            .filter(|path| !present.contains(path))
            .cloned()
            .collect();
        self.rebuild();
        cx.notify();
    }

    /// The files and folders that are bookmarked.
    pub(super) fn paths(&self) -> HashSet<VaultPath> {
        self.list.items.iter().filter_map(|item| item.kind.path()).cloned().collect()
    }

    pub(super) fn save(&self, vault: &Vault) -> Result<(), String> {
        self.list.save(vault)
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.rebuild();
        cx.emit(BookmarksEvent::Changed);
        cx.notify();
    }

    /// Bookmarks `kind`, unless it is bookmarked already.
    pub(super) fn add(&mut self, kind: Kind, cx: &mut Context<Self>) -> bool {
        if self.list.items.iter().any(|item| item.kind == kind) {
            return false;
        }
        self.list.items.push(Bookmark { kind, title: None, rest: Map::new() });
        self.changed(cx);
        true
    }

    /// "Bookmark" and "Remove bookmark" of the file tree.
    pub(super) fn toggle(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if self.add(kind.clone(), cx) {
            return;
        }
        self.list.items.retain(|item| item.kind != kind);
        self.changed(cx);
    }

    /// The bookmarks at or below `from` are at or below `to` now.
    pub(super) fn follow(&mut self, from: &VaultPath, to: &VaultPath, cx: &mut Context<Self>) {
        let mut moved = false;
        for item in &mut self.list.items {
            if let Kind::File(path) | Kind::Folder(path) = &mut item.kind {
                let Some(now) = relocated(path, from, to) else { continue };
                *path = now;
                moved = true;
            }
        }
        if moved {
            self.changed(cx);
        }
    }

    /// The bookmarks at or below `path` are gone with it.
    pub(super) fn forget(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        let before = self.list.items.len();
        self.list
            .items
            .retain(|item| item.kind.path().is_none_or(|bookmarked| relocated(bookmarked, path, path).is_none()));
        if self.list.items.len() != before {
            self.changed(cx);
        }
    }

    fn clicked(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        match row.kind.path().filter(|_| row.gone) {
            Some(path) => cx.emit(BookmarksEvent::Gone(path.clone())),
            None => cx.emit(BookmarksEvent::Open(row.kind.clone())),
        }
    }

    fn open_menu(&mut self, index: usize, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.rename = None;
        self.menu = Some((index, menu_at(position, *self.area.borrow(), MENU.len())));
        window.focus(&self.focus);
        cx.notify();
    }

    fn choose(&mut self, index: usize, item: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        match item {
            0 => self.begin_rename(index, window, cx),
            1 => self.shift(index, -1, cx),
            2 => self.shift(index, 1, cx),
            _ => {
                if index < self.list.items.len() {
                    self.list.items.remove(index);
                    self.changed(cx);
                }
            }
        }
        cx.notify();
    }

    fn shift(&mut self, index: usize, by: isize, cx: &mut Context<Self>) {
        let Some(other) = index.checked_add_signed(by).filter(|other| *other < self.list.items.len()) else { return };
        if index < self.list.items.len() {
            self.list.items.swap(index, other);
            self.changed(cx);
        }
    }

    fn begin_rename(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        let name = row.name.to_string();
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(name, "Title", cx);
            editor.select_all(cx);
            editor
        });
        window.focus(&editor.read(cx).focus_handle(cx));
        window.prevent_default();
        self.rename = Some((index, editor));
        self.scroll.scroll_to_item(index, gpui::ScrollStrategy::Center);
        cx.notify();
    }

    /// Ends the rename: the text is the title, an empty text takes the title away.
    fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, editor)) = self.rename.take() else { return };
        window.focus(&self.focus);
        let title = editor.read(cx).text().trim().to_owned();
        if let Some(item) = self.list.items.get_mut(index) {
            item.title = Some(title).filter(|title| !title.is_empty());
            self.changed(cx);
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" if self.rename.is_some() => {
                self.commit_rename(window, cx);
                cx.stop_propagation();
            }
            "escape" if self.rename.is_some() || self.menu.is_some() => {
                if self.rename.take().is_some() {
                    window.focus(&self.focus);
                }
                self.menu = None;
                cx.notify();
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    /// A left press that the rename field did not take ends the rename.
    fn pressed(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.rename.take().is_some() {
            cx.notify();
        }
    }

    fn close_menu(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn menu_element(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (index, at) = self.menu?;
        let theme = theme(cx).clone();
        let items = MENU.iter().enumerate().map(|(item, label)| {
            menu_item(format!("bookmark-menu-{item}"), label, theme.text, &theme)
                .on_click(cx.listener(move |this, _, window, cx| this.choose(index, item, window, cx)))
        });
        Some(
            named(menu_surface(&theme).absolute().left(at.x).top(at.y), "bookmark-menu")
                .on_mouse_down_out(cx.listener(Self::close_menu))
                .children(items),
        )
    }
}

/// Where `path` is once `from` is at `to`; `None` when `path` is not at or below `from`.
fn relocated(path: &VaultPath, from: &VaultPath, to: &VaultPath) -> Option<VaultPath> {
    if path == from {
        return Some(to.clone());
    }
    let rest = path.as_str().strip_prefix(from.as_str())?.strip_prefix('/')?;
    to.join(rest)
}

impl Render for BookmarksPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let rows = self.rows.clone();
        let count = rows.len();
        let panel = cx.entity().downgrade();
        let scroll = self.scroll.clone();
        let rename = self.rename.as_ref().map(|(index, editor)| (*index, editor.clone()));
        let menu = self.menu_element(cx);
        let area = self.area.clone();
        let row_theme = theme.clone();
        let body = if count == 0 {
            named(div().p(px(12.)), "no-bookmarks")
                .text_color(theme.text_faint)
                .child("No bookmarks")
                .into_any_element()
        } else {
            div()
                .flex_1()
                .overflow_hidden()
                .px(px(PADDING))
                .child(
                    uniform_list("bookmark-rows", count, move |range: Range<usize>, _, _| {
                        rows_in_range(&rows, range, rename.clone(), &panel, &row_theme)
                    })
                    .track_scroll(scroll)
                    .h_full(),
                )
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.surface)
            .text_color(theme.text)
            .text_size(FONT_UI_SMALL)
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .child(
                canvas(move |bounds, _, _| *area.borrow_mut() = bounds, |_, _, _, _: &mut App| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div().flex().flex_none().items_center().justify_center().h(px(TOOLBAR_HEIGHT)).child(
                    icon_button("bookmarks-add", IconName::Add, cx)
                        .debug_selector(|| "bookmarks-add".to_owned())
                        .tooltip(tooltip("Bookmark the active tab"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(BookmarksEvent::AddActive))),
                ),
            )
            .child(body)
            .children(menu)
    }
}

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<Row>>,
    range: Range<usize>,
    rename: Option<(usize, Entity<Editor>)>,
    panel: &WeakEntity<BookmarksPanel>,
    theme: &Theme,
) -> Vec<Stateful<Div>> {
    let (muted, faint, hover, accent, background) =
        (theme.text_muted, theme.text_faint, theme.surface_hover, theme.accent, theme.background);
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let field = rename.as_ref().filter(|(renaming, _)| *renaming == index).map(|(_, editor)| editor.clone());
            let editing = field.is_some();
            let name = match field {
                Some(editor) => div()
                    .flex_1()
                    .h_full()
                    .rounded(RADIUS_S)
                    .border_1()
                    .border_color(accent)
                    .bg(background)
                    .child(editor)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .into_any_element(),
                None => div().flex_1().truncate().pl(px(4.)).child(row.name.clone()).into_any_element(),
            };
            let click = panel.clone();
            let press = panel.clone();
            let element = named(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .pl(px(4.))
                    .rounded(RADIUS_S)
                    .cursor_pointer(),
                format!("bookmark-row-{index}"),
            )
            .text_color(if row.gone { faint } else { muted })
            .hover(move |style| style.bg(hover))
            .child(icon(row.kind.icon()).size(px(14.)).flex_none().text_color(faint))
            .child(name)
            .when(!editing, |element| {
                element.on_click(move |_, _, cx| {
                    click.update(cx, |this, cx| this.clicked(index, cx)).ok();
                })
            });
            Some(element.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                press.update(cx, |this, cx| this.open_menu(index, event.position, window, cx)).ok();
            }))
        })
        .collect()
}

/// The panel of the vault `session` has open, with its list read from the file.
pub(super) fn panel(vault: &Vault, window: &mut Window, cx: &mut Context<Workspace>) -> Entity<BookmarksPanel> {
    let list = List::load(vault);
    let panel = cx.new(|cx| BookmarksPanel::new(list, cx));
    cx.subscribe_in(&panel, window, |this, _, event: &BookmarksEvent, window, cx| {
        this.bookmarks_event(event, window, cx);
    })
    .detach();
    panel
}

impl Workspace {
    fn bookmarks_event(&mut self, event: &BookmarksEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            BookmarksEvent::Open(Kind::File(path)) => self.open_path(path, window, cx),
            BookmarksEvent::Open(Kind::Folder(path)) => {
                self.show_files(window, cx);
                self.sidebar.update(cx, |sidebar, cx| sidebar.reveal(path, cx));
            }
            BookmarksEvent::Open(Kind::Search(query)) => {
                if self.search.is_none() {
                    self.toggle_search(window, cx);
                }
                if let Some(search) = self.search.clone() {
                    search.update(cx, |search, cx| search.set_query(query.clone(), cx));
                }
            }
            BookmarksEvent::Gone(path) => {
                self.report(format!("{} is not in the vault any more", path.file_name()), cx);
            }
            BookmarksEvent::AddActive => self.bookmark_active(cx),
            BookmarksEvent::Changed => {
                if let Err(error) = self.bookmarks.read(cx).save(self.session.vault()) {
                    self.report(format!("cannot save the bookmarks: {error}"), cx);
                }
                self.sync_bookmarks(cx);
            }
        }
    }

    /// Takes the place of the file tree (and of the search panel) and gets the keys.
    pub(super) fn show_bookmarks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_search(window, cx);
        self.bookmarks_shown = true;
        window.focus(&self.bookmarks.read(cx).focus);
        cx.notify();
    }

    /// Tells the tree which files are bookmarked and the panel which of them are gone.
    pub(super) fn sync_bookmarks(&mut self, cx: &mut Context<Self>) {
        let marked = self.bookmarks.read(cx).paths();
        self.sidebar.update(cx, |sidebar, cx| sidebar.set_bookmarked(marked, cx));
        let entries = self.session.entries();
        self.bookmarks.update(cx, |panel, cx| panel.set_entries(entries, cx));
    }

    fn bookmark(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if !self.bookmarks.update(cx, |panel, cx| panel.add(kind, cx)) {
            self.report("Already bookmarked", cx);
        }
    }

    /// "Bookmark the active tab": the file it shows.
    pub(super) fn bookmark_active(&mut self, cx: &mut Context<Self>) {
        match self.active.and_then(|index| self.tabs.get(index)).and_then(super::Tab::path) {
            Some(path) => self.bookmark(Kind::File(path.clone()), cx),
            None => self.report("Only a file can be bookmarked", cx),
        }
    }

    /// "Bookmark the current search": the query of the search panel, while it has one.
    pub(super) fn bookmark_search(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.search.clone() else {
            return self.report("There is no search to bookmark", cx);
        };
        let query = panel.read(cx).query().trim().to_owned();
        if query.is_empty() {
            return self.report("There is no search to bookmark", cx);
        }
        self.bookmark(Kind::Search(query), cx);
    }

    /// "Bookmark" and "Remove bookmark" in the menu of the file tree.
    pub(super) fn toggle_bookmark(&mut self, path: &VaultPath, is_dir: bool, cx: &mut Context<Self>) {
        let kind = if is_dir { Kind::Folder(path.clone()) } else { Kind::File(path.clone()) };
        self.bookmarks.update(cx, |panel, cx| panel.toggle(kind, cx));
    }

    /// The app renamed or moved `from` to `to`: its bookmarks follow.
    pub(super) fn bookmarks_follow(&mut self, from: &VaultPath, to: &VaultPath, cx: &mut Context<Self>) {
        self.bookmarks.update(cx, |panel, cx| panel.follow(from, to, cx));
    }

    /// The app deleted `path`: its bookmarks are gone.
    pub(super) fn bookmarks_forget(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        self.bookmarks.update(cx, |panel, cx| panel.forget(path, cx));
    }
}

#[cfg(test)]
impl Workspace {
    /// The bookmarks as the panel lists them: the name and whether the row is drawn as gone.
    pub(crate) fn bookmarks_for_test(&self, cx: &App) -> Vec<(String, bool)> {
        self.bookmarks.read(cx).rows.iter().map(|row| (row.name.to_string(), row.gone)).collect()
    }

    pub(crate) fn bookmarks_shown_for_test(&self) -> bool {
        self.bookmarks_shown
    }
}
