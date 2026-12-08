//! Vault name, buttons and the file tree. Contract: `docs/contracts.md`.

use std::{cell::RefCell, collections::HashSet, ops::Range, rc::Rc};

use gpui::{
    App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Point, Render, ScrollStrategy, SharedString, Stateful, UniformListScrollHandle, WeakEntity,
    Window, canvas, div, point, prelude::*, px, uniform_list,
};
use olivin_core::VaultPath;
use olivin_editor::Editor;
use olivin_ui::theme;
use olivin_vault::Entry;

use crate::named;
use crate::tree::Tree;

const ROW_HEIGHT: f32 = 22.0;
/// Left padding per level of depth.
const INDENT: f32 = 12.0;
const PADDING: f32 = 8.0;
/// Width of the context menu, the height of one of its items and its padding.
const MENU_WIDTH: f32 = 170.0;
const MENU_ITEM_HEIGHT: f32 = 22.0;
const MENU_PADDING: f32 = 4.0;

/// What the sidebar tells the rest of the app.
#[derive(Clone, Debug)]
pub enum SidebarEvent {
    /// A file row was clicked.
    Open(VaultPath),
    NewNote,
    NewCanvas,
    OpenGraph,
    CloseVault,
    /// The user renamed a row to `name`, without the extension.
    Rename {
        from: VaultPath,
        name: String,
    },
    Delete(VaultPath),
    /// A note was asked for in this folder, `None` for the vault root.
    NewNoteIn(Option<VaultPath>),
    /// A folder was asked for in this folder, `None` for the vault root.
    NewFolderIn(Option<VaultPath>),
    AddToBoard(VaultPath),
}

/// One row on screen, owned so it can outlive the entries it was made from.
#[derive(Clone, Debug)]
struct RowInfo {
    path: VaultPath,
    name: SharedString,
    depth: usize,
    is_dir: bool,
    expanded: bool,
}

/// One entry of an open context menu, with what choosing it does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum MenuAction {
    Rename(VaultPath),
    Delete(VaultPath),
    AddToBoard(VaultPath),
    NewNote(Option<VaultPath>),
    NewFolder(Option<VaultPath>),
}

impl MenuAction {
    fn label(&self) -> &'static str {
        match self {
            Self::Rename(_) => "Rename",
            Self::Delete(_) => "Delete",
            Self::AddToBoard(_) => "Add to whiteboard",
            Self::NewNote(Some(_)) => "New note here",
            Self::NewNote(None) => "New note",
            Self::NewFolder(Some(_)) => "New folder here",
            Self::NewFolder(None) => "New folder",
        }
    }
}

/// An open context menu: the row it belongs to (`None`: the empty space below
/// the rows) and where it sits in the sidebar.
#[derive(Clone, Debug)]
struct Menu {
    target: Option<(VaultPath, bool)>,
    at: Point<Pixels>,
}

/// An open rename: the row whose name a field replaced.
struct Rename {
    path: VaultPath,
    is_dir: bool,
    editor: Entity<Editor>,
}

pub struct Sidebar {
    vault_name: SharedString,
    entries: Vec<Entry>,
    /// Which folders are open. The sidebar owns this state.
    expanded: HashSet<VaultPath>,
    /// The visible rows, built when the entries or the expanded set change and
    /// kept for every other redraw.
    rows: Rc<Vec<RowInfo>>,
    active: Option<VaultPath>,
    active_index: Option<usize>,
    scroll: UniformListScrollHandle,
    /// The sidebar's own focus, so `escape` reaches it with nothing else focused.
    focus_handle: FocusHandle,
    /// Where the sidebar was last drawn, in window coordinates.
    area: Rc<RefCell<Bounds<Pixels>>>,
    menu: Option<Menu>,
    rename: Option<Rename>,
    /// Whether a whiteboard is open, which adds a file's "Add to whiteboard".
    board_open: bool,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub fn new(vault_name: String, entries: Vec<Entry>, cx: &mut Context<Self>) -> Self {
        let mut sidebar = Self {
            vault_name: vault_name.into(),
            entries,
            expanded: HashSet::new(),
            rows: Rc::new(Vec::new()),
            active: None,
            active_index: None,
            scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            area: Rc::new(RefCell::new(Bounds::default())),
            menu: None,
            rename: None,
            board_open: false,
        };
        sidebar.refresh();
        sidebar
    }

