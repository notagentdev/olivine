//! Vault name, buttons and the file tree. Contract: `docs/contracts.md`.

use std::{cell::RefCell, collections::HashSet, ops::Range, path::Path, rc::Rc, time::Duration};

use gpui::{
    App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, ScrollStrategy, SharedString, Stateful,
    UniformListScrollHandle, WeakEntity, Window, canvas, deferred, div, point, prelude::*, px, relative, uniform_list,
};
use olivin_core::{FileKind, VaultPath};
use olivin_editor::Editor;
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon, icon_button, theme, tooltip};
use olivin_vault::Entry;

use crate::keys;
use crate::named;
use crate::tree::{Row as TreeRow, Tree, inside};
use crate::tree_sort::{SortState, TreeSort, read_times};
use crate::workspace::note_menu::{MENU_ITEM_HEIGHT, MENU_PADDING, MENU_WIDTH, menu_item, menu_surface};

const ROW_HEIGHT: f32 = 26.0;
/// The width one level of depth takes, and one guide line is drawn at.
const INDENT: f32 = 16.0;
/// What the rows and the two groups of the sidebar keep free at both edges.
const PADDING: f32 = 8.0;
const TOOLBAR_HEIGHT: f32 = 40.0;
const FOOT_HEIGHT: f32 = 40.0;
/// The gap between two icon buttons of the toolbar.
const BUTTON_GAP: f32 = 4.0;
/// A folder's chevron.
const CHEVRON: f32 = 14.0;
/// The text of a file's extension badge.
const BADGE_TEXT: f32 = 10.0;
/// How far the pointer moves with the button down before a press is a drag.
const DRAG_THRESHOLD: f64 = 4.0;
/// How far right of and below the pointer the dragged name sits.
const CHIP_GAP: f32 = 12.0;
const CHIP_PADDING_X: f32 = 8.0;
const CHIP_PADDING_Y: f32 = 2.0;
/// How long the pointer rests on a closed folder before it opens.
const OPEN_DELAY: u64 = 600;
/// How near an edge of the tree the pointer scrolls it, and how far per move.
const EDGE_SCROLL: f32 = 24.0;
const EDGE_STEP: f32 = 8.0;

/// What the sidebar tells the rest of the app.
#[derive(Clone, Debug)]
pub enum SidebarEvent {
    /// A file row was clicked.
    Open(VaultPath),
    DropFile(VaultPath, Point<Pixels>),
    BookmarkFiles(Vec<VaultPath>),
    OpenRight(VaultPath),
    NewNote,
    NewCanvas,
    OpenGraph,
    SetSort(TreeSort),
    CloseVault,
    /// The user renamed a row to `name`, without the extension.
    Rename {
        from: VaultPath,
        name: String,
    },
    Delete(VaultPath),
    MergeNote(VaultPath),
    /// A note was asked for in this folder, `None` for the vault root.
    NewNoteIn(Option<VaultPath>),
    /// A folder was asked for in this folder, `None` for the vault root.
    NewFolderIn(Option<VaultPath>),
    AddToBoard(VaultPath),
    /// A row was dragged into a folder, `None` for the vault root.
    Move {
        from: VaultPath,
        into: Option<VaultPath>,
    },
    /// "Bookmark" or "Remove bookmark" was chosen for a row.
    ToggleBookmark {
        path: VaultPath,
        is_dir: bool,
    },
    /// A file was asked for in a tab of its own.
    OpenNewTab(VaultPath),
    /// A file was requested in a separate window.
    OpenInWindow(VaultPath),
    /// A copy of a file was asked for.
    Duplicate(VaultPath),
    /// A row was asked to be moved into another folder.
    MoveTo(VaultPath),
    /// A whiteboard was asked for in this folder, `None` for the vault root.
    NewCanvasIn(Option<VaultPath>),
    NewBaseIn(VaultPath),
    /// "New board" in the menu of a folder (`kanban_hooks.rs`).
    NewBoardIn(VaultPath),
    CopyPath(VaultPath),
    CopyUrl(VaultPath),
    DuplicateFolder(VaultPath),
    OpenDefaultApp(VaultPath),
    ShowInSystem(VaultPath),
}

/// One row on screen, owned so it can outlive the entries it was made from.
#[derive(Clone, Debug)]
struct RowInfo {
    path: VaultPath,
    name: SharedString,
    depth: usize,
    is_dir: bool,
    expanded: bool,
    /// The extension of a file that is not a note, in capitals.
    badge: Option<SharedString>,
}

impl RowInfo {
    fn new(row: &TreeRow<'_>) -> Self {
        Self {
            path: row.path.clone(),
            name: row.name.to_string().into(),
            depth: row.depth,
            is_dir: row.is_dir,
            expanded: row.expanded,
            badge: extension_badge(row.path, row.is_dir),
        }
    }
}

/// One entry of an open context menu, with what choosing it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MenuAction {
    OpenSelection,
    BookmarkSelection,
    OpenNewTab(VaultPath),
    OpenRight(VaultPath),
    Rename(VaultPath),
    OpenWindow(VaultPath),
    Delete(VaultPath),
    MergeNote(VaultPath),
    AddToBoard(VaultPath),
    Duplicate(VaultPath),
    /// Whether the row is a folder decides the label.
    MoveTo {
        path: VaultPath,
        is_dir: bool,
    },
    CopyPath(VaultPath),
    CopyUrl(VaultPath),
    DuplicateFolder(VaultPath),
    OpenDefaultApp(VaultPath),
    ShowInSystem(VaultPath),
    NewNote(Option<VaultPath>),
    NewFolder(Option<VaultPath>),
    NewCanvas(Option<VaultPath>),
    NewBase(VaultPath),
    NewBoard(VaultPath),
    /// Whether the row is bookmarked already decides the label.
    Bookmark {
        path: VaultPath,
        is_dir: bool,
        bookmarked: bool,
    },
}

impl MenuAction {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::OpenSelection => "Open selected files",
            Self::BookmarkSelection => "Bookmark selected files",
            Self::OpenNewTab(_) => "Open in new tab",
            Self::OpenWindow(_) => "Open in new window",
            Self::OpenRight(_) => "Open to the right",
            Self::Rename(_) => "Rename",
            Self::Delete(_) => "Delete",
            Self::MergeNote(_) => "Merge entire file with…",
            Self::AddToBoard(_) => "Add to whiteboard",
            Self::Duplicate(_) => "Make a copy",
            Self::MoveTo { is_dir: true, .. } => "Move folder to…",
            Self::MoveTo { is_dir: false, .. } => "Move file to…",
            Self::CopyPath(_) => "Copy path",
            Self::CopyUrl(_) => "Copy path as URL",
            Self::DuplicateFolder(_) => "Make a copy",
            Self::OpenDefaultApp(_) => "Open in default app",
            Self::ShowInSystem(_) => "Show in system explorer",
            Self::NewNote(Some(_)) => "New note here",
            Self::NewNote(None) => "New note",
            Self::NewFolder(Some(_)) => "New folder here",
            Self::NewFolder(None) => "New folder",
            Self::NewCanvas(Some(_)) => "New whiteboard here",
            Self::NewCanvas(None) => "New whiteboard",
            Self::NewBase(_) => "New base",
            Self::NewBoard(_) => "New board",
            Self::Bookmark { bookmarked: false, .. } => "Bookmark",
            Self::Bookmark { bookmarked: true, .. } => "Remove bookmark",
        }
    }
}

/// An open context menu: the row it belongs to (`None`: the empty space below
/// the rows) and where it sits in the sidebar.
#[derive(Clone, Debug)]
struct Menu {
    target: Option<(VaultPath, bool)>,
    at: Point<Pixels>,
    previous_focus: Option<FocusHandle>,
}

/// An open rename: the row whose name a field replaced.
struct Rename {
    path: VaultPath,
    is_dir: bool,
    editor: Entity<Editor>,
}

/// What the pointer is over during a drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Over {
    Row(usize),
    /// The space below the rows: the vault root.
    Empty,
}

/// A press on a row that may become a drag.
struct Drag {
    path: VaultPath,
    name: SharedString,
    is_dir: bool,
    start: Point<Pixels>,
    pointer: Point<Pixels>,
    moved: bool,
    over: Option<Over>,
    /// The closed folder the pointer is waiting on, so the timer is set once.
    opening: Option<VaultPath>,
}

/// Where a dragged row may go.
struct Drop {
    /// The folder it goes into, `None` for the vault root.
    into: Option<VaultPath>,
    /// The rows the outline covers; `None` outlines the whole tree.
    cover: Option<Range<usize>>,
}

