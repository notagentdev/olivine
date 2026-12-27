//! Bookmarks: the files, folders, searches, groups, headings, blocks and graph the user wants at
//! hand, kept in `<vault>/.olivin/bookmarks.json`, and the panel that lists them in place of the
//! file tree. Contract: `docs/contracts.md`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, SharedString, Stateful, UniformListScrollHandle, WeakEntity,
    Window, canvas, div, prelude::*, px, uniform_list,
};
use olivin_core::{Link, LinkKind, VaultPath};
use olivin_editor::Editor;
use olivin_markdown::{BlockKind, block_at, blocks, id_edit, parse};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon, icon_button, theme, tooltip};
use olivin_vault::{Entry, Vault};
use serde_json::{Map, Value};

use super::{PanelKind, Target, Workspace, composer};
use crate::graph_bar::GraphMode;
use crate::named;
use crate::sidebar::menu_at;
use crate::suggest::fresh_id;
use crate::workspace::note_menu::{menu_item, menu_surface};

const FILE: &str = ".olivin/bookmarks.json";
const ROW_HEIGHT: f32 = 26.0;
const TOOLBAR_HEIGHT: f32 = 40.0;
const PADDING: f32 = 8.0;
/// The gap between two buttons of the bar.
const BUTTON_GAP: f32 = 4.0;
/// How far one level of groups moves a name right.
const INDENT: f32 = 16.0;
/// How far the pointer moves with the button down before a press is a drag.
const DRAG_THRESHOLD: f64 = 4.0;
/// How high the line that shows where a dragged bookmark lands.
const DROP_LINE: f32 = 2.0;
/// The top and the bottom of a group's row: a drop goes into the group between them.
const GROUP_BAND: f32 = 8.0;
const MENU: [&str; 4] = ["Rename", "Move up", "Move down", "Remove"];

/// What a bookmark points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// A file, and the part of it to open: `#Heading`, or `#^id` for a block.
    File(VaultPath, Option<String>),
    Folder(VaultPath),
    Search(String),
    Web(String),
    /// The graph of the vault.
    Graph,
    /// A list of bookmarks; they are the `items` of the `Bookmark` itself.
    Group {
        collapsed: bool,
    },
}

impl Kind {
    fn web(address: &str) -> Option<Self> {
        let url = reqwest::Url::parse(address).ok()?;
        (matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none())
        .then(|| Self::Web(address.to_owned()))
    }

    fn path(&self) -> Option<&VaultPath> {
        match self {
            Self::File(path, _) | Self::Folder(path) => Some(path),
            Self::Search(_) | Self::Web(_) | Self::Graph | Self::Group { .. } => None,
        }
    }

    fn group(&self) -> bool {
        matches!(self, Self::Group { .. })
    }

    fn collapsed(&self) -> bool {
        matches!(self, Self::Group { collapsed: true })
    }

    /// The name a bookmark without a title has: the file or folder without `.md`, then the part of
    /// the file, else the query, else the graph.
    fn name(&self) -> String {
        match self {
            Self::File(path, subpath) => {
                let name = file_name(path);
                match subpath.as_deref().and_then(|part| part.strip_prefix('#')) {
                    Some(part) => format!("{name} > {part}"),
                    None => name,
                }
            }
            Self::Folder(path) => file_name(path),
            Self::Search(query) => query.clone(),
            Self::Web(url) => url.clone(),
            Self::Graph => "Graph".to_owned(),
            Self::Group { .. } => "Group".to_owned(),
        }
    }

    fn icon(&self) -> IconName {
        match self {
            Self::File(_, Some(_)) => IconName::Note,
            Self::File(..) => IconName::File,
            Self::Folder(_) | Self::Group { .. } => IconName::Folder,
            Self::Search(_) => IconName::Search,
            Self::Web(_) => IconName::Globe,
            Self::Graph => IconName::RepoForked,
        }
    }
}

/// The name of a file or folder as the list shows it.
fn file_name(path: &VaultPath) -> String {
    let name = path.file_name();
    name.strip_suffix(".md").unwrap_or(name).to_owned()
}

struct Bookmark {
    kind: Kind,
    title: Option<String>,
    /// The bookmarks of a group, in order.
    items: Vec<Bookmark>,
    /// The items of a group this version does not know: not shown, kept at its end.
    foreign: Vec<Value>,
    /// The keys of the item this version does not know, written back as they were.
    rest: Map<String, Value>,
}

impl Bookmark {
    fn new(kind: Kind) -> Self {
        Self { kind, title: None, items: Vec::new(), foreign: Vec::new(), rest: Map::new() }
    }