    /// New entries for the tree, from a new scan of the vault. Keeps the
    /// expanded folders that still exist and the scroll position.
    pub fn set_entries(&mut self, entries: Vec<Entry>, cx: &mut Context<Self>) {
        keep_existing(&mut self.expanded, &entries);
        self.entries = entries;
        self.refresh();
        // A row that went away takes its menu and its rename with it.
        self.rename = self.rename.take().filter(|rename| row_index(&self.rows, &rename.path).is_some());
        self.menu = self.menu.take().filter(|menu| match &menu.target {
            Some((path, _)) => row_index(&self.rows, path).is_some(),
            None => true,
        });
        cx.notify();
    }

    /// Marks one row, opening its parent folders, and scrolls it into view.
    /// `None` clears the mark.
    pub fn set_active(&mut self, path: Option<VaultPath>, cx: &mut Context<Self>) {
        if let Some(path) = &path {
            self.expanded.extend(folders_to_open(path));
        }
        self.active = path;
        self.refresh();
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

    /// Rebuilds the visible rows. The only place that walks the tree.
    fn refresh(&mut self) {
        let tree = Tree::new(&self.entries);
        self.rows = Rc::new(
            tree.rows(&self.expanded)
                .into_iter()
                .map(|row| RowInfo {
                    path: row.path.clone(),
                    name: row.name.to_string().into(),
                    depth: row.depth,
                    is_dir: row.is_dir,
                    expanded: row.expanded,
                })
                .collect(),
        );
        self.active_index = self.active.as_ref().and_then(|path| row_index(&self.rows, path));
    }

    fn clicked(&mut self, path: &VaultPath, is_dir: bool, cx: &mut Context<Self>) {
        if is_dir {
            toggle(&mut self.expanded, path);
            self.refresh();
            cx.notify();
        } else {
            cx.emit(SidebarEvent::Open(path.clone()));
        }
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
        let items = menu_actions(target.as_ref().map(|(path, is_dir)| (path, *is_dir)), self.board_open).len();
        let at = menu_at(position, *self.area.borrow(), items);
        self.rename = None;
        self.menu = Some(Menu { target, at });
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
            "escape" if self.rename.is_some() || self.menu.is_some() => {
                let renaming = self.rename.take().is_some();
                self.menu = None;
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

    /// What choosing `action` asks the app for.
    fn choose(&mut self, action: &MenuAction, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        match action {
            MenuAction::Rename(path) => self.begin_rename(path, window, cx),
            MenuAction::Delete(path) => cx.emit(SidebarEvent::Delete(path.clone())),
            MenuAction::AddToBoard(path) => cx.emit(SidebarEvent::AddToBoard(path.clone())),
            MenuAction::NewNote(path) => cx.emit(SidebarEvent::NewNoteIn(path.clone())),
            MenuAction::NewFolder(path) => cx.emit(SidebarEvent::NewFolderIn(path.clone())),
        }
        cx.notify();
    }

    /// The open menu, drawn over everything else in the sidebar.
    fn menu_element(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let menu = self.menu.as_ref()?;
        let theme = theme(cx).clone();
        let (surface, border, text, hover) = (theme.surface, theme.border, theme.text, theme.surface_hover);
        let actions = menu_actions(menu.target.as_ref().map(|(path, is_dir)| (path, *is_dir)), self.board_open);
        let items = actions.into_iter().enumerate().map(|(index, action)| {
            let label = action.label();
            named(
                div().h(px(MENU_ITEM_HEIGHT)).px_2().flex().items_center().cursor_pointer(),
                format!("menu-item-{index}"),
            )
            .text_color(text)
            .hover(move |style| style.bg(hover))
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| this.choose(&action, window, cx)))
        });

        Some(
            named(
                div()
                    .absolute()
                    .left(menu.at.x)
                    .top(menu.at.y)
                    .w(px(MENU_WIDTH))
                    .p(px(MENU_PADDING))
                    .flex()
                    .flex_col()
                    .occlude()
                    .bg(surface)
                    .border_1()
                    .border_color(border)
                    .rounded_md(),
                "sidebar-menu",
            )
            .on_mouse_down_out(cx.listener(Self::close_menu))
            .children(items),
        )
    }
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

/// What a right click on `target` offers: `None` for the empty space below the
/// rows, otherwise the row and whether it is a folder.
fn menu_actions(target: Option<(&VaultPath, bool)>, board_open: bool) -> Vec<MenuAction> {
    match target {
        None => vec![MenuAction::NewNote(None), MenuAction::NewFolder(None)],
        Some((path, true)) => vec![
            MenuAction::NewNote(Some(path.clone())),
            MenuAction::NewFolder(Some(path.clone())),
            MenuAction::Rename(path.clone()),
            MenuAction::Delete(path.clone()),
        ],
        Some((path, false)) => {
            let mut actions = vec![MenuAction::Rename(path.clone()), MenuAction::Delete(path.clone())];
            if board_open {
                actions.push(MenuAction::AddToBoard(path.clone()));
            }
            actions
        }
    }
}

/// The height a menu of `items` items takes.
fn menu_height(items: usize) -> f32 {
    items as f32 * MENU_ITEM_HEIGHT + 2.0 * MENU_PADDING
}

/// Where a menu of `items` items opened at `position` goes, kept inside `area`
/// so it never leaves the sidebar.
fn menu_at(position: Point<Pixels>, area: Bounds<Pixels>, items: usize) -> Point<Pixels> {
    let right = (f32::from(area.size.width) - MENU_WIDTH).max(0.0);
    let bottom = (f32::from(area.size.height) - menu_height(items)).max(0.0);
    let x = (f32::from(position.x) - f32::from(area.origin.x)).clamp(0.0, right);
    let y = (f32::from(position.y) - f32::from(area.origin.y)).clamp(0.0, bottom);
    point(px(x), px(y))
}

fn button(label: &'static str, event: SidebarEvent, cx: &mut Context<Sidebar>) -> Stateful<Div> {
    let theme = theme(cx);
    let (text, hover) = (theme.text, theme.surface_hover);
    named(div().px_2().py_1().rounded_md().cursor_pointer(), label)
        .text_color(text)
        .hover(move |style| style.bg(hover))
        .child(label)
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone())))
}