pub struct Sidebar {
    vault_name: SharedString,
    tree: Tree<'static>,
    all_file_types: bool,
    /// Which folders are open. The sidebar owns this state.
    expanded: HashSet<VaultPath>,
    /// The visible rows, built when the entries or the expanded set change and
    /// kept for every other redraw.
    rows: Rc<Vec<RowInfo>>,
    active: Option<VaultPath>,
    active_index: Option<usize>,
    /// Selection uses paths so sorting cannot change which files a menu acts on.
    selected: Rc<HashSet<VaultPath>>,
    anchor: Option<VaultPath>,
    scroll: UniformListScrollHandle,
    /// The sidebar's own focus, so `escape` reaches it with nothing else focused.
    focus_handle: FocusHandle,
    /// Where the sidebar was last drawn, in window coordinates.
    area: Rc<RefCell<Bounds<Pixels>>>,
    menu: Option<Menu>,
    sort_menu: bool,
    sort: SortState,
    #[cfg(test)]
    times_trace: crate::tree_sort::TimesTrace,
    #[cfg(test)]
    hold_sort_read: Option<async_channel::Receiver<()>>,
    rename: Option<Rename>,
    /// The press that may be a drag of a row, while it lasts.
    drag: Option<Drag>,
    /// Where the rows were last drawn, in window coordinates.
    list_area: Rc<RefCell<Bounds<Pixels>>>,
    /// Whether a whiteboard is open, which adds a file's "Add to whiteboard".
    board_open: bool,
    /// The files and folders that are bookmarked, which the menu's last item says.
    bookmarked: HashSet<VaultPath>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub(crate) fn covers_content(&self) -> bool {
        self.menu.is_some() || self.sort_menu || self.drag.is_some()
    }

    pub fn new(vault_name: String, entries: Vec<Entry>, cx: &mut Context<Self>) -> Self {
        let sort = SortState::default();
        let mut sidebar = Self {
            vault_name: vault_name.into(),
            tree: Tree::from_entries(entries, sort.applied, &sort.times),
            all_file_types: true,
            expanded: HashSet::new(),
            rows: Rc::new(Vec::new()),
            active: None,
            active_index: None,
            selected: Rc::default(),
            anchor: None,
            scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            area: Rc::new(RefCell::new(Bounds::default())),
            menu: None,
            sort_menu: false,
            sort,
            #[cfg(test)]
            times_trace: Default::default(),
            #[cfg(test)]
            hold_sort_read: None,
            rename: None,
            drag: None,
            list_area: Rc::new(RefCell::new(Bounds::default())),
            board_open: false,
            bookmarked: HashSet::new(),
        };
        sidebar.refresh();
        sidebar
    }

    pub(crate) fn vault_changed(
        &mut self,
        root: &Path,
        entries: Option<Vec<Entry>>,
        changed: &[VaultPath],
        cx: &mut Context<Self>,
    ) {
        let entries = entries.filter(|entries| entries.as_slice() != self.tree.entries());
        if self.sort.requested.by_time() {
            let mut paths = Vec::new();
            let current = entries.as_deref().unwrap_or_else(|| self.tree.entries());
            for path in changed {
                let file = current
                    .binary_search_by(|entry| entry.path.cmp(path))
                    .ok()
                    .and_then(|index| current.get(index))
                    .is_some_and(|entry| !entry.is_dir);
                if file {
                    paths.push(path.clone());
                } else {
                    self.sort.remove(path);
                }
            }
            paths.sort_unstable();
            paths.dedup();
            self.read_sort_times(root, paths, cx);
        }
        let resort = self.sort.publish();
        if let Some(entries) = entries {
            keep_existing(&mut self.expanded, &entries);
            self.tree = Tree::from_entries(entries, self.sort.applied, &self.sort.times);
        } else if resort {
            self.tree.resort(self.sort.applied, &self.sort.times);
        } else {
            return;
        }
        self.refresh();
        self.drop_hidden();
        cx.notify();
    }

    pub(crate) fn set_sort(&mut self, sort: TreeSort, root: &Path, cx: &mut Context<Self>) {
        if self.sort.requested == sort {
            return;
        }
        self.sort.cancel();
        self.sort.requested = sort;
        if sort.by_time() {
            let paths =
                self.tree.entries().iter().filter(|entry| !entry.is_dir).map(|entry| entry.path.clone()).collect();
            self.read_sort_times(root, paths, cx);
        } else {
            self.sort.times.clear();
        }
        if self.sort.publish() {
            self.tree.resort(self.sort.applied, &self.sort.times);
            self.refresh();
        }
        cx.notify();
    }

    pub(crate) fn cancel_sort_read(&mut self) {
        self.sort.cancel();
    }