    fn parse(value: &Value) -> Option<Self> {
        let map = value.as_object()?;
        let text = |key: &str| map.get(key).and_then(Value::as_str);
        let (kind, used): (Kind, &[&str]) = match text("type")? {
            "file" => {
                let subpath = text("subpath").filter(|part| !part.is_empty()).map(str::to_owned);
                (Kind::File(VaultPath::new(text("path")?)?, subpath), &["path", "subpath"])
            }
            "folder" => (Kind::Folder(VaultPath::new(text("path")?)?), &["path"]),
            "search" => (Kind::Search(text("query")?.to_owned()), &["query"]),
            "url" => (Kind::web(text("url")?)?, &["url"]),
            "graph" => (Kind::Graph, &[]),
            // A group is known by its title: one without a title is an item this version keeps for
            // another and shows nothing of.
            "group" => {
                text("title").filter(|title| !title.is_empty())?;
                let collapsed = map.get("collapsed").and_then(Value::as_bool).unwrap_or(false);
                (Kind::Group { collapsed }, &["items", "collapsed"])
            }
            _ => return None,
        };
        let mut items = Vec::new();
        let mut foreign = Vec::new();
        if kind.group() {
            for child in map.get("items").and_then(Value::as_array).into_iter().flatten() {
                match Self::parse(child) {
                    Some(bookmark) => items.push(bookmark),
                    None => foreign.push(child.clone()),
                }
            }
        }
        let title = text("title").filter(|title| !title.is_empty()).map(str::to_owned);
        let mut rest = map.clone();
        for key in ["type", "title"].into_iter().chain(used.iter().copied()) {
            rest.remove(key);
        }
        Some(Self { kind, title, items, foreign, rest })
    }

    fn to_json(&self) -> Value {
        let mut map = self.rest.clone();
        let kind = match &self.kind {
            Kind::File(..) => "file",
            Kind::Folder(_) => "folder",
            Kind::Search(_) => "search",
            Kind::Web(_) => "url",
            Kind::Graph => "graph",
            Kind::Group { .. } => "group",
        };
        map.insert("type".into(), kind.into());
        match &self.kind {
            Kind::File(path, subpath) => {
                map.insert("path".into(), path.as_str().into());
                if let Some(subpath) = subpath {
                    map.insert("subpath".into(), subpath.as_str().into());
                }
            }
            Kind::Folder(path) => {
                map.insert("path".into(), path.as_str().into());
            }
            Kind::Search(query) => {
                map.insert("query".into(), query.as_str().into());
            }
            Kind::Web(url) => {
                map.insert("url".into(), url.as_str().into());
            }
            Kind::Graph => {}
            Kind::Group { collapsed } => {
                let items = self.items.iter().map(Self::to_json).chain(self.foreign.iter().cloned()).collect();
                map.insert("items".into(), Value::Array(items));
                if *collapsed {
                    map.insert("collapsed".into(), true.into());
                }
            }
        }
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
    /// The bookmarks in the text of the file; `None` when it is no such file.
    fn parse(text: &str) -> Option<Self> {
        let Ok(Value::Object(mut rest)) = serde_json::from_str(text) else { return None };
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
        Some(list)
    }

    fn save(&self, vault: &Vault) -> Result<(VaultPath, String), String> {
        let mut map = self.rest.clone();
        let items = self.items.iter().map(Bookmark::to_json).chain(self.foreign.iter().cloned()).collect();
        map.insert("items".into(), Value::Array(items));
        let text = serde_json::to_string_pretty(&Value::Object(map)).map_err(|error| error.to_string())?;
        let path = file_path().ok_or("no path")?;
        vault.write(&path, &text).map_err(|error| error.to_string())?;
        Ok((path, text))
    }

    /// The items `path` names: the file's own for an empty path.
    fn items_of(&self, path: &[usize]) -> Option<&[Bookmark]> {
        let mut items: &[Bookmark] = &self.items;
        for index in path {
            let item = items.get(*index)?;
            if !item.kind.group() {
                return None;
            }
            items = &item.items;
        }
        Some(items)
    }

    fn items_of_mut(&mut self, path: &[usize]) -> Option<&mut Vec<Bookmark>> {
        fn step<'a>(items: &'a mut Vec<Bookmark>, path: &[usize]) -> Option<&'a mut Vec<Bookmark>> {
            match path.split_first() {
                None => Some(items),
                Some((index, rest)) => {
                    let item = items.get_mut(*index)?;
                    if !item.kind.group() {
                        return None;
                    }
                    step(&mut item.items, rest)
                }
            }
        }
        step(&mut self.items, path)
    }

    fn item(&self, path: &[usize]) -> Option<&Bookmark> {
        let (last, parent) = path.split_last()?;
        self.items_of(parent)?.get(*last)
    }

    fn item_mut(&mut self, path: &[usize]) -> Option<&mut Bookmark> {
        let (last, parent) = path.split_last()?;
        self.items_of_mut(parent)?.get_mut(*last)
    }

    /// Takes the bookmark `path` names out of its list.
    fn take(&mut self, path: &[usize]) -> Option<Bookmark> {
        let (last, parent) = path.split_last()?;
        let items = self.items_of_mut(parent)?;
        if *last < items.len() { Some(items.remove(*last)) } else { None }
    }

    /// The file and folder paths of the list, at every level.
    fn paths(&self) -> HashSet<VaultPath> {
        fn walk(items: &[Bookmark], paths: &mut HashSet<VaultPath>) {
            for item in items {
                if let Some(path) = item.kind.path() {
                    paths.insert(path.clone());
                }
                walk(&item.items, paths);
            }
        }
        let mut paths = HashSet::new();
        walk(&self.items, &mut paths);
        paths
    }

    /// Whether `kind` is bookmarked, at any level.
    fn holds(items: &[Bookmark], kind: &Kind) -> bool {
        items.iter().any(|item| item.kind == *kind || Self::holds(&item.items, kind))
    }

    /// Takes every bookmark of `kind` away, at any level.
    fn remove_kind(items: &mut Vec<Bookmark>, kind: &Kind) -> bool {
        let before = items.len();
        items.retain(|item| item.kind != *kind);
        let mut removed = items.len() != before;
        for item in items.iter_mut() {
            removed |= Self::remove_kind(&mut item.items, kind);
        }
        removed
    }

    /// The bookmarks at or below `from` are at or below `to` now.
    fn follow(items: &mut [Bookmark], from: &VaultPath, to: &VaultPath) -> bool {
        let mut moved = false;
        for item in items.iter_mut() {
            match &mut item.kind {
                Kind::File(path, _) | Kind::Folder(path) => {
                    if let Some(now) = relocated(path, from, to) {
                        *path = now;
                        moved = true;
                    }
                }
                Kind::Search(_) | Kind::Web(_) | Kind::Graph | Kind::Group { .. } => {}
            }
            moved |= Self::follow(&mut item.items, from, to);
        }
        moved
    }

    /// The bookmarks at or below `path` are gone with it.
    fn forget(items: &mut Vec<Bookmark>, path: &VaultPath) -> bool {
        let before = items.len();
        items.retain(|item| item.kind.path().is_none_or(|bookmarked| relocated(bookmarked, path, path).is_none()));
        let mut gone = items.len() != before;
        for item in items.iter_mut() {
            gone |= Self::forget(&mut item.items, path);
        }
        gone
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
    AddWithTitle,
    AddOpenFiles,
    /// The list changed: it is to be written.
    Changed,
}

