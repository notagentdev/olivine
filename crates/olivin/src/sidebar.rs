//! Vault name, buttons and the file tree. Contract: `docs/contracts.md`.

use std::{collections::HashSet, ops::Range, rc::Rc};

use gpui::{
    Context, Div, EventEmitter, Hsla, Render, ScrollStrategy, SharedString, Stateful, UniformListScrollHandle,
    WeakEntity, Window, div, prelude::*, px, uniform_list,
};
use olivin_core::VaultPath;
use olivin_ui::theme;
use olivin_vault::Entry;

use crate::named;
use crate::tree::Tree;

const ROW_HEIGHT: f32 = 22.0;
/// Left padding per level of depth.
const INDENT: f32 = 12.0;
const PADDING: f32 = 8.0;

/// What the sidebar tells the rest of the app.
#[derive(Clone, Debug)]
pub enum SidebarEvent {
    /// A file row was clicked.
    Open(VaultPath),
    NewNote,
    NewCanvas,
    OpenGraph,
    CloseVault,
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
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub fn new(vault_name: String, entries: Vec<Entry>, _cx: &mut Context<Self>) -> Self {
        let mut sidebar = Self {
            vault_name: vault_name.into(),
            entries,
            expanded: HashSet::new(),
            rows: Rc::new(Vec::new()),
            active: None,
            active_index: None,
            scroll: UniformListScrollHandle::new(),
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
                div().flex_1().overflow_hidden().child(
                    // The list draws no rows without a height of its own: it is
                    // not a flex item, so nothing else gives it one.
                    uniform_list("sidebar-rows", rows.len(), move |range: Range<usize>, _, _| {
                        rows_in_range(&rows, range, active, &sidebar, hover, accent)
                    })
                    .track_scroll(scroll)
                    .h_full(),
                ),
            )
    }
}

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<RowInfo>>,
    range: Range<usize>,
    active: Option<usize>,
    sidebar: &WeakEntity<Sidebar>,
    hover: Hsla,
    accent: Hsla,
) -> Vec<Stateful<Div>> {
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let path = row.path.clone();
            let is_dir = row.is_dir;
            let marker = row.is_dir.then(|| div().w(px(INDENT * 0.8)).child(if row.expanded { "▾" } else { "▸" }));
            let sidebar = sidebar.clone();
            Some(
                named(
                    div().flex().items_center().w_full().h(px(ROW_HEIGHT)).gap_1().pr(px(PADDING)),
                    format!("row-{index}"),
                )
                .pl(px(PADDING + row.depth as f32 * INDENT))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .when(active == Some(index), |row| row.text_color(accent))
                .when_some(marker, |row, marker| row.child(marker))
                .child(div().flex_1().truncate().child(row.name.clone()))
                .on_click(move |_, _, cx| {
                    sidebar.update(cx, |this, cx| this.clicked(&path, is_dir, cx)).ok();
                }),
            )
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
}

#[cfg(test)]
mod tests {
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
}