    fn read_sort_times(&mut self, root: &Path, paths: Vec<VaultPath>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let revision = self.sort.request(&paths);
        let root = root.to_path_buf();
        #[cfg(test)]
        let trace = self.times_trace.clone();
        #[cfg(test)]
        let hold = self.hold_sort_read.take();
        cx.spawn(async move |sidebar, cx| {
            let times = cx
                .background_executor()
                .spawn(async move {
                    #[cfg(test)]
                    if let Some(hold) = hold {
                        let _ = hold.recv().await;
                    }
                    read_times(
                        root,
                        paths,
                        #[cfg(test)]
                        trace,
                    )
                })
                .await;
            let _ = sidebar.update(cx, |this, cx| {
                if this.sort.receive(revision, times) {
                    this.tree.resort(this.sort.applied, &this.sort.times);
                    this.refresh();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    #[cfg(test)]
    pub(crate) fn sort_for_test(&self) -> (&SortState, bool, crate::tree_sort::TimesTrace) {
        (&self.sort, self.sort_menu, self.times_trace.clone())
    }

    #[cfg(test)]
    pub(crate) fn hold_sort_read_for_test(&mut self) -> async_channel::Sender<()> {
        let (resume, hold) = async_channel::bounded(1);
        self.hold_sort_read = Some(hold);
        resume
    }

    /// Closes every folder, leaving only the entries of the vault's root level.
    fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.expanded.clear();
        self.refresh();
        self.drop_hidden();
        cx.notify();
    }

    /// Lets go of the menu and the rename field of rows that have no row now.
    fn drop_hidden(&mut self) {
        self.rename = self.rename.take().filter(|rename| row_index(&self.rows, &rename.path).is_some());
        self.menu = self.menu.take().filter(|menu| match &menu.target {
            Some((path, _)) => row_index(&self.rows, path).is_some(),
            None => true,
        });
    }

    /// Marks one row, opening its parent folders, and scrolls it into view.
    /// `None` clears the mark.
    pub fn set_active(&mut self, path: Option<VaultPath>, cx: &mut Context<Self>) {
        let expanded = self.expanded.len();
        if let Some(path) = &path {
            self.expanded.extend(folders_to_open(path));
        }
        self.active = path;
        if self.expanded.len() != expanded {
            self.refresh();
        } else {
            self.update_active_index();
        }
        if let Some(index) = self.active_index {
            self.scroll.scroll_to_item(index, ScrollStrategy::Center);
        }
        cx.notify();
    }

    /// Whether adding to a whiteboard is on offer, which the app turns on while
    /// a board is open.
    pub fn set_board_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.board_open = open;
        cx.notify();
    }

    /// The files and folders that are bookmarked.
    pub fn set_bookmarked(&mut self, bookmarked: HashSet<VaultPath>, cx: &mut Context<Self>) {
        self.bookmarked = bookmarked;
        cx.notify();
    }

    /// Opens the folder `path` and its parents and scrolls its row into view.
    pub fn reveal(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        self.expanded.extend(folders_to_open(path));
        self.expanded.insert(path.clone());
        self.refresh();
        if let Some(index) = row_index(&self.rows, path) {
            self.scroll.scroll_to_item(index, ScrollStrategy::Center);
        }
        cx.notify();
    }

    /// Turns the row of `path` into a field holding its name, all selected. A
    /// path without a row, or whose parents cannot be shown, does nothing.
    pub fn begin_rename(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        self.expanded.extend(folders_to_open(path));
        self.refresh();
        let Some(index) = row_index(&self.rows, path) else { return };
        let Some(row) = self.rows.get(index) else { return };
        let name = if row.is_dir { path.file_name() } else { path.stem() }.to_string();
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(name, "Name", cx);
            editor.select_all(cx);
            editor
        });
        window.focus(&editor.read(cx).focus_handle(cx));
        window.prevent_default();
        self.menu = None;
        self.rename = Some(Rename { path: path.clone(), is_dir: row.is_dir, editor });
        self.scroll.scroll_to_item(index, ScrollStrategy::Center);
        cx.notify();
    }

    pub(crate) fn set_all_file_types(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.all_file_types != show {
            self.all_file_types = show;
            self.refresh();
            self.drop_hidden();
            cx.notify();
        }
    }

    /// Rebuilds the visible rows. The only place that walks the tree.
    fn refresh(&mut self) {
        self.rows = Rc::new(
            self.tree
                .rows(&self.expanded)
                .iter()
                .filter(|row| self.all_file_types || row.is_dir || crate::workspace::file_view::opens_in_app(row.path))
                .map(RowInfo::new)
                .collect(),
        );
        if !self.selected.is_empty() {
            let visible = self.rows.iter().filter(|row| !row.is_dir).map(|row| &row.path).collect::<HashSet<_>>();
            Rc::make_mut(&mut self.selected).retain(|path| visible.contains(path));
        }
        self.anchor = self.anchor.take().filter(|path| row_index(&self.rows, path).is_some());
        self.update_active_index();
    }

    fn update_active_index(&mut self) {
        self.active_index = self.active.as_ref().and_then(|path| row_index(&self.rows, path));
    }

    fn select_file(&mut self, path: &VaultPath, modifiers: gpui::Modifiers) {
        let selection = Rc::make_mut(&mut self.selected);
        if modifiers.shift {
            let anchor = self.anchor.as_ref().or(self.active.as_ref());
            let start = anchor.and_then(|path| row_index(&self.rows, path));
            if let (Some(a), Some(b)) = (start, row_index(&self.rows, path)) {
                if !modifiers.secondary() {
                    selection.clear();
                }
                for row in self.rows.get(a.min(b)..=a.max(b)).into_iter().flatten().filter(|row| !row.is_dir) {
                    selection.insert(row.path.clone());
                }
                self.anchor = anchor.cloned();
                return;
            }
        }
        if selection.is_empty()
            && let Some(anchor) = &self.anchor
        {
            selection.insert(anchor.clone());
        }
        toggle(selection, path);
        self.anchor = (!selection.is_empty()).then(|| path.clone());
    }

    fn clicked(
        &mut self,
        path: &VaultPath,
        is_dir: bool,
        modifiers: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The release that ends a drag would otherwise also click the row.
        if self.drag.as_ref().is_some_and(|drag| drag.moved) {
            return;
        }
        if !is_dir && (modifiers.shift || modifiers.secondary()) {
            self.select_file(path, modifiers);
            window.focus(&self.focus_handle);
            cx.notify();
            return;
        }
        self.selected = Rc::default();
        self.anchor = (!is_dir).then(|| path.clone());
        cx.notify();
        if is_dir {
            toggle(&mut self.expanded, path);
            self.refresh();
            cx.notify();
        } else {
            cx.emit(SidebarEvent::Open(path.clone()));
        }
    }

    /// A left press on a row: a click while the pointer stays put, a drag of that
    /// row once it moves.
    fn pressed_row(&mut self, index: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        let drag = Drag {
            path: row.path.clone(),
            name: row.name.clone(),
            is_dir: row.is_dir,
            start: event.position,
            pointer: event.position,
            moved: false,
            over: None,
            opening: None,
        };
        self.drag = Some(drag);
        cx.notify();
    }

    /// A move of the pointer with the button down, over `over`.
    fn dragged(&mut self, over: Over, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else { return };
        drag.pointer = event.position;
        if !drag.moved && (event.position - drag.start).magnitude() > DRAG_THRESHOLD {
            drag.moved = true;
        }
        if !drag.moved {
            return;
        }
        drag.over = Some(over);
        let pointer = drag.pointer;
        // A closed folder under the pointer opens once the pointer has rested on it.
        let closed = match over {
            Over::Row(index) => {
                self.rows.get(index).filter(|row| row.is_dir && !row.expanded).map(|row| row.path.clone())
            }
            Over::Empty => None,
        };
        let opening = self.drag.as_ref().and_then(|drag| drag.opening.clone());
        if opening != closed {
            if let Some(drag) = &mut self.drag {
                drag.opening = closed.clone();
            }
            if let Some(folder) = closed {
                self.open_after_delay(folder, cx);
            }
        }
        self.scroll_near_edges(pointer, cx);
        cx.notify();
        // The tree would take every move for its empty space.
        cx.stop_propagation();
    }

    /// The release inside the sidebar: a dragged row lands where the pointer is.
    fn released(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        cx.notify();
        if !drag.moved || !self.list_area.borrow().contains(&drag.pointer) {
            return;
        }
        let Some(drop) = self.drop_target(&drag) else { return };
        if let Some(into) = &drop.into {
            self.expanded.insert(into.clone());
        }
        if self.active.as_ref() == Some(&drag.path) {
            self.active = moved_path(&drag.path, &drop.into);
        }
        self.refresh();
        cx.emit(SidebarEvent::Move { from: drag.path, into: drop.into });
    }

    /// Releasing outside the tree never moves a file on disk. A document can accept a reference.
    fn released_outside(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        cx.notify();
        // A fast drag can cross the edge before the tree receives a mouse move.
        if !drag.is_dir && (event.position - drag.start).magnitude() > DRAG_THRESHOLD {
            cx.emit(SidebarEvent::DropFile(drag.path, event.position));
        }
    }

    /// Where the row of `drag` goes, if it may go anywhere from where the pointer
    /// is.
    fn drop_target(&self, drag: &Drag) -> Option<Drop> {
        let (into, index) = match drag.over? {
            Over::Empty => (None, None),
            Over::Row(index) => {
                let row = self.rows.get(index)?;
                let folder = if row.is_dir { Some(row.path.clone()) } else { row.path.parent() };
                (folder, Some(index))
            }
        };
        if let Some(folder) = &into {
            // A folder goes neither into what holds it nor where it already is.
            let holds = drag.is_dir && inside(folder, &drag.path);
            if holds || drag.path.parent().as_ref() == Some(folder) {
                return None;
            }
        }
        // Dropping a row where it already is does nothing.
        if moved_path(&drag.path, &into).as_ref() == Some(&drag.path) {
            return None;
        }
        Some(Drop { into, cover: index.map(|index| index..cover_end(&self.rows, index)) })
    }

    /// Opens `folder` if the pointer is still waiting on it: the drag may be over.
    fn opened_under_pointer(&mut self, folder: &VaultPath, cx: &mut Context<Self>) {
        let waiting = self.drag.as_ref().is_some_and(|drag| drag.opening.as_ref() == Some(folder));
        if !waiting || self.expanded.contains(folder) {
            return;
        }
        self.expanded.insert(folder.clone());
        self.refresh();
        cx.notify();
    }

    /// Opens `folder` once the pointer has rested on it for `OPEN_DELAY`.
    fn open_after_delay(&mut self, folder: VaultPath, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(OPEN_DELAY)).await;
            this.update(cx, |this, cx| this.opened_under_pointer(&folder, cx)).ok();
        })
        .detach();
    }

    /// Scrolls the tree while the dragged row is held near one of its edges.
    fn scroll_near_edges(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let area = *self.list_area.borrow();
        if !area.contains(&pointer) {
            return;
        }
        let y = f32::from(pointer.y - area.origin.y);
        let height = f32::from(area.size.height);
        let step = if y < EDGE_SCROLL {
            EDGE_STEP
        } else if y > height - EDGE_SCROLL {
            -EDGE_STEP
        } else {
            return;
        };
        let handle = self.scroll.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let bottom = -f32::from(handle.max_offset().height);
        handle.set_offset(point(offset.x, px((f32::from(offset.y) + step).clamp(bottom, 0.0))));
        cx.notify();
    }

    /// Opens the menu of `target` at `position`, a window point. The sidebar
    /// takes the focus so `escape` closes it.
    fn open_menu(
        &mut self,
        target: Option<(VaultPath, bool)>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !target.as_ref().is_some_and(|(path, _)| self.selected.contains(path)) {
            self.selected = Rc::default();
            self.anchor = None;
        }
        let items = self.actions_for(target.as_ref()).len();
        let at = menu_at(position, *self.area.borrow(), items);
        self.rename = None;
        self.sort_menu = false;
        let previous_focus = match self.menu.take() {
            Some(menu) => menu.previous_focus,
            None => window.focused(cx),
        };
        self.menu = Some(Menu { target, at, previous_focus });
        window.focus(&self.focus_handle);
        cx.notify();
    }

    /// A right press on the space below the rows.
    fn empty_space(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu(None, event.position, window, cx);
    }

    /// A left press anywhere in the sidebar that the rename field did not take.
    fn pressed(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.rename.take().is_some() {
            cx.notify();
        }
    }

    /// A press outside the sidebar: the open menu and rename are done.
    fn pressed_outside(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let renaming = self.rename.take().is_some();
        let menu = self.menu.take().is_some();
        if renaming {
            window.focus(&self.focus_handle);
        }
        if renaming || menu {
            cx.notify();
        }
    }

    /// A press outside the menu, but inside the sidebar.
    fn close_menu(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" if self.rename.is_some() => {
                self.commit_rename(window, cx);
                cx.stop_propagation();
            }
            "escape"
                if !self.selected.is_empty()
                    && self.menu.is_none()
                    && self.rename.is_none()
                    && !self.sort_menu
                    && self.drag.is_none() =>
            {
                self.selected = Rc::default();
                self.anchor = None;
                cx.notify();
                cx.stop_propagation();
            }
            "escape" if self.rename.is_some() || self.menu.is_some() || self.sort_menu || self.drag.is_some() => {
                let renaming = self.rename.take().is_some();
                self.menu = None;
                self.sort_menu = false;
                self.drag = None;
                if renaming {
                    window.focus(&self.focus_handle);
                }
                cx.notify();
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    /// Ends the rename, telling the app when the name is new.
    fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else { return };
        window.focus(&self.focus_handle);
        let name = rename.editor.read(cx).text().trim().to_string();
        let old = if rename.is_dir { rename.path.file_name() } else { rename.path.stem() };
        if !name.is_empty() && name != old {
            cx.emit(SidebarEvent::Rename { from: rename.path, name });
        }
        cx.notify();
    }

    fn actions_for(&self, target: Option<&(VaultPath, bool)>) -> Vec<MenuAction> {
        if self.selected.len() > 1 && target.is_some_and(|(path, _)| self.selected.contains(path)) {
            return vec![MenuAction::OpenSelection, MenuAction::BookmarkSelection];
        }
        menu_actions(target.map(|(path, is_dir)| (path, *is_dir)), self.board_open, &self.bookmarked)
    }

    pub(crate) fn file_menu_actions(&self, path: &VaultPath) -> Vec<MenuAction> {
        menu_actions(Some((path, false)), self.board_open, &self.bookmarked)
    }

    /// What choosing `action` asks the app for.
    pub(crate) fn choose(&mut self, action: &MenuAction, window: &mut Window, cx: &mut Context<Self>) {
        let menu = self.menu.take();
        match action {
            MenuAction::OpenSelection | MenuAction::BookmarkSelection => {
                let paths: Vec<_> = self
                    .rows
                    .iter()
                    .filter(|row| self.selected.contains(&row.path))
                    .map(|row| row.path.clone())
                    .collect();
                if matches!(action, MenuAction::BookmarkSelection) {
                    cx.emit(SidebarEvent::BookmarkFiles(paths));
                } else {
                    for path in paths {
                        cx.emit(SidebarEvent::OpenNewTab(path));
                    }
                }
            }
            MenuAction::OpenNewTab(path) | MenuAction::OpenWindow(path) => {
                // The menu borrowed the focus for Escape. Return it before asking the workspace to open.
                if let Some(menu) = menu {
                    if let Some(previous) = menu.previous_focus {
                        window.focus(&previous);
                    } else {
                        window.blur();
                    }
                }
                let event = if matches!(action, MenuAction::OpenWindow(_)) {
                    SidebarEvent::OpenInWindow(path.clone())
                } else {
                    SidebarEvent::OpenNewTab(path.clone())
                };
                cx.emit(event);
            }
            MenuAction::OpenRight(path) => cx.emit(SidebarEvent::OpenRight(path.clone())),
            MenuAction::Rename(path) => self.begin_rename(path, window, cx),
            MenuAction::Delete(path) => cx.emit(SidebarEvent::Delete(path.clone())),
            MenuAction::MergeNote(path) => cx.emit(SidebarEvent::MergeNote(path.clone())),
            MenuAction::AddToBoard(path) => cx.emit(SidebarEvent::AddToBoard(path.clone())),
            MenuAction::Duplicate(path) => cx.emit(SidebarEvent::Duplicate(path.clone())),
            MenuAction::MoveTo { path, .. } => cx.emit(SidebarEvent::MoveTo(path.clone())),
            MenuAction::CopyUrl(path) => cx.emit(SidebarEvent::CopyUrl(path.clone())),
            MenuAction::DuplicateFolder(path) => cx.emit(SidebarEvent::DuplicateFolder(path.clone())),
            MenuAction::CopyPath(path) => cx.emit(SidebarEvent::CopyPath(path.clone())),
            MenuAction::OpenDefaultApp(path) => cx.emit(SidebarEvent::OpenDefaultApp(path.clone())),
            MenuAction::ShowInSystem(path) => cx.emit(SidebarEvent::ShowInSystem(path.clone())),
            MenuAction::NewNote(path) => cx.emit(SidebarEvent::NewNoteIn(path.clone())),
            MenuAction::NewFolder(path) => cx.emit(SidebarEvent::NewFolderIn(path.clone())),
            MenuAction::NewCanvas(path) => cx.emit(SidebarEvent::NewCanvasIn(path.clone())),
            MenuAction::NewBase(path) => cx.emit(SidebarEvent::NewBaseIn(path.clone())),
            MenuAction::NewBoard(path) => cx.emit(SidebarEvent::NewBoardIn(path.clone())),
            MenuAction::Bookmark { path, is_dir, .. } => {
                cx.emit(SidebarEvent::ToggleBookmark { path: path.clone(), is_dir: *is_dir });
            }
        }
        cx.notify();
    }

    fn sort_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let button = icon_button("tree-sort", IconName::SortPrecedence, cx)
            .debug_selector(|| "tree-sort".to_owned())
            .tooltip(tooltip("Change sort order"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.menu = None;
                this.sort_menu = true;
                window.focus(&this.focus_handle);
                cx.notify();
            }));
        div().relative().flex_none().child(button).when(self.sort_menu, |button| {
            let items = TreeSort::options().map(|(sort, key, label)| {
                menu_item(format!("tree-sort-{key}"), label, theme.text, theme)
                    .justify_between()
                    .when(sort == self.sort.requested, |item| {
                        item.child(named(
                            div().child(icon(IconName::Check).size(px(14.)).text_color(theme.accent_text)),
                            format!("tree-sort-check-{key}"),
                        ))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sort_menu = false;
                        cx.emit(SidebarEvent::SetSort(sort));
                        cx.notify();
                    }))
            });
            button.child(deferred(
                named(menu_surface(theme).w(px(220.)).absolute().top(relative(1.)).left_0(), "tree-sort-menu")
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.sort_menu = false;
                        cx.notify();
                    }))
                    .children(items),
            ))
        })
    }

    /// The open menu, drawn over everything else in the sidebar.
    fn menu_element(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let menu = self.menu.as_ref()?;
        let theme = theme(cx).clone();
        let actions = self.actions_for(menu.target.as_ref());
        let items = actions.into_iter().enumerate().map(|(index, action)| {
            // A destructive item says so before it is under the pointer.
            let text = if matches!(action, MenuAction::Delete(_)) { theme.error } else { theme.text };
            menu_item(format!("menu-item-{index}"), action.label(), text, &theme)
                .on_click(cx.listener(move |this, _, window, cx| this.choose(&action, window, cx)))
        });
        Some(
            named(menu_surface(&theme).absolute().left(menu.at.x).top(menu.at.y), "sidebar-menu")
                .on_mouse_down_out(cx.listener(Self::close_menu))
                .children(items),
        )
    }
}