/// A row of the panel: a bookmark of the list, or one inside a group.
struct Row {
    /// Where the bookmark sits: the items it is in, then its own index in them.
    path: Vec<usize>,
    kind: Kind,
    name: SharedString,
    gone: bool,
    /// How many groups hold the row.
    depth: usize,
    /// A group: it holds rows, and a click opens or closes it.
    group: bool,
    open: bool,
}

/// Where a bookmark would land if it were let go there.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    Before(Vec<usize>),
    After(Vec<usize>),
    /// At the end of the group named by the path.
    Into(Vec<usize>),
}

impl Place {
    fn path(&self) -> &[usize] {
        match self {
            Self::Before(path) | Self::After(path) | Self::Into(path) => path,
        }
    }

    /// The list the bookmark goes into, and the place in it; `None` for the end of the list.
    fn position(&self) -> (&[usize], Option<usize>) {
        match self {
            Self::Before(path) | Self::After(path) => match path.split_last() {
                Some((last, parent)) => (parent, Some(*last + usize::from(matches!(self, Self::After(_))))),
                None => (&[], None),
            },
            Self::Into(path) => (path, None),
        }
    }
}

/// The part of a row the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Band {
    Before,
    /// A group's middle: into the group.
    Middle,
    After,
}

/// A press on a row that may become a drag.
struct Drag {
    /// The bookmark that is dragged.
    from: Vec<usize>,
    start: Point<Pixels>,
    moved: bool,
    over: Option<Place>,
}

pub(super) struct BookmarksPanel {
    list: List,
    file: Option<PathBuf>,
    /// The text of the file as it was read or written last: another one came from outside, by Git or a sync service.
    known: Option<String>,
    /// The files and folders of the list that the vault does not have.
    missing: HashSet<VaultPath>,
    rows: Rc<Vec<Row>>,
    scroll: UniformListScrollHandle,
    pub(super) focus: FocusHandle,
    /// Where the panel was last drawn, in window coordinates.
    area: Rc<RefCell<Bounds<Pixels>>>,
    /// The bookmark whose menu is open, and where the menu sits.
    menu: Option<(Vec<usize>, Point<Pixels>)>,
    /// The bookmark whose name is a field.
    rename: Option<(Vec<usize>, Entity<Editor>)>,
    /// An unsaved bookmark. Escape discards it without touching the file.
    draft: Option<(Kind, Entity<Editor>)>,
    /// The bookmark the pointer holds.
    drag: Option<Drag>,
}

impl EventEmitter<BookmarksEvent> for BookmarksPanel {}

impl BookmarksPanel {
    pub(super) fn covers_content(&self) -> bool {
        self.menu.is_some() || self.drag.is_some()
    }

    /// The bookmarks of `vault`; a file that cannot be read is no bookmarks and stays as it is until a write.
    fn new(vault: &Vault, cx: &mut Context<Self>) -> Self {
        let mut panel = Self {
            list: List::default(),
            file: file_path().map(|path| path.to_fs(vault.root())),
            known: None,
            missing: HashSet::new(),
            rows: Rc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            area: Rc::new(RefCell::new(Bounds::default())),
            menu: None,
            rename: None,
            draft: None,
            drag: None,
        };
        panel.read_file();
        panel.rebuild();
        panel
    }