impl Render for Sidebar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let (surface, border, text, muted, hover, accent) =
            (theme.surface, theme.border, theme.text, theme.text_muted, theme.surface_hover, theme.accent);
        let rows = self.rows.clone();
        let active = self.active_index;
        let scroll = self.scroll.clone();
        let sidebar = cx.entity().downgrade();
        let rename = self.rename.as_ref().and_then(|rename| {
            let index = row_index(&self.rows, &rename.path)?;
            Some((index, rename.editor.clone()))
        });
        let menu = self.menu_element(cx);
        let area = self.area.clone();

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(surface)
            .text_color(text)
            .text_sm()
            .border_r_1()
            .border_color(border)
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_down_out(cx.listener(Self::pressed_outside))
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
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .border_b_1()
                    .border_color(border)
                    .child(div().truncate().child(self.vault_name.clone()))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(button("New note", SidebarEvent::NewNote, cx))
                            .child(button("New whiteboard", SidebarEvent::NewCanvas, cx))
                            .child(button("Graph", SidebarEvent::OpenGraph, cx)),
                    )
                    .child(button("Close vault", SidebarEvent::CloseVault, cx).text_xs().text_color(muted)),
            )
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::empty_space))
                    .child(
                        // The list draws no rows without a height of its own: it is
                        // not a flex item, so nothing else gives it one.
                        uniform_list("sidebar-rows", rows.len(), move |range: Range<usize>, _, _| {
                            rows_in_range(&rows, range, active, rename.clone(), &sidebar, hover, accent)
                        })
                        .track_scroll(scroll)
                        .h_full(),
                    ),
            )
            .children(menu)
    }
}

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<RowInfo>>,
    range: Range<usize>,
    active: Option<usize>,
    rename: Option<(usize, Entity<Editor>)>,
    sidebar: &WeakEntity<Sidebar>,
    hover: Hsla,
    accent: Hsla,
) -> Vec<Stateful<Div>> {
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let path = row.path.clone();
            let right_path = row.path.clone();
            let is_dir = row.is_dir;
            let marker = row.is_dir.then(|| div().w(px(INDENT * 0.8)).child(if row.expanded { "▾" } else { "▸" }));
            let click_sidebar = sidebar.clone();
            let field = rename.as_ref().filter(|(renaming, _)| *renaming == index).map(|(_, editor)| editor.clone());
            let element = named(
                div().flex().items_center().w_full().h(px(ROW_HEIGHT)).gap_1().pr(px(PADDING)),
                format!("row-{index}"),
            )
            .pl(px(PADDING + row.depth as f32 * INDENT))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .when(active == Some(index), |row| row.text_color(accent))
            .when_some(marker, |row, marker| row.child(marker));
            let element = match field {
                Some(editor) => element.child(
                    // The field keeps the press: no row click, no focus transfer
                    // to the sidebar, which would take the field's focus away.
                    div().flex_1().h_full().child(editor).on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    }),
                ),
                None => element.child(div().flex_1().truncate().child(row.name.clone())).on_click(move |_, _, cx| {
                    click_sidebar.update(cx, |this, cx| this.clicked(&path, is_dir, cx)).ok();
                }),
            };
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
        let target = menu.target.as_ref().map(|(path, is_dir)| (path, *is_dir));
        menu_actions(target, self.board_open).iter().map(MenuAction::label).collect()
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
        Tree::new(entries)
            .rows(&expanded)
            .into_iter()
            .map(|row| RowInfo {
                path: row.path.clone(),
                name: row.name.to_string().into(),
                depth: row.depth,
                is_dir: row.is_dir,
                expanded: row.expanded,
            })
            .collect()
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
        // 4 items are 4 * 22 + 2 * 4 = 96 high, the menu 170 wide: the pointer in
        // the far corner of the window still opens it inside the sidebar.
        assert_eq!(menu_at(point(px(1000.0), px(1000.0)), area, 4), point(px(30.0), px(304.0)));
    }

    #[test]
    fn a_row_menu_lists_what_the_row_allows() {
        let folder = path("notes");
        let file = path("notes/a.md");
        let labels = |target: Option<(&VaultPath, bool)>, board_open: bool| {
            menu_actions(target, board_open).iter().map(MenuAction::label).collect::<Vec<_>>()
        };

        assert_eq!(labels(None, false), ["New note", "New folder"]);
        assert_eq!(labels(Some((&folder, true)), false), ["New note here", "New folder here", "Rename", "Delete"]);
        assert_eq!(labels(Some((&file, false)), false), ["Rename", "Delete"]);
        assert_eq!(labels(Some((&file, false)), true), ["Rename", "Delete", "Add to whiteboard"]);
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
        cx.update(|app| {
            olivin_ui::init(app);
            olivin_editor::init(app);
        });
        let (view, cx) = cx.add_window_view(|_, cx| Sidebar::new("Vault".to_owned(), entries(), cx));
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
            SidebarEvent::Open(path) => format!("open {}", path.as_str()),
            SidebarEvent::NewNote => "new note".to_owned(),
            SidebarEvent::NewCanvas => "new whiteboard".to_owned(),
            SidebarEvent::OpenGraph => "graph".to_owned(),
            SidebarEvent::CloseVault => "close vault".to_owned(),
            SidebarEvent::Rename { from, name } => format!("rename {} to {name}", from.as_str()),
            SidebarEvent::Delete(path) => format!("delete {}", path.as_str()),
            SidebarEvent::NewNoteIn(path) => format!("new note in {}", place(path)),
            SidebarEvent::NewFolderIn(path) => format!("new folder in {}", place(path)),
            SidebarEvent::AddToBoard(path) => format!("add {} to the board", path.as_str()),
        }
    }

    fn emitted(log: &Rc<RefCell<Vec<String>>>) -> Vec<String> {
        log.borrow().clone()
    }

    /// The labels of the open menu, top to bottom.
    fn labels(view: &Entity<Sidebar>, cx: &TestAppContext) -> Vec<&'static str> {
        view.read_with(cx, |view, _| {
            let Some(menu) = view.menu.as_ref() else { return Vec::new() };
            let target = menu.target.as_ref().map(|(path, is_dir)| (path, *is_dir));
            menu_actions(target, view.board_open).iter().map(MenuAction::label).collect()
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
    fn a_file_row_offers_what_a_file_allows(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        right_click(&view, cx, "row-1");
        assert_eq!(labels(&view, cx), ["Rename", "Delete"]);
        // The whiteboard is not open yet, so nothing can be added to it.
        view.update(cx, |view, cx| view.set_board_open(true, cx));
        right_click(&view, cx, "row-1");
        assert_eq!(labels(&view, cx), ["Rename", "Delete", "Add to whiteboard"]);

        click(&view, cx, "menu-item-2");
        assert!(!menu_open(&view, cx));
        assert_eq!(emitted(&log), ["add b.md to the board"]);
    }

    #[gpui::test]
    fn a_folder_row_starts_things_in_it(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        right_click(&view, cx, "row-0");
        assert_eq!(labels(&view, cx), ["New note here", "New folder here", "Rename", "Delete"]);

        click(&view, cx, "menu-item-0");
        assert!(!menu_open(&view, cx));
        assert_eq!(emitted(&log), ["new note in notes"]);
    }

    #[gpui::test]
    fn the_space_below_the_rows_starts_a_note_or_a_folder(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        right_click_at(&view, cx, point(px(WIDTH / 2.0), px(HEIGHT - 40.0)));
        assert_eq!(labels(&view, cx), ["New note", "New folder"]);

        click(&view, cx, "menu-item-1");
        assert!(!menu_open(&view, cx));
        assert_eq!(emitted(&log), ["new folder in -"]);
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

        // The header: inside the sidebar, outside the menu.
        click_at(&view, cx, point(px(WIDTH / 2.0), px(20.0)));
        assert!(!menu_open(&view, cx));
        assert!(emitted(&log).is_empty());
    }

    #[gpui::test]
    fn a_rename_of_a_note_asks_for_the_new_name(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let log = events(&view, cx);

        click(&view, cx, "row-0");
        open_the_field(&view, cx, "row-1", "menu-item-0");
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

        open_the_field(&view, cx, "row-0", "menu-item-2");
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

        open_the_field(&view, cx, "row-0", "menu-item-2");
        keys(&view, cx, "enter");
        assert_eq!(renaming(&view, cx), None);

        // A name of nothing but spaces is no name at all.
        open_the_field(&view, cx, "row-0", "menu-item-2");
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

        open_the_field(&view, cx, "row-0", "menu-item-2");
        type_text(&view, cx, "renamed");
        keys(&view, cx, "escape");
        assert_eq!(renaming(&view, cx), None);

        open_the_field(&view, cx, "row-0", "menu-item-2");
        type_text(&view, cx, "renamed");
        click_at(&view, cx, point(px(WIDTH / 2.0), px(HEIGHT - 40.0)));
        assert_eq!(renaming(&view, cx), None);

        assert!(emitted(&log).is_empty());
    }
}