/// The path `from` has once it is inside `into`, `None` for the vault root.
fn moved_path(from: &VaultPath, into: &Option<VaultPath>) -> Option<VaultPath> {
    let name = from.file_name();
    match into {
        Some(folder) => folder.join(name),
        None => VaultPath::new(name),
    }
}

/// The end of the rows one outline covers: the row at `index` and everything
/// shown below it because it is open.
fn cover_end(rows: &[RowInfo], index: usize) -> usize {
    let Some(depth) = rows.get(index).map(|row| row.depth) else { return rows.len() };
    rows.iter().enumerate().skip(index + 1).find(|(_, row)| row.depth <= depth).map_or(rows.len(), |(at, _)| at)
}

/// The folders above `path`, root first: opening them shows `path`.
fn folders_to_open(path: &VaultPath) -> Vec<VaultPath> {
    let mut folders = Vec::new();
    let mut above = path.parent();
    while let Some(folder) = above {
        above = folder.parent();
        folders.push(folder);
    }
    folders.reverse();
    folders
}

/// Forgets the expanded folders that `entries` no longer contains.
fn keep_existing(expanded: &mut HashSet<VaultPath>, entries: &[Entry]) {
    let folders: HashSet<&VaultPath> = entries.iter().filter(|entry| entry.is_dir).map(|entry| &entry.path).collect();
    expanded.retain(|path| folders.contains(path));
}

/// Opens or closes a folder; returns whether it is open now.
fn toggle(expanded: &mut HashSet<VaultPath>, folder: &VaultPath) -> bool {
    if expanded.contains(folder) {
        expanded.remove(folder);
        false
    } else {
        expanded.insert(folder.clone());
        true
    }
}

/// Where `path` sits among the visible rows, `None` when it has no row.
fn row_index(rows: &[RowInfo], path: &VaultPath) -> Option<usize> {
    rows.iter().position(|row| row.path == *path)
}

/// What sits at the right end of a row: the extension of a file that is not a
/// note, in capitals. A folder, a note and a file without an extension have
/// none.
fn extension_badge(path: &VaultPath, is_dir: bool) -> Option<SharedString> {
    if is_dir || path.kind() == FileKind::Note {
        return None;
    }
    path.extension().map(|extension| extension.to_uppercase().into())
}

/// The levels a row at `depth` sits inside, one guide line each: every one of
/// its ancestors is an open folder, or the row would not be shown.
fn guide_levels(depth: usize) -> Range<usize> {
    0..depth
}