    /// Takes the list from the file when somebody else changed it. A file that is no list, such as one with the
    /// marks of a merge conflict, changes nothing here.
    fn read_file(&mut self) -> bool {
        let Some(text) = self.file.as_ref().and_then(|file| std::fs::read_to_string(file).ok()) else { return false };
        if self.known.as_ref() == Some(&text) {
            return false;
        }
        let Some(list) = List::parse(&text) else {
            // At the start there is no list that a write could lose.
            if self.known.is_none() && self.list.items.is_empty() {
                self.known = Some(text);
            }
            return false;
        };
        self.list = list;
        self.known = Some(text);
        self.menu = None;
        self.rename = None;
        self.drag = None;
        true
    }

    /// Reads the file again after a run of Git.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        if self.read_file() {
            self.rebuild();
            cx.notify();
        }
    }

    /// Reads the file before a change of the bookmark at `path`. False when another bookmark, or none, is there now:
    /// the panel shows the new list, and the change is not made.
    fn still_there(&mut self, path: &[usize], cx: &mut Context<Self>) -> bool {
        let before = self.list.item(path).map(|item| (item.kind.clone(), item.title.clone()));
        self.reload(cx);
        before.is_some() && before == self.list.item(path).map(|item| (item.kind.clone(), item.title.clone()))
    }

    fn rebuild(&mut self) {
        let mut rows = Vec::new();
        collect(&self.list.items, &self.missing, &mut Vec::new(), 0, &mut rows);
        self.rows = Rc::new(rows);
    }

    /// Looks which files and folders of the list the vault has. Asked when the entries change.
    pub(super) fn set_entries(&mut self, entries: &[Entry], cx: &mut Context<Self>) {
        let present: HashSet<&VaultPath> = entries.iter().map(|entry| &entry.path).collect();
        self.missing = self.list.paths().into_iter().filter(|path| !present.contains(path)).collect();
        self.rebuild();
        cx.notify();
    }

    /// The files and folders that are bookmarked.
    pub(super) fn paths(&self) -> HashSet<VaultPath> {
        self.list.paths()
    }

    pub(super) fn save(&mut self, vault: &Vault) -> Result<(VaultPath, String), String> {
        let disk = self.file.as_ref().and_then(|file| std::fs::read_to_string(file).ok());
        if disk.is_some() && disk != self.known {
            return Err("the file was changed outside of Olivine and is no list of bookmarks".to_owned());
        }
        let (path, text) = self.list.save(vault)?;
        self.known = Some(text.clone());
        Ok((path, text))
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.rebuild();
        cx.emit(BookmarksEvent::Changed);
        cx.notify();
    }

    /// Bookmarks `kind`, unless it is bookmarked already.
    pub(super) fn add(&mut self, kind: Kind, cx: &mut Context<Self>) -> bool {
        self.add_items([Bookmark::new(kind)], cx)
    }

    fn add_items(&mut self, items: impl IntoIterator<Item = Bookmark>, cx: &mut Context<Self>) -> bool {
        self.reload(cx);
        let before = self.list.items.len();
        for item in items {
            if !List::holds(&self.list.items, &item.kind) {
                self.list.items.push(item);
            }
        }
        if self.list.items.len() == before {
            return false;
        }
        self.changed(cx);
        true
    }

    fn begin_add(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(kind.name(), "Bookmark title", cx);
            editor.select_all(cx);
            editor
        });
        self.rename = None;
        self.menu = None;
        window.focus(&editor.focus_handle(cx));
        window.prevent_default();
        self.draft = Some((kind, editor));
        cx.notify();
    }

    /// "Bookmark" and "Remove bookmark" of the file tree.
    pub(super) fn toggle(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if self.add(kind.clone(), cx) {
            return;
        }
        if List::remove_kind(&mut self.list.items, &kind) {
            self.changed(cx);
        }
    }

    /// The bookmarks at or below `from` are at or below `to` now.
    pub(super) fn follow(&mut self, from: &VaultPath, to: &VaultPath, cx: &mut Context<Self>) {
        self.reload(cx);
        if List::follow(&mut self.list.items, from, to) {
            self.changed(cx);
        }
    }

    /// The bookmarks at or below `path` are gone with it.
    pub(super) fn forget(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        self.reload(cx);
        if List::forget(&mut self.list.items, path) {
            self.changed(cx);
        }
    }

    /// A new, empty group at the end of the list, its name in a field.
    fn add_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload(cx);
        let mut group = Bookmark::new(Kind::Group { collapsed: false });
        group.title = Some("New group".to_owned());
        self.list.items.push(group);
        self.changed(cx);
        if let Some(path) = self.rows.last().map(|row| row.path.clone()) {
            self.begin_rename(&path, window, cx);
        }
    }

    fn clicked(&mut self, index: usize, cx: &mut Context<Self>) {
        // The release that ends a drag would otherwise also click the row.
        if self.drag.as_ref().is_some_and(|drag| drag.moved) {
            return;
        }
        let Some(row) = self.rows.get(index) else { return };
        let path = row.path.clone();
        if row.group {
            return self.toggle_group(&path, cx);
        }
        match row.kind.path().filter(|_| row.gone) {
            Some(path) => cx.emit(BookmarksEvent::Gone(path.clone())),
            None => cx.emit(BookmarksEvent::Open(row.kind.clone())),
        }
    }

    fn toggle_group(&mut self, path: &[usize], cx: &mut Context<Self>) {
        if !self.still_there(path, cx) {
            return;
        }
        let Some(item) = self.list.item_mut(path) else { return };
        let Kind::Group { collapsed } = &mut item.kind else { return };
        *collapsed = !*collapsed;
        self.changed(cx);
    }

    fn open_menu(&mut self, path: Vec<usize>, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.rename = None;
        self.menu = Some((path, menu_at(position, *self.area.borrow(), MENU.len())));
        window.focus(&self.focus);
        cx.notify();
    }

    fn choose(&mut self, path: &[usize], item: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        match item {
            0 => self.begin_rename(path, window, cx),
            1 => self.shift(path, -1, cx),
            2 => self.shift(path, 1, cx),
            _ => self.remove(path, cx),
        }
        cx.notify();
    }

    fn shift(&mut self, path: &[usize], by: isize, cx: &mut Context<Self>) {
        if !self.still_there(path, cx) {
            return;
        }
        let Some((last, parent)) = path.split_last() else { return };
        let Some(items) = self.list.items_of_mut(parent) else { return };
        let Some(other) = last.checked_add_signed(by).filter(|other| *other < items.len()) else { return };
        items.swap(*last, other);
        self.changed(cx);
    }

    fn remove(&mut self, path: &[usize], cx: &mut Context<Self>) {
        if self.still_there(path, cx) && self.list.take(path).is_some() {
            self.changed(cx);
        }
    }

    fn begin_rename(&mut self, path: &[usize], window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.rows.iter().position(|row| row.path == path) else { return };
        let Some(row) = self.rows.get(index) else { return };
        let name = row.name.to_string();
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(name, "Title", cx);
            editor.select_all(cx);
            editor
        });
        window.focus(&editor.read(cx).focus_handle(cx));
        window.prevent_default();
        self.rename = Some((path.to_vec(), editor));
        self.scroll.scroll_to_item(index, gpui::ScrollStrategy::Center);
        cx.notify();
    }

    /// Ends the rename: the text is the title, an empty text takes the title away.
    fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, editor)) = self.rename.take() else { return };
        window.focus(&self.focus);
        let title = editor.read(cx).text().trim().to_owned();
        if !self.still_there(&path, cx) {
            return;
        }
        let Some(item) = self.list.item_mut(&path) else { return };
        // A group without a title would be written as an item this version does not know.
        item.title =
            Some(title).filter(|title| !title.is_empty()).or_else(|| item.kind.group().then(|| "Group".to_owned()));
        self.changed(cx);
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" if self.draft.is_some() => {
                let Some((kind, editor)) = self.draft.take() else { return };
                let mut item = Bookmark::new(kind);
                let title = editor.read(cx).text().trim();
                if !title.is_empty() && title != item.kind.name() {
                    item.title = Some(title.to_owned());
                }
                window.focus(&self.focus);
                self.add_items([item], cx);
                cx.notify();
                cx.stop_propagation();
            }
            "escape" if self.draft.take().is_some() => {
                window.focus(&self.focus);
                cx.notify();
                cx.stop_propagation();
            }
            "enter" if self.rename.is_some() => {
                self.commit_rename(window, cx);
                cx.stop_propagation();
            }
            "escape" if self.rename.is_some() || self.menu.is_some() || self.drag.is_some() => {
                if self.rename.take().is_some() {
                    window.focus(&self.focus);
                }
                self.menu = None;
                self.drag = None;
                cx.notify();
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    /// A left press that the rename field did not take ends the rename.
    fn pressed(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.draft.take().is_some() || self.rename.take().is_some() {
            cx.notify();
        }
    }

    fn close_menu(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// A left press on a row: a click while the pointer stays put, a drag of that bookmark once it
    /// moves.
    fn pressed_row(&mut self, path: Vec<usize>, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.drag = Some(Drag { from: path, start: event.position, moved: false, over: None });
        cx.notify();
    }

    /// A move of the pointer with the button down, on the `band` of the row `row`.
    fn dragged(&mut self, band: Band, row: &[usize], event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else { return };
        if !drag.moved && (event.position - drag.start).magnitude() > DRAG_THRESHOLD {
            drag.moved = true;
        }
        if !drag.moved {
            return;
        }
        let from = drag.from.clone();
        let place = self.place(&from, band, row);
        if let Some(drag) = self.drag.as_mut()
            && drag.over != place
        {
            drag.over = place;
            cx.notify();
        }
        // The row would take the move for its own band.
        cx.stop_propagation();
    }

    /// Where the bookmark held from `from` lands on the `band` of the row `row`, if it may land
    /// there at all.
    fn place(&self, from: &[usize], band: Band, row: &[usize]) -> Option<Place> {
        let place = match band {
            Band::Before => Place::Before(row.to_vec()),
            Band::After => Place::After(row.to_vec()),
            Band::Middle if self.rows.iter().any(|other| other.path == row && other.group) => Place::Into(row.to_vec()),
            Band::Middle => return None,
        };
        // A group goes neither into itself nor into a group inside it.
        if place.path().starts_with(from) {
            return None;
        }
        let (parent, index) = place.position();
        let (last, own) = from.split_last()?;
        // Letting a bookmark go where it already is does nothing.
        if parent == own && index.is_none_or(|index| index == *last || index == last + 1) {
            return None;
        }
        Some(place)
    }

    /// The release inside the panel: a dragged bookmark lands where the pointer is.
    fn released(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        cx.notify();
        if !drag.moved {
            return;
        }
        let Some(place) = drag.over else { return };
        let known = self.known.clone();
        // The place is counted in the list the user saw.
        if self.still_there(&drag.from, cx) && self.known == known && self.moved(&drag.from, &place) {
            self.changed(cx);
        }
    }

    /// The release outside the panel: nothing moves.
    fn released_outside(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// Moves the bookmark at `from` to `place`; false when it cannot.
    fn moved(&mut self, from: &[usize], place: &Place) -> bool {
        let Some((last, source_parent)) = from.split_last() else { return false };
        let (parent, index) = place.position();
        if parent.starts_with(from) || self.list.items_of(parent).is_none() {
            return false;
        }
        let index = index.map(|index| index - usize::from(parent == source_parent && *last < index));
        let mut parent = parent.to_vec();
        if parent.starts_with(source_parent)
            && let Some(sibling) = parent.get_mut(source_parent.len())
            && *sibling > *last
        {
            *sibling -= 1;
        }
        let Some(item) = self.list.take(from) else { return false };
        let Some(items) = self.list.items_of_mut(&parent) else { return false };
        let index = index.unwrap_or(items.len()).min(items.len());
        items.insert(index, item);
        true
    }

    fn menu_element(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (path, at) = self.menu.as_ref()?;
        let path = path.clone();
        let at = *at;
        let theme = theme(cx).clone();
        let items = MENU.iter().enumerate().map(|(item, label)| {
            let path = path.clone();
            menu_item(format!("bookmark-menu-{item}"), *label, theme.text, &theme)
                .on_click(cx.listener(move |this, _, window, cx| this.choose(&path, item, window, cx)))
        });
        Some(
            named(menu_surface(&theme).absolute().left(at.x).top(at.y), "bookmark-menu")
                .on_mouse_down_out(cx.listener(Self::close_menu))
                .children(items),
        )
    }
}

/// The rows of `items` at `depth`, the groups among them opened or closed.
fn collect(items: &[Bookmark], missing: &HashSet<VaultPath>, path: &mut Vec<usize>, depth: usize, rows: &mut Vec<Row>) {
    for (index, item) in items.iter().enumerate() {
        path.push(index);
        let group = item.kind.group();
        let name = item.title.clone().unwrap_or_else(|| item.kind.name());
        rows.push(Row {
            path: path.clone(),
            kind: item.kind.clone(),
            name: name.into(),
            gone: item.kind.path().is_some_and(|path| missing.contains(path)),
            depth,
            group,
            open: !item.kind.collapsed(),
        });
        if !item.kind.collapsed() {
            collect(&item.items, missing, path, depth + usize::from(group), rows);
        }
        path.pop();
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
        let rename = self.rename.as_ref().map(|(path, editor)| (path.clone(), editor.clone()));
        let over = self.drag.as_ref().filter(|drag| drag.moved).and_then(|drag| drag.over.clone());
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
                .relative()
                .flex_1()
                .overflow_hidden()
                .px(px(PADDING))
                .child(
                    uniform_list("bookmark-rows", count, move |range: Range<usize>, _, _| {
                        rows_in_range(&rows, range, rename.clone(), over.clone(), &panel, &row_theme)
                    })
                    .track_scroll(scroll)
                    .h_full(),
                )
                .child(olivin_ui::scrollbar("bookmarks-bar", gpui::Axis::Vertical, &self.scroll))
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
            .on_mouse_up(MouseButton::Left, cx.listener(Self::released))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::released_outside))
            .child(
                canvas(move |bounds, _, _| *area.borrow_mut() = bounds, |_, _, _, _: &mut App| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .gap(px(BUTTON_GAP))
                    .h(px(TOOLBAR_HEIGHT))
                    .when_some(self.draft.as_ref(), |bar, (_, editor)| {
                        bar.child(
                            named(
                                div()
                                    .flex_1()
                                    .mx(px(PADDING))
                                    .h(px(ROW_HEIGHT))
                                    .rounded(RADIUS_S)
                                    .border_1()
                                    .border_color(theme.accent)
                                    .bg(theme.background),
                                "bookmark-title",
                            )
                            .child(editor.clone())
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                        )
                    })
                    .when(self.draft.is_none(), |bar| {
                        bar.child(
                            icon_button("bookmarks-add", IconName::Add, cx)
                                .debug_selector(|| "bookmarks-add".to_owned())
                                .tooltip(tooltip("Bookmark the active tab"))
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(BookmarksEvent::AddActive))),
                        )
                        .child(
                            icon_button("bookmarks-with-title", IconName::Edit, cx)
                                .debug_selector(|| "bookmarks-with-title".to_owned())
                                .tooltip(tooltip("Bookmark the active tab with a title"))
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(BookmarksEvent::AddWithTitle))),
                        )
                        .child(
                            icon_button("bookmarks-open-files", IconName::Files, cx)
                                .debug_selector(|| "bookmarks-open-files".to_owned())
                                .tooltip(tooltip("Bookmark all open files"))
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(BookmarksEvent::AddOpenFiles))),
                        )
                        .child(
                            icon_button("bookmarks-add-group", IconName::NewFolder, cx)
                                .debug_selector(|| "bookmarks-add-group".to_owned())
                                .tooltip(tooltip("New bookmark group"))
                                .on_click(cx.listener(|this, _, window, cx| this.add_group(window, cx))),
                        )
                    }),
            )
            .child(body)
            .children(menu)
    }
}

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<Row>>,
    range: Range<usize>,
    rename: Option<(Vec<usize>, Entity<Editor>)>,
    over: Option<Place>,
    panel: &WeakEntity<BookmarksPanel>,
    theme: &Theme,
) -> Vec<Stateful<Div>> {
    let (muted, faint, hover, accent, background) =
        (theme.text_muted, theme.text_faint, theme.surface_hover, theme.accent, theme.background);
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let path = row.path.clone();
            let field = rename.as_ref().filter(|(renaming, _)| *renaming == row.path).map(|(_, editor)| editor.clone());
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
            // A group shows its chevron, a bookmark the icon of what it points at.
            let marker = if row.group {
                icon(if row.open { IconName::ChevronDown } else { IconName::ChevronRight })
                    .size(px(14.))
                    .flex_none()
                    .text_color(faint)
            } else {
                icon(row.kind.icon()).size(px(14.)).flex_none().text_color(faint)
            };
            let indent = div().flex_none().w(px(row.depth as f32 * INDENT));
            // The line that says where a dragged bookmark lands.
            let line = match &over {
                Some(Place::Before(target)) if *target == row.path => Some(0.),
                Some(Place::After(target)) if *target == row.path => Some(ROW_HEIGHT - DROP_LINE),
                _ => None,
            };
            let into = matches!(&over, Some(Place::Into(target)) if *target == row.path);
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
            .when(into, |row| row.bg(hover))
            .child(indent)
            .child(marker)
            .child(name)
            .when(!editing, |element| {
                let press_path = path.clone();
                element
                    .on_click(move |_, _, cx| {
                        click.update(cx, |this, cx| this.clicked(index, cx)).ok();
                    })
                    .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                        press.update(cx, |this, cx| this.pressed_row(press_path.clone(), event, cx)).ok();
                    })
            });
            let mut element = element.on_mouse_move({
                let panel = panel.clone();
                let path = path.clone();
                move |event: &MouseMoveEvent, _, cx| {
                    panel.update(cx, |this, cx| this.dragged(Band::Middle, &path, event, cx)).ok();
                }
            });
            // The top and the bottom of the row say before and after it, the middle of a group row
            // says into the group.
            let band = if row.group { GROUP_BAND } else { ROW_HEIGHT / 2. };
            for (part, top) in [(Band::Before, 0.), (Band::After, ROW_HEIGHT - band)] {
                let panel = panel.clone();
                let path = path.clone();
                element = element.child(div().absolute().left_0().right_0().top(px(top)).h(px(band)).on_mouse_move(
                    move |event: &MouseMoveEvent, _, cx| {
                        panel.update(cx, |this, cx| this.dragged(part, &path, event, cx)).ok();
                        cx.stop_propagation();
                    },
                ));
            }
            let element = element.when_some(line, |row, top| {
                row.child(div().absolute().left_0().right_0().top(px(top)).h(px(DROP_LINE)).bg(accent))
            });
            let menu_panel = panel.clone();
            Some(element.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                menu_panel.update(cx, |this, cx| this.open_menu(path.clone(), event.position, window, cx)).ok();
            }))
        })
        .collect()
}