/// What a right click on `target` offers: `None` for the empty space below the
/// rows, otherwise the row and whether it is a folder.
fn menu_actions(
    target: Option<(&VaultPath, bool)>,
    board_open: bool,
    bookmarked: &HashSet<VaultPath>,
) -> Vec<MenuAction> {
    let Some((path, is_dir)) = target else {
        return vec![MenuAction::NewNote(None), MenuAction::NewFolder(None)];
    };
    let bookmark =
        |path: &VaultPath| MenuAction::Bookmark { path: path.clone(), is_dir, bookmarked: bookmarked.contains(path) };
    if is_dir {
        return vec![
            MenuAction::NewNote(Some(path.clone())),
            MenuAction::NewFolder(Some(path.clone())),
            MenuAction::NewCanvas(Some(path.clone())),
            MenuAction::MoveTo { path: path.clone(), is_dir },
            bookmark(path),
            MenuAction::CopyPath(path.clone()),
            MenuAction::ShowInSystem(path.clone()),
            MenuAction::Rename(path.clone()),
            MenuAction::Delete(path.clone()),
            MenuAction::NewBase(path.clone()),
            MenuAction::NewBoard(path.clone()),
            MenuAction::DuplicateFolder(path.clone()),
            MenuAction::CopyUrl(path.clone()),
        ];
    }
    let mut actions = vec![
        MenuAction::OpenNewTab(path.clone()),
        MenuAction::OpenRight(path.clone()),
        MenuAction::Duplicate(path.clone()),
        MenuAction::MoveTo { path: path.clone(), is_dir },
        bookmark(path),
    ];
    if path.kind() == FileKind::Note {
        actions.push(MenuAction::MergeNote(path.clone()));
    }
    if board_open {
        actions.push(MenuAction::AddToBoard(path.clone()));
    }
    actions.extend([
        MenuAction::CopyPath(path.clone()),
        MenuAction::OpenDefaultApp(path.clone()),
        MenuAction::ShowInSystem(path.clone()),
        MenuAction::Rename(path.clone()),
        MenuAction::Delete(path.clone()),
        MenuAction::CopyUrl(path.clone()),
        MenuAction::OpenWindow(path.clone()),
    ]);
    actions
}

/// The height a menu of `items` items takes.
fn menu_height(items: usize) -> f32 {
    items as f32 * MENU_ITEM_HEIGHT + 2.0 * MENU_PADDING
}

/// Where a menu of `items` items opened at `position` goes, kept inside `area`
/// so it never leaves the sidebar.
pub(crate) fn menu_at(position: Point<Pixels>, area: Bounds<Pixels>, items: usize) -> Point<Pixels> {
    let right = (f32::from(area.size.width) - MENU_WIDTH).max(0.0);
    let bottom = (f32::from(area.size.height) - menu_height(items)).max(0.0);
    let x = (f32::from(position.x) - f32::from(area.origin.x)).clamp(0.0, right);
    let y = (f32::from(position.y) - f32::from(area.origin.y)).clamp(0.0, bottom);
    point(px(x), px(y))
}

fn toolbar_button(
    id: &'static str,
    name: IconName,
    label: &'static str,
    event: SidebarEvent,
    cx: &mut Context<Sidebar>,
) -> Stateful<Div> {
    let selector = id.to_owned();
    icon_button(id, name, cx)
        .debug_selector(move || selector.clone())
        .tooltip(tooltip(label))
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone())))
}

impl Render for Sidebar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let rows = self.rows.clone();
        let active = (self.active_index, self.selected.clone());
        let scroll = self.scroll.clone();
        let sidebar = cx.entity().downgrade();
        let rename = self.rename.as_ref().and_then(|rename| {
            let index = row_index(&self.rows, &rename.path)?;
            Some((index, rename.editor.clone()))
        });
        let menu = self.menu_element(cx);
        let area = self.area.clone();
        let list_area = self.list_area.clone();
        // A dragged row and where it would land, if anywhere.
        let drag = self.drag.as_ref().filter(|drag| drag.moved);
        let drop = drag.and_then(|drag| self.drop_target(drag));
        let outline = drop.as_ref().and_then(|drop| drop.cover.clone());
        let over_root = drop.as_ref().is_some_and(|drop| drop.cover.is_none());
        let chip = drag.map(|drag| (drag.pointer.relative_to(&self.area.borrow().origin), drag.name.clone()));
        let (chip_bg, chip_text) = (theme.surface_hover, theme.text);

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(crate::chrome_color(theme.surface, cx))
            .text_color(theme.text)
            .text_size(FONT_UI_SMALL)
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_down_out(cx.listener(Self::pressed_outside))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::released))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::released_outside))
            .child(
                // The menu is placed against the sidebar's own rectangle, which
                // only a frame knows: this canvas writes it down.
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
                    .child(toolbar_button("New note", IconName::Edit, "New note", SidebarEvent::NewNote, cx))
                    .child(toolbar_button(
                        "New folder",
                        IconName::NewFolder,
                        "New folder",
                        SidebarEvent::NewFolderIn(None),
                        cx,
                    ))
                    .child(toolbar_button(
                        "New whiteboard",
                        IconName::Layout,
                        "New whiteboard",
                        SidebarEvent::NewCanvas,
                        cx,
                    ))
                    .child(toolbar_button("Graph", IconName::RepoForked, "Graph", SidebarEvent::OpenGraph, cx))
                    .child(self.sort_button(&theme, cx))
                    .child(
                        icon_button("Collapse all", IconName::CollapseAll, cx)
                            .debug_selector(|| "Collapse all".to_owned())
                            .tooltip(tooltip("Collapse all"))
                            .on_click(cx.listener(|this, _, _, cx| this.collapse_all(cx))),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .px(px(PADDING))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::empty_space))
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        this.dragged(Over::Empty, event, cx);
                    }))
                    .when(over_root, |tree| tree.border_1().border_color(theme.accent))
                    .child(
                        // The rows' own rectangle, which only a frame knows.
                        canvas(move |bounds, _, _| *list_area.borrow_mut() = bounds, |_, _, _, _: &mut App| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        // The list draws no rows without a height of its own: it is
                        // not a flex item, so nothing else gives it one.
                        uniform_list("sidebar-rows", rows.len(), move |range: Range<usize>, _, cx| {
                            rows_in_range(&rows, range, &active, rename.clone(), &sidebar, cx, outline.clone())
                        })
                        .track_scroll(scroll)
                        .h_full(),
                    )
                    .child(olivin_ui::scrollbar("sidebar-bar", gpui::Axis::Vertical, &self.scroll)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(px(FOOT_HEIGHT))
                    .px(px(PADDING))
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.vault_name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(BUTTON_GAP))
                            .child(
                                icon_button("Settings", IconName::Gear, cx)
                                    .debug_selector(|| "Settings".to_owned())
                                    .tooltip(tooltip("Settings"))
                                    .on_click(cx.listener(|_, _, window, cx| {
                                        window.dispatch_action(Box::new(keys::OpenSettings), cx);
                                    })),
                            )
                            .child(
                                icon_button("Close vault", IconName::ArrowSwap, cx)
                                    .debug_selector(|| "Close vault".to_owned())
                                    .tooltip(tooltip("Close vault"))
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::CloseVault))),
                            ),
                    ),
            )
            .when_some(chip, |sidebar, (at, name)| {
                sidebar.child(
                    // The name of the dragged row follows the pointer.
                    div()
                        .absolute()
                        .left(at.x + px(CHIP_GAP))
                        .top(at.y + px(CHIP_GAP))
                        .px(px(CHIP_PADDING_X))
                        .py(px(CHIP_PADDING_Y))
                        .rounded(RADIUS_S)
                        .occlude()
                        .bg(chip_bg)
                        .text_color(chip_text)
                        .child(name),
                )
            })
            .children(menu)
    }
}

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<RowInfo>>,
    range: Range<usize>,
    active: &(Option<usize>, Rc<HashSet<VaultPath>>),
    rename: Option<(usize, Entity<Editor>)>,
    sidebar: &WeakEntity<Sidebar>,
    cx: &App,
    outline: Option<Range<usize>>,
) -> Vec<Stateful<Div>> {
    let theme = theme(cx);
    let file_icons = crate::file_icons(cx);
    let (text, muted, faint, hover, border, accent, background, badge_bg) = (
        theme.text,
        theme.text_muted,
        theme.text_faint,
        theme.surface_hover,
        theme.border,
        theme.accent,
        theme.background,
        theme.badge,
    );

    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let path = row.path.clone();
            let right_path = row.path.clone();
            let is_dir = row.is_dir;
            let guides = guide_levels(row.depth)
                .map(|_| div().flex_none().w(px(INDENT)).h_full().border_l_1().border_color(border));
            let marker = if row.is_dir {
                Some(
                    icon(if row.expanded { IconName::ChevronDown } else { IconName::ChevronRight })
                        .size(px(CHEVRON))
                        .text_color(faint),
                )
            } else {
                file_icons.then(|| olivin_ui::file_icon_element(row.path.file_name(), cx))
            };
            let badge = row.badge.clone().map(|extension| {
                div()
                    .flex_none()
                    .px(px(4.0))
                    .py(px(1.0))
                    .rounded(RADIUS_S)
                    .bg(badge_bg)
                    .text_size(px(BADGE_TEXT))
                    .text_color(muted)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(extension)
            });
            let click_sidebar = sidebar.clone();
            let press_sidebar = sidebar.clone();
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
                    // The field keeps the press: no row click, no focus transfer
                    // to the sidebar, which would take the field's focus away.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .into_any_element(),
                None => div()
                    .flex_1()
                    .truncate()
                    .pl(px(4.0))
                    .debug_selector(|| format!("row-{index}-name"))
                    .child(row.name.clone())
                    .into_any_element(),
            };
            let element = named(
                div().flex().items_center().w_full().h(px(ROW_HEIGHT)).rounded(RADIUS_S).cursor_pointer(),
                format!("row-{index}"),
            )
            .text_color(muted)
            .hover(move |style| style.bg(hover))
            .when(!editing && !is_dir, |row| row.on_hover(crate::workspace::preview::file_hover(sidebar, &path)))
            .when(active.1.is_empty() && active.0 == Some(index), |row| row.bg(hover).text_color(text))
            .when(active.1.contains(&path), |row| row.bg(hover).text_color(accent))
            .when_some(outline.as_ref().filter(|cover| cover.contains(&index)), |row, cover| {
                // The outline runs around a folder's row and the rows it shows.
                row.border_color(accent)
                    .border_l_1()
                    .border_r_1()
                    .when(cover.start == index, |row| row.border_t_1())
                    .when(cover.end == index + 1, |row| row.border_b_1())
            })
            .children(guides)
            .children(marker)
            .child(name)
            .when_some(badge, |row, badge| row.child(badge))
            // A row with an open rename field takes no press: the field has it.
            .when(!editing, |row| {
                row.on_click(move |event, window, cx| {
                    click_sidebar
                        .update(cx, |this, cx| this.clicked(&path, is_dir, event.modifiers(), window, cx))
                        .ok();
                })
                // A row with an open rename field takes no press.
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    press_sidebar.update(cx, |this, cx| this.pressed_row(index, event, cx)).ok();
                })
            });
            let move_sidebar = sidebar.clone();
            let element = element.on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                move_sidebar.update(cx, |this, cx| this.dragged(Over::Row(index), event, cx)).ok();
            });
            let menu_sidebar = sidebar.clone();
            Some(element.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                // The list would take this press for its empty space.
                cx.stop_propagation();
                let target = Some((right_path.clone(), is_dir));
                menu_sidebar.update(cx, move |this, cx| this.open_menu(target, event.position, window, cx)).ok();
            }))
        })
        .collect()
}

#[cfg(test)]
impl Sidebar {
    /// The visible rows, top to bottom, as their paths.
    pub(crate) fn rows_for_test(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.path.as_str().to_string()).collect()
    }

    /// The row marked as the open file.
    pub(crate) fn active_for_test(&self) -> Option<String> {
        self.active.as_ref().map(|path| path.as_str().to_string())
    }

    /// The labels of the open menu, top to bottom.
    pub(crate) fn menu_for_test(&self) -> Vec<&'static str> {
        let Some(menu) = self.menu.as_ref() else { return Vec::new() };
        self.actions_for(menu.target.as_ref()).iter().map(MenuAction::label).collect()
    }

    /// Where a dragged row would land: `None` for no target at all, then `None`
    /// for the vault root.
    pub(crate) fn drop_for_test(&self) -> Option<Option<String>> {
        let drag = self.drag.as_ref().filter(|drag| drag.moved)?;
        let drop = self.drop_target(drag)?;
        Some(drop.into.map(|folder| folder.as_str().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    fn path(text: &str) -> VaultPath {
        let Some(path) = VaultPath::new(text) else { panic!("bad test path {text:?}") };
        path
    }

    fn entry(text: &str, is_dir: bool) -> Entry {
        Entry { path: path(text), is_dir }
    }

    fn rows(entries: &[Entry], expanded: &[&str]) -> Vec<RowInfo> {
        let expanded: HashSet<VaultPath> = expanded.iter().map(|text| path(text)).collect();
        Tree::new(entries, TreeSort::default(), &Default::default()).rows(&expanded).iter().map(RowInfo::new).collect()
    }

    #[test]
    fn a_path_needs_its_parents_open() {
        assert_eq!(folders_to_open(&path("a.md")), Vec::new());
        assert_eq!(folders_to_open(&path("notes/a.md")), vec![path("notes")]);
        assert_eq!(folders_to_open(&path("notes/daily/a.md")), vec![path("notes"), path("notes/daily")]);
    }

    #[test]
    fn opening_the_parents_shows_a_deep_path() {
        let entries = vec![
            entry("notes", true),
            entry("notes/daily", true),
            entry("notes/daily/a.md", false),
            entry("other.md", false),
        ];
        let target = path("notes/daily/a.md");
        let mut expanded = HashSet::new();
        assert_eq!(row_index(&rows(&entries, &[]), &target), None);

        expanded.extend(folders_to_open(&target));
        let visible = rows(&entries, &["notes", "notes/daily"]);
        assert_eq!(row_index(&visible, &target), Some(2));
        assert_eq!(row_index(&visible, &path("other.md")), Some(3));
        assert_eq!(row_index(&visible, &path("missing.md")), None);
    }

    #[test]
    fn entries_keep_the_folders_that_survived() {
        let mut expanded: HashSet<VaultPath> = ["notes", "notes/daily", "gone"].iter().map(|t| path(t)).collect();
        let entries = vec![
            entry("notes", true),
            entry("notes/daily", true),
            entry("notes/daily/a.md", false),
            entry("notes/now-a-file.md", false),
        ];
        keep_existing(&mut expanded, &entries);

        let left: HashSet<VaultPath> = [path("notes"), path("notes/daily")].into_iter().collect();
        assert_eq!(expanded, left);
    }

    #[test]
    fn folders_toggle_and_the_rows_follow() {
        let entries = vec![entry("notes", true), entry("notes/a.md", false)];
        let mut expanded = HashSet::new();
        let is_dir = entries.first().map(|entry| entry.is_dir).unwrap_or(false);
        assert!(is_dir);

        assert!(toggle(&mut expanded, &path("notes")));
        assert!(row_index(&rows(&entries, &["notes"]), &path("notes/a.md")).is_some());
        assert!(!toggle(&mut expanded, &path("notes")));
        assert_eq!(row_index(&rows(&entries, &[]), &path("notes/a.md")), None);
    }

    #[test]
    fn a_hidden_active_row_has_no_index() {
        let entries = vec![entry("notes", true), entry("notes/a.md", false)];
        let visible = rows(&entries, &[]);
        assert_eq!(row_index(&visible, &path("notes/a.md")), None);
        assert_eq!(row_index(&visible, &path("notes")), Some(0));
    }

    #[test]
    fn the_menu_stays_inside_the_sidebar() {
        let area = Bounds::new(point(px(100.0), px(50.0)), size(px(200.0), px(400.0)));

        assert_eq!(menu_at(point(px(120.0), px(100.0)), area, 3), point(px(20.0), px(50.0)));
        assert_eq!(menu_at(point(px(0.0), px(0.0)), area, 3), point(px(0.0), px(0.0)));
        // 4 items are 4 * 28 + 2 * 6 = 124 high, the menu 170 wide: the pointer in
        // the far corner of the window still opens it inside the sidebar.
        assert_eq!(menu_at(point(px(1000.0), px(1000.0)), area, 4), point(px(30.0), px(276.0)));
    }

    #[test]
    fn only_files_that_are_not_notes_get_a_badge() {
        let badge = |text: &str, is_dir: bool| extension_badge(&path(text), is_dir).map(|badge| badge.to_string());

        assert_eq!(badge("a.canvas", false).as_deref(), Some("CANVAS"));
        assert_eq!(badge("b.PNG", false).as_deref(), Some("PNG"));
        assert_eq!(badge("c.md", false), None);
        assert_eq!(badge("folder.canvas", true), None);
        assert_eq!(badge("README", false), None);
    }

    #[test]
    fn a_row_guides_one_line_per_level_above_it() {
        // A top-level row sits inside nothing, a nested one inside one guide per
        // open ancestor.
        assert_eq!(guide_levels(0), 0..0);
        assert_eq!(guide_levels(2), 0..2);
        assert_eq!(guide_levels(3).count(), 3);
    }

    #[test]
    fn a_row_menu_lists_what_the_row_allows() {
        let folder = path("notes");
        let file = path("notes/a.md");
        let labels = |target: Option<(&VaultPath, bool)>, board_open: bool| {
            menu_actions(target, board_open, &HashSet::new()).iter().map(MenuAction::label).collect::<Vec<_>>()
        };

        assert_eq!(labels(None, false), ["New note", "New folder"]);
        assert_eq!(
            labels(Some((&folder, true)), false),
            [
                "New note here",
                "New folder here",
                "New whiteboard here",
                "Move folder to…",
                "Bookmark",
                "Copy path",
                "Show in system explorer",
                "Rename",
                "Delete",
                "New base",
                "New board",
                "Make a copy",
                "Copy path as URL",
            ]
        );
        assert_eq!(
            labels(Some((&file, false)), false),
            [
                "Open in new tab",
                "Open to the right",
                "Make a copy",
                "Move file to…",
                "Bookmark",
                "Merge entire file with…",
                "Copy path",
                "Open in default app",
                "Show in system explorer",
                "Rename",
                "Delete",
                "Copy path as URL",
                "Open in new window",
            ]
        );
        assert_eq!(
            labels(Some((&file, false)), true),
            [
                "Open in new tab",
                "Open to the right",
                "Make a copy",
                "Move file to…",
                "Bookmark",
                "Merge entire file with…",
                "Add to whiteboard",
                "Copy path",
                "Open in default app",
                "Show in system explorer",
                "Rename",
                "Delete",
                "Copy path as URL",
                "Open in new window",
            ]
        );
        let marked = HashSet::from([file.clone()]);
        let actions = menu_actions(Some((&file, false)), false, &marked);
        assert!(actions.iter().any(|action| action.label() == "Remove bookmark"));
    }
}

#[cfg(test)]
mod ui_tests {
    //! The menu and the rename field, clicked and typed into on a real window.

    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{
        AnyView, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size,
    };

    use super::*;

    /// The sidebar fills the window from its origin, so window and view
    /// coordinates are the same.
    const WIDTH: f32 = 300.0;
    const HEIGHT: f32 = 600.0;

    fn path(text: &str) -> VaultPath {
        let Some(path) = VaultPath::new(text) else { panic!("bad test path {text:?}") };
        path
    }

    /// A folder with a note in it, and a note beside it.
    fn entries() -> Vec<Entry> {
        vec![
            Entry { path: path("notes"), is_dir: true },
            Entry { path: path("notes/a.md"), is_dir: false },
            Entry { path: path("b.md"), is_dir: false },
        ]
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Sidebar>, &mut VisualTestContext) {
        open_with(entries(), cx)
    }

    fn open_with(entries: Vec<Entry>, cx: &mut TestAppContext) -> (Entity<Sidebar>, &mut VisualTestContext) {
        cx.update(|app| {
            olivin_ui::init(app);
            olivin_editor::init(app);
        });
        let (view, cx) = cx.add_window_view(|_, cx| Sidebar::new("Vault".to_owned(), entries, cx));
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        paint(&view, cx);
        (view, cx)
    }

    fn paint(view: &Entity<Sidebar>, cx: &mut VisualTestContext) {
        cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
        // Finishing the frame here keeps one mouse listener per element: a frame
        // left dirty shares its listeners with the next one and every click
        // arrives twice.
        cx.update(|window, _| window.refresh());
    }

    fn at(cx: &mut VisualTestContext, key: &str) -> Point<Pixels> {
        let selector: &'static str = Box::leak(key.to_owned().into_boxed_str());
        let Some(bounds) = cx.debug_bounds(selector) else { panic!("no element called {key:?}") };
        bounds.center()
    }

    fn click_at(view: &Entity<Sidebar>, cx: &mut VisualTestContext, position: Point<Pixels>) {
        cx.simulate_click(position, Modifiers::none());
        paint(view, cx);
    }

    fn right_click_at(view: &Entity<Sidebar>, cx: &mut VisualTestContext, position: Point<Pixels>) {
        cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
        paint(view, cx);
    }

    fn click(view: &Entity<Sidebar>, cx: &mut VisualTestContext, key: &str) {
        let position = at(cx, key);
        click_at(view, cx, position);
    }

    fn right_click(view: &Entity<Sidebar>, cx: &mut VisualTestContext, key: &str) {
        let position = at(cx, key);
        right_click_at(view, cx, position);
    }

    fn keys(view: &Entity<Sidebar>, cx: &mut VisualTestContext, keystrokes: &str) {
        cx.simulate_keystrokes(keystrokes);
        paint(view, cx);
    }

    fn type_text(view: &Entity<Sidebar>, cx: &mut VisualTestContext, text: &str) {
        cx.simulate_input(text);
        paint(view, cx);
    }

    /// Every event the sidebar emits from now on, as readable text.
    fn events(view: &Entity<Sidebar>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<String>>> {
        let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = log.clone();
        cx.update(|app| {
            app.subscribe(view, move |_, event: &SidebarEvent, _| sink.borrow_mut().push(describe(event))).detach();
        });
        log
    }

    fn describe(event: &SidebarEvent) -> String {
        let place = |path: &Option<VaultPath>| path.as_ref().map_or("-".to_owned(), |path| path.as_str().to_owned());
        match event {
            SidebarEvent::BookmarkFiles(paths) => format!("bookmark {} files", paths.len()),
            SidebarEvent::DropFile(path, _) => format!("drop {}", path.as_str()),
            SidebarEvent::Open(path) => format!("open {}", path.as_str()),
            SidebarEvent::OpenRight(path) => format!("open {} to the right", path.as_str()),
            SidebarEvent::NewNote => "new note".to_owned(),
            SidebarEvent::NewCanvas => "new whiteboard".to_owned(),
            SidebarEvent::OpenGraph => "graph".to_owned(),
            SidebarEvent::SetSort(sort) => format!("sort {}", sort.as_str()),
            SidebarEvent::CloseVault => "close vault".to_owned(),
            SidebarEvent::Rename { from, name } => format!("rename {} to {name}", from.as_str()),
            SidebarEvent::Delete(path) => format!("delete {}", path.as_str()),
            SidebarEvent::MergeNote(path) => format!("merge {}", path.as_str()),
            SidebarEvent::NewNoteIn(path) => format!("new note in {}", place(path)),
            SidebarEvent::NewFolderIn(path) => format!("new folder in {}", place(path)),
            SidebarEvent::AddToBoard(path) => format!("add {} to the board", path.as_str()),
            SidebarEvent::Move { from, into } => format!("move {} into {}", from.as_str(), place(into)),
            SidebarEvent::ToggleBookmark { path, is_dir } => format!("bookmark {} {is_dir}", path.as_str()),
            SidebarEvent::OpenNewTab(path) => format!("open {} in a new tab", path.as_str()),
            SidebarEvent::OpenInWindow(path) => format!("open {} in a new window", path.as_str()),
            SidebarEvent::DuplicateFolder(path) => format!("copy folder {}", path.as_str()),
            SidebarEvent::CopyUrl(path) => format!("copy URL of {}", path.as_str()),
            SidebarEvent::Duplicate(path) => format!("copy {}", path.as_str()),
            SidebarEvent::MoveTo(path) => format!("move {}", path.as_str()),
            SidebarEvent::NewCanvasIn(path) => format!("new whiteboard in {}", place(path)),
            SidebarEvent::NewBaseIn(path) => format!("new base in {path}"),
            SidebarEvent::NewBoardIn(path) => format!("new board in {path}"),
            SidebarEvent::CopyPath(path) => format!("copy path of {}", path.as_str()),
            SidebarEvent::OpenDefaultApp(path) => format!("open {} by default", path.as_str()),
            SidebarEvent::ShowInSystem(path) => format!("show {} in the system", path.as_str()),
        }
    }

    fn emitted(log: &Rc<RefCell<Vec<String>>>) -> Vec<String> {
        log.borrow().clone()
    }

    /// The labels of the open menu, top to bottom.
    fn labels(view: &Entity<Sidebar>, cx: &TestAppContext) -> Vec<&'static str> {
        view.read_with(cx, |view, _| {
            let Some(menu) = view.menu.as_ref() else { return Vec::new() };
            view.actions_for(menu.target.as_ref()).iter().map(MenuAction::label).collect()
        })
    }

    fn menu_open(view: &Entity<Sidebar>, cx: &TestAppContext) -> bool {
        view.read_with(cx, |view, _| view.menu.is_some())
    }

    /// The text of the open rename field.
    fn renaming(view: &Entity<Sidebar>, cx: &TestAppContext) -> Option<String> {
        view.read_with(cx, |view, cx| Some(view.rename.as_ref()?.editor.read(cx).text().to_owned()))
    }

    fn open_the_field(view: &Entity<Sidebar>, cx: &mut VisualTestContext, row: &str, item: &str) {
        right_click(view, cx, row);
        click(view, cx, item);
    }

    #[gpui::test]
    fn dragging_a_selected_file_to_its_parent_keeps_the_selection_and_emits_no_move(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        click(&view, cx, "row-0");
        click(&view, cx, "row-1");
        let last = at(cx, "row-2");
        cx.simulate_click(last, Modifiers { shift: true, ..Modifiers::default() });
        paint(&view, cx);
        let selected = HashSet::from([path("notes/a.md"), path("b.md")]);
        assert_eq!(*view.read_with(cx, |view, _| view.selected.clone()), selected);
        let log = events(&view, cx);
        let from = at(cx, "row-1");
        let parent = at(cx, "row-0");
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(parent, Some(MouseButton::Left), Modifiers::none());
        paint(&view, cx);
        view.read_with(cx, |view, _| {
            assert!(view.drag.as_ref().is_some_and(|drag| drag.moved));
            assert_eq!(*view.selected, selected);
            assert!(view.drop_target(view.drag.as_ref().unwrap()).is_none());
        });
        cx.simulate_mouse_up(parent, MouseButton::Left, Modifiers::none());
        paint(&view, cx);
        assert_eq!(*view.read_with(cx, |view, _| view.selected.clone()), selected);
        assert!(emitted(&log).is_empty());
    }

    #[gpui::test]
    fn activation_reuses_rows_and_folder_toggles_reuse_the_sorted_tree(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let builds = crate::tree::BUILDS.get();
        let rows = view.read_with(cx, |view, _| view.rows.clone());

        view.update(cx, |view, cx| view.set_active(Some(path("b.md")), cx));
        view.read_with(cx, |view, _| {
            assert!(Rc::ptr_eq(&view.rows, &rows));
            assert_eq!(view.active_index, Some(1));
        });
        paint(&view, cx);
        click(&view, cx, "row-0");
        view.read_with(cx, |view, _| {
            assert_eq!(view.rows.len(), 3);
            assert_eq!(view.active_index, Some(2));
        });
        click(&view, cx, "row-0");
        view.update(cx, |view, cx| view.set_active(Some(path("notes/a.md")), cx));
        view.read_with(cx, |view, _| {
            assert_eq!(view.rows.len(), 3);
            assert_eq!(view.active_index, Some(1));
        });
        assert_eq!(crate::tree::BUILDS.get(), builds);
        view.update(cx, |view, cx| view.vault_changed(Path::new("."), Some(entries()), &[], cx));
        assert_eq!(crate::tree::BUILDS.get(), builds);
        view.update(cx, |view, cx| view.set_sort(TreeSort::NameDesc, Path::new("."), cx));
        assert_eq!(crate::tree::BUILDS.get(), builds + 1);
    }

    #[gpui::test]
    fn file_menu_commands_target_the_clicked_note(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);
        for item in [0, 1, 2, 4, 5, 6, 7, 8] {
            right_click(&view, cx, "row-1");
            click(&view, cx, &format!("menu-item-{item}"));
            assert!(!menu_open(&view, cx));
        }
        assert_eq!(
            emitted(&log),
            [
                "open b.md in a new tab",
                "open b.md to the right",
                "copy b.md",
                "bookmark b.md false",
                "merge b.md",
                "copy path of b.md",
                "open b.md by default",
                "show b.md in the system"
            ]
        );
    }

    #[gpui::test]
    fn folder_menu_creates_boards_and_bases_in_the_clicked_folder(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);
        for item in [2, 9, 10] {
            right_click(&view, cx, "row-0");
            click(&view, cx, &format!("menu-item-{item}"));
        }
        assert_eq!(emitted(&log), ["new whiteboard in notes", "new base in notes", "new board in notes"]);
    }

    #[gpui::test]
    fn a_file_row_offers_what_a_file_allows(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        right_click(&view, cx, "row-1");
        assert_eq!(
            labels(&view, cx),
            [
                "Open in new tab",
                "Open to the right",
                "Make a copy",
                "Move file to…",
                "Bookmark",
                "Merge entire file with…",
                "Copy path",
                "Open in default app",
                "Show in system explorer",
                "Rename",
                "Delete",
                "Copy path as URL",
                "Open in new window",
            ]
        );
        // The whiteboard is not open yet, so nothing can be added to it.
        view.update(cx, |view, cx| view.set_board_open(true, cx));
        right_click(&view, cx, "row-1");
        assert_eq!(
            labels(&view, cx),
            [
                "Open in new tab",
                "Open to the right",
                "Make a copy",
                "Move file to…",
                "Bookmark",
                "Merge entire file with…",
                "Add to whiteboard",
                "Copy path",
                "Open in default app",
                "Show in system explorer",
                "Rename",
                "Delete",
                "Copy path as URL",
                "Open in new window",
            ]
        );

        click(&view, cx, "menu-item-6");
        assert!(!menu_open(&view, cx));
        assert_eq!(emitted(&log), ["add b.md to the board"]);
    }

    #[gpui::test]
    fn a_folder_row_starts_things_in_it(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        right_click(&view, cx, "row-0");
        assert_eq!(
            labels(&view, cx),
            [
                "New note here",
                "New folder here",
                "New whiteboard here",
                "Move folder to…",
                "Bookmark",
                "Copy path",
                "Show in system explorer",
                "Rename",
                "Delete",
                "New base",
                "New board",
                "Make a copy",
                "Copy path as URL",
            ]
        );

        click(&view, cx, "menu-item-0");
        assert!(!menu_open(&view, cx));
        assert_eq!(emitted(&log), ["new note in notes"]);
    }

    #[gpui::test]
    fn the_space_below_the_rows_starts_a_note_or_a_folder(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        right_click_at(&view, cx, point(px(WIDTH / 2.0), px(HEIGHT - 80.0)));
        assert_eq!(labels(&view, cx), ["New note", "New folder"]);

        click(&view, cx, "menu-item-1");
        assert!(!menu_open(&view, cx));
        assert_eq!(emitted(&log), ["new folder in -"]);
    }

    #[gpui::test]
    fn the_toolbar_starts_a_folder_at_the_root(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        click(&view, cx, "New folder");
        assert_eq!(emitted(&log), ["new folder in -"]);
    }

    #[gpui::test]
    fn collapse_all_closes_every_folder(cx: &mut TestAppContext) {
        let entries = vec![
            Entry { path: path("daily"), is_dir: true },
            Entry { path: path("daily/a.md"), is_dir: false },
            Entry { path: path("notes"), is_dir: true },
            Entry { path: path("notes/b.md"), is_dir: false },
        ];
        let (view, cx) = open_with(entries, cx);
        let log = events(&view, cx);

        click(&view, cx, "row-0");
        // Opening `daily` pushes `notes` down one row.
        click(&view, cx, "row-2");
        assert_eq!(view.read_with(cx, |view, _| view.rows_for_test()).len(), 4);

        click(&view, cx, "Collapse all");
        assert_eq!(view.read_with(cx, |view, _| view.rows_for_test()), ["daily", "notes"]);
        assert!(emitted(&log).is_empty());
    }

    #[gpui::test]
    fn a_long_tree_draws_only_the_rows_in_view(cx: &mut TestAppContext) {
        let entries: Vec<Entry> =
            (0..10_000).map(|index| Entry { path: path(&format!("note-{index}.md")), is_dir: false }).collect();
        let (view, cx) = open_with(entries, cx);

        assert_eq!(view.read_with(cx, |view, _| view.rows_for_test().len()), 10_000);
        assert!(cx.debug_bounds("row-0").is_some());
        // Far below the last pixel of a 600 high window: not built at all.
        assert!(cx.debug_bounds("row-5000").is_none());
        assert!(cx.debug_bounds("row-9999").is_none());
    }

    #[gpui::test]
    fn escape_closes_the_menu_without_a_choice(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        right_click(&view, cx, "row-0");
        assert!(menu_open(&view, cx));

        keys(&view, cx, "escape");
        assert!(!menu_open(&view, cx));
        assert!(emitted(&log).is_empty());
    }

    #[gpui::test]
    fn a_click_elsewhere_closes_the_menu_without_a_choice(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        right_click(&view, cx, "row-0");
        assert!(menu_open(&view, cx));

        // The space below the rows: inside the sidebar, outside the menu.
        click_at(&view, cx, point(px(WIDTH / 2.0), px(HEIGHT - 80.0)));
        assert!(!menu_open(&view, cx));
        assert!(emitted(&log).is_empty());
    }

    #[gpui::test]
    fn a_rename_of_a_note_asks_for_the_new_name(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        click(&view, cx, "row-0");
        open_the_field(&view, cx, "row-1", "menu-item-9");
        assert!(!menu_open(&view, cx));
        // The field holds the stem: the extension is not the user's to retype.
        assert_eq!(renaming(&view, cx).as_deref(), Some("a"));

        type_text(&view, cx, "renamed");
        keys(&view, cx, "enter");
        assert_eq!(renaming(&view, cx), None);
        assert_eq!(emitted(&log), ["rename notes/a.md to renamed"]);
    }

    #[gpui::test]
    fn a_rename_of_a_folder_shows_its_whole_name(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        open_the_field(&view, cx, "row-0", "menu-item-7");
        // A folder name has no extension to leave out.
        assert_eq!(renaming(&view, cx).as_deref(), Some("notes"));

        keys(&view, cx, "enter");
        assert_eq!(renaming(&view, cx), None);
        assert!(emitted(&log).is_empty());
    }

    #[gpui::test]
    fn enter_asks_for_nothing_when_the_name_did_not_change(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        open_the_field(&view, cx, "row-0", "menu-item-7");
        keys(&view, cx, "enter");
        assert_eq!(renaming(&view, cx), None);

        // A name of nothing but spaces is no name at all.
        open_the_field(&view, cx, "row-0", "menu-item-7");
        keys(&view, cx, "backspace");
        type_text(&view, cx, "   ");
        keys(&view, cx, "enter");
        assert_eq!(renaming(&view, cx), None);

        assert!(emitted(&log).is_empty());
    }

    #[gpui::test]
    fn escape_and_a_click_elsewhere_leave_the_name_alone(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        open_the_field(&view, cx, "row-0", "menu-item-7");
        type_text(&view, cx, "renamed");
        keys(&view, cx, "escape");
        assert_eq!(renaming(&view, cx), None);

        open_the_field(&view, cx, "row-0", "menu-item-7");
        type_text(&view, cx, "renamed");
        click_at(&view, cx, point(px(WIDTH / 2.0), px(HEIGHT - 80.0)));
        assert_eq!(renaming(&view, cx), None);

        assert!(emitted(&log).is_empty());
    }
}

#[cfg(test)]
#[path = "settings_entry_tests.rs"]
mod settings_entry_tests;