/// The panel of the vault `session` has open, with its list read from the file.
pub(super) fn panel(vault: &Vault, window: &mut Window, cx: &mut Context<Workspace>) -> Entity<BookmarksPanel> {
    let panel = cx.new(|cx| BookmarksPanel::new(vault, cx));
    cx.subscribe_in(&panel, window, |this, _, event: &BookmarksEvent, window, cx| {
        this.bookmarks_event(event, window, cx);
    })
    .detach();
    panel
}

impl Workspace {
    fn bookmarks_event(&mut self, event: &BookmarksEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            BookmarksEvent::Open(Kind::File(path, Some(part))) => {
                let link = Link {
                    kind: LinkKind::Wiki,
                    target: String::new(),
                    heading: Some(part.trim_start_matches('#').to_owned()),
                    alias: None,
                    embed: false,
                    range: 0..0,
                };
                self.open_at_part(path, &link, false, window, cx);
            }
            BookmarksEvent::Open(Kind::File(path, None)) => self.open_path(path, window, cx),
            BookmarksEvent::Open(Kind::Folder(path)) => {
                self.show_files(window, cx);
                self.sidebar.update(cx, |sidebar, cx| sidebar.reveal(path, cx));
            }
            BookmarksEvent::Open(Kind::Search(query)) => {
                self.show_panel(PanelKind::Search, window, cx);
                if let Some(search) = self.search.clone() {
                    search.update(cx, |search, cx| search.set_query(query.clone(), cx));
                }
            }
            BookmarksEvent::Open(Kind::Web(url)) => self.show_web(url, window, cx),
            BookmarksEvent::Open(Kind::Graph) => {
                self.graph_mode = GraphMode::Vault;
                self.open_graph(window, cx);
                self.refresh(cx);
            }
            BookmarksEvent::Open(Kind::Group { .. }) => {}
            BookmarksEvent::Gone(path) => {
                self.report(format!("{} is not in the vault any more", path.file_name()), cx);
            }
            BookmarksEvent::AddActive => self.bookmark_active(cx),
            BookmarksEvent::AddWithTitle => match self.active_bookmark() {
                Ok(kind) => self.bookmarks.update(cx, |panel, cx| panel.begin_add(kind, window, cx)),
                Err(error) => self.report(error, cx),
            },
            BookmarksEvent::AddOpenFiles => {
                let files = self.tabs.iter().filter_map(|tab| tab.target.path().cloned()).collect::<Vec<_>>();
                self.bookmark_files(files, cx);
            }
            BookmarksEvent::Changed => {
                let vault = self.session.vault();
                match self.bookmarks.update(cx, |panel, _| panel.save(vault)) {
                    Ok((path, text)) => self.wrote_file(&path, &text, cx),
                    Err(error) => self.report(format!("cannot save the bookmarks: {error}"), cx),
                }
                self.sync_bookmarks(cx);
            }
        }
    }

    /// Takes the place of the file tree (and of the search panel) and gets the keys.
    pub(super) fn show_bookmarks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(PanelKind::Bookmarks, window, cx);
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

    pub(super) fn bookmark_files(&mut self, paths: impl IntoIterator<Item = VaultPath>, cx: &mut Context<Self>) {
        let files = paths.into_iter().map(|path| Bookmark::new(Kind::File(path, None)));
        if !self.bookmarks.update(cx, |panel, cx| panel.add_items(files, cx)) {
            self.report("No new files to bookmark", cx);
        }
    }

    fn active_bookmark(&self) -> Result<Kind, &'static str> {
        match self.active.and_then(|index| self.tabs.get(index)).map(|tab| &tab.target) {
            Some(Target::File(path)) => Ok(Kind::File(path.clone(), None)),
            Some(Target::Web(url)) => Kind::web(url).ok_or("Open a web page to bookmark it"),
            Some(Target::Graph) => match self.graph_mode {
                GraphMode::Vault => Ok(Kind::Graph),
                GraphMode::Note => Err("The graph of a note cannot be bookmarked"),
            },
            _ => Err("Only a file, web page or vault graph can be bookmarked"),
        }
    }

    pub(super) fn bookmark_active(&mut self, cx: &mut Context<Self>) {
        match self.active_bookmark() {
            Ok(kind) => self.bookmark(kind, cx),
            Err(error) => self.report(error, cx),
        }
    }

    /// "Bookmark heading under cursor": the name of the part of the heading the caret is in.
    pub(super) fn bookmark_heading(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.active_note() else {
            return self.report("No heading here", cx);
        };
        let heading = self.open_editor(&path).and_then(|view| {
            let editor = view.read(cx);
            composer::heading_at(editor.text(), editor.cursor()).map(|(heading, _)| heading)
        });
        let Some(heading) = heading else {
            return self.report("No heading here", cx);
        };
        self.bookmark(Kind::File(path, Some(format!("#{heading}"))), cx);
    }

    /// "Bookmark block under cursor": the block the caret is in, named as "Copy link to block" does.
    pub(super) fn bookmark_block(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.active_note() else {
            return self.report("There is no block at the caret", cx);
        };
        let Some(view) = self.open_editor(&path).cloned() else {
            return self.report("There is no block at the caret", cx);
        };
        let editor = view.read(cx);
        let text = editor.text();
        let blocks = blocks(text);
        // At EOF the caret is still on the last line unless that line is blank.
        let offset = if editor.cursor() == text.len() && !text.ends_with('\n') {
            text.len().saturating_sub(1)
        } else {
            editor.cursor()
        };
        let Some(block) = block_at(&blocks, offset).and_then(|index| blocks.get(index)) else {
            return self.report("There is no block at the caret", cx);
        };
        let anchor = if matches!(block.kind, BlockKind::Heading(_)) {
            let Some(heading) = parse(text).headings.into_iter().find(|heading| heading.offset == block.own.start)
            else {
                return self.report("This heading cannot be bookmarked", cx);
            };
            heading.text
        } else if let Some(id) = &block.id {
            format!("^{id}")
        } else {
            let id = fresh_id(&blocks);
            let edit = id_edit(text, block, &id);
            if edit.text.is_empty() || !view.update(cx, |view, cx| view.edit(&edit, cx)) {
                return self.report("This block cannot carry an id", cx);
            }
            format!("^{id}")
        };
        self.bookmark(Kind::File(path, Some(format!("#{anchor}"))), cx);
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
        let kind = if is_dir { Kind::Folder(path.clone()) } else { Kind::File(path.clone(), None) };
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

    /// The visible rows as their name and how many groups hold them.
    pub(crate) fn bookmark_rows_for_test(&self, cx: &App) -> Vec<(String, usize)> {
        self.bookmarks.read(cx).rows.iter().map(|row| (row.name.to_string(), row.depth)).collect()
    }

    pub(crate) fn bookmarks_shown_for_test(&self) -> bool {
        self.panel_shown(PanelKind::Bookmarks)
    }
}
