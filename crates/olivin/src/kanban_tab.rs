//! A Kanban board in a note tab (`docs/contracts.md`, "Stage 13: Kanban", "olivin: the board in a note tab").

use gpui::{AnyElement, App, AppContext, Context, Div, Entity, InteractiveElement, IntoElement, Window};
use olivin_core::{Edit, VaultPath};
use olivin_kanban::codec::{self, Indent};
use olivin_kanban::settings::{self, Map};
use olivin_kanban::{Board, BoardFormat};
use olivin_kanban_view::{KanbanEvent, KanbanView};

use super::{TabKind, Workspace};
use crate::commands::Command;

#[path = "kanban_cards.rs"]
mod cards;
#[path = "kanban_embed.rs"]
mod embed;

#[cfg(test)]
#[path = "kanban_tab_tests.rs"]
mod kanban_tab_tests;

macro_rules! commands {
    ($($action:ident, $id:literal, $title:literal;)*) => {
        mod actions { gpui::actions!(olivin, [$($action),*]); }
        pub(crate) static COMMANDS: &[Command] = &[$(Command {
            id: concat!("kanban:", $id),
            title: concat!("Kanban: ", $title),
            key: None,
            action: || Box::new(actions::$action),
        }),*];
    };
}

commands! {
    ToggleKanban, "toggle-view", "Toggle board and Markdown";
    NewKanban, "new-board", "New board";
    ConvertToKanban, "convert-to-board", "Convert empty note to board";
    AddKanbanLane, "add-lane", "Add lane";
    ArchiveKanbanCards, "archive-completed", "Archive completed cards";
    OpenKanbanSettings, "open-settings", "Open board settings";
    KanbanBoard, "view-board", "View as board";
    KanbanList, "view-list", "View as list";
    KanbanTable, "view-table", "View as table";
}

impl Workspace {
    /// The listeners of the actions of [`COMMANDS`] on the root of the workspace.
    pub(super) fn kanban_actions(root: Div, cx: &Context<Self>) -> Div {
        use actions::*;
        let root = root
            .on_action(cx.listener(|this, _: &ToggleKanban, window, cx| {
                if let Some(index) = this.active {
                    this.toggle_kanban(index, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NewKanban, window, cx| this.create_kanban(None, window, cx)))
            .on_action(cx.listener(|this, _: &ConvertToKanban, window, cx| this.convert_to_kanban(window, cx)));
        macro_rules! board_action {
            ($root:ident, $action:ty, $callback:expr) => {
                let $root = $root.on_action(cx.listener(|this, _: &$action, window, cx| {
                    if let Some(TabKind::Kanban(view)) = this.active.and_then(|i| this.tabs.get(i)).map(|tab| &tab.kind)
                    {
                        view.update(cx, |view, cx| ($callback)(view, window, cx));
                    }
                }));
            };
        }
        board_action!(root, AddKanbanLane, KanbanView::add_lane);
        board_action!(root, ArchiveKanbanCards, |view: &mut KanbanView, _, cx| view.archive_completed(cx));
        board_action!(root, OpenKanbanSettings, olivin_kanban_view::preferences::open);
        board_action!(root, KanbanBoard, |view: &mut KanbanView, window, cx| view.set_format(
            BoardFormat::Board,
            window,
            cx
        ));
        board_action!(root, KanbanList, |view: &mut KanbanView, window, cx| view.set_format(
            BoardFormat::List,
            window,
            cx
        ));
        board_action!(root, KanbanTable, |view: &mut KanbanView, window, cx| view.set_format(
            BoardFormat::Table,
            window,
            cx
        ));
        root
    }

    fn convert_to_kanban(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.active else { return };
        let Some(TabKind::Note(editor)) = self.tabs.get(index).map(|tab| &tab.kind) else { return };
        let editor = editor.clone();
        let old = editor.read(cx).text();
        if !old.trim().is_empty() {
            return self.report("Only an empty note can be converted to a board", cx);
        }
        let edit = Edit { range: 0..old.len(), text: codec::new_board() };
        if editor.update(cx, |editor, cx| editor.edit(&edit, cx)) {
            self.note_changed(index, &editor, cx);
            self.toggle_kanban(index, window, cx);
        }
    }

    /// A board view for a note whose text is a board, unless this tab shows it as Markdown (F01).
    pub(super) fn kanban_view_for(
        &mut self,
        path: &VaultPath,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<KanbanView>> {
        if !codec::is_board(text) {
            return None;
        }
        let board = codec::parse(text).map_err(|error| self.report(format!("{path}: {error}"), cx)).ok()?;
        Some(self.board_view(board, cx))
    }

    fn board_view(&self, board: Board, cx: &mut App) -> Entity<KanbanView> {
        let global = self.kanban_defaults();
        cx.new(|cx| {
            let settings = settings::resolve(&global, &board.settings);
            let mut view = KanbanView::new(board, settings, cx);
            view.set_global(global, cx);
            view
        })
    }

    fn kanban_defaults(&self) -> Map {
        self.settings.as_ref().map(|(_, settings)| settings.kanban.clone()).unwrap_or_default()
    }

    /// Subscribes to the board's events (`KanbanEvent`).
    pub(super) fn connect_kanban(&self, view: &Entity<KanbanView>, window: &mut Window, cx: &mut Context<Self>) {
        Self::observe_board(view, cx);
        cx.subscribe_in(view, window, |this, view, event: &KanbanEvent, window, cx| {
            let Some(index) = this.kanban_index(view) else { return };
            this.board_event(index, event, window, cx);
        })
        .detach();
    }

    fn observe_board(view: &Entity<KanbanView>, cx: &mut Context<Self>) {
        let mut previous = None;
        cx.observe(view, move |this, view, cx| {
            let form = view.read(cx).preferences.as_ref().map(Entity::entity_id);
            if form == previous {
                return;
            }
            previous = form;
            if form.is_some()
                && let Some(folder) = &this.session.config().templates.folder
            {
                let root = this.session.vault().root();
                let folder = folder.to_fs(root);
                let paths = this
                    .session
                    .entries()
                    .iter()
                    .filter(|entry| {
                        !entry.is_dir
                            && entry.path.kind() == olivin_core::FileKind::Note
                            && entry.path.to_fs(root).starts_with(&folder)
                    })
                    .map(|entry| entry.path.to_string())
                    .collect();
                view.update(cx, |view, cx| view.set_preference_templates(paths, cx));
            }
        })
        .detach();
    }

    fn board_event(&mut self, index: usize, event: &KanbanEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let Some(path) = tab.path().cloned() else { return };
        let TabKind::Kanban(view) = &tab.kind else { return };
        match event {
            KanbanEvent::Changed(board) => self.change_kanban(index, board, cx),
            KanbanEvent::SettingsChanged(values) => {
                let mut board = view.read(cx).board().clone();
                board.settings.clone_from(values);
                self.change_kanban(index, &board, cx);
            }
            KanbanEvent::ShowMarkdown => self.toggle_kanban(index, window, cx),
            KanbanEvent::OpenLink { target, new_tab } => self.kanban_link(&path, target, *new_tab, window, cx),
            KanbanEvent::CopyCardLink(at) => self.copy_card_link(index, &path, *at, cx),
            KanbanEvent::NewNoteFromCard(at) => self.card_note(index, &path, *at, window, cx),
            KanbanEvent::MoveToBoard(at) => self.pick_kanban(&view.clone(), path, *at, window, cx),
            KanbanEvent::SearchTag(tag) => {
                if !self.panel_shown(super::PanelKind::Search) {
                    self.show_panel(super::PanelKind::Search, window, cx);
                }
                if let Some(panel) = &self.search {
                    panel.update(cx, |panel, cx| panel.set_query(format!("tag:{tag}"), cx));
                }
            }
        }
    }

    pub(super) fn toggle_kanban(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let Some(path) = tab.path().cloned() else { return };
        match &tab.kind {
            TabKind::Kanban(_) => {
                let Some(source) = tab.kanban_source.clone() else { return };
                source.update(cx, |editor, cx| {
                    editor.set_code_font(self.code_family(), cx);
                    editor.set_mode(self.editor_mode, cx);
                    editor.set_options(self.editor_options, cx);
                    editor.set_scale(self.note_scale(), cx);
                    editor.set_properties_hidden(self.properties_hidden, cx);
                    editor.set_tab_width(self.indent_visual_width, cx);
                    editor.set_strict_line_breaks(self.strict_line_breaks, cx);
                    editor.set_html_paste(self.html_source(cx), cx);
                    editor.set_vim_keys(self.vim_keys, cx);
                });
                if let Some(tab) = self.tabs.get_mut(index) {
                    tab.kind = TabKind::Note(source);
                    tab.kanban_source = None;
                }
                self.sync_inline_title(index, cx);
                self.connect_note_bases(index, window, cx);
                self.connect_note_tasks(index, cx);
                self.show_embeds(index, cx);
            }
            TabKind::Note(source) => {
                let source = source.clone();
                let text = source.read(cx).text().to_owned();
                let Some(view) = self.kanban_view_for(&path, &text, window, cx) else { return };
                if let Some(tab) = self.tabs.get_mut(index) {
                    tab.kind = TabKind::Kanban(view);
                    tab.kanban_source = Some(source);
                }
                self.connect_view(index, window, cx);
            }
            _ => return,
        }
        self.focus_active(window, cx);
        self.refresh(cx);
    }

    fn kanban_index(&self, view: &Entity<KanbanView>) -> Option<usize> {
        self.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Kanban(other) if view == other))
    }

    fn kanban_indent(&self) -> Indent {
        if self.editor_options.indent_with_tabs { Indent::Tab } else { Indent::Spaces }
    }

    fn change_kanban(&mut self, index: usize, board: &Board, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let Some(source) = tab.kanban_source.clone() else { return };
        let old = source.read(cx).text();
        if let Err(error) = codec::parse(old) {
            return self.report(format!("Cannot save board: {error}"), cx);
        }
        let text = codec::write(board, self.kanban_indent());
        if old == text {
            return;
        }
        let target = tab.target.clone();
        let edit = Edit { range: 0..old.len(), text };
        if !source.update(cx, |editor, cx| editor.edit(&edit, cx)) {
            return;
        }
        let global = self.kanban_defaults();
        for tab in self.tabs.iter().filter(|tab| tab.target == target) {
            if let TabKind::Kanban(view) = &tab.kind {
                if let Some(peer) = &tab.kanban_source
                    && peer != &source
                {
                    peer.update(cx, |editor, cx| editor.set_text(edit.text.clone(), cx));
                }
                apply_board(view, board, &global, cx);
            }
        }
        self.note_changed(index, &source, cx);
    }

    /// Makes an edit from outside of the board, such as one in an embed, in the note `path` that a tab shows as a
    /// board. `None` without such a tab; false when its text is not `expected`.
    pub(super) fn edit_kanban_source(
        &mut self,
        path: &VaultPath,
        expected: &str,
        edit: &Edit,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let (index, source) = self.tabs.iter().enumerate().find_map(|(index, tab)| {
            let source = tab.kanban_source.as_ref().filter(|_| tab.path() == Some(path))?;
            Some((index, source.clone()))
        })?;
        if source.read(cx).text() != expected || !source.update(cx, |editor, cx| editor.edit(edit, cx)) {
            return Some(false);
        }
        let text = source.read(cx).text().to_owned();
        self.sync_kanban_copies(path, &text, cx);
        self.note_changed(index, &source, cx);
        Some(true)
    }

    /// The global Kanban settings changed or were read (`Settings::kanban`).
    pub(super) fn kanban_settings_changed(&mut self, cx: &mut Context<Self>) {
        let global = self.kanban_defaults();
        for tab in &self.tabs {
            if let TabKind::Kanban(view) = &tab.kind {
                view.update(cx, |view, cx| {
                    view.set_global(global.clone(), cx);
                    view.set_settings(settings::resolve(&global, &view.board().settings), cx);
                });
            }
        }
    }

    /// The note changed on disk while its tab showed the board without unsaved edits.
    pub(super) fn reload_kanban(
        &mut self,
        _view: &Entity<KanbanView>,
        path: &VaultPath,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        self.reload_note_copies(path, text, cx);
        self.sync_kanban_copies(path, text, cx);
    }

    pub(super) fn sync_kanban_copies(&mut self, path: &VaultPath, text: &str, cx: &mut Context<Self>) {
        let parsed = codec::parse(text);
        let global = self.kanban_defaults();
        for tab in self.tabs.iter_mut().filter(|tab| tab.path() == Some(path)) {
            if let TabKind::Kanban(view) = &tab.kind {
                // The same text again would drop the undo steps.
                if let Some(source) = tab.kanban_source.as_ref().filter(|source| source.read(cx).text() != text) {
                    source.update(cx, |editor, cx| editor.set_text(text.to_owned(), cx));
                }
                if let Ok(board) = &parsed {
                    apply_board(view, board, &global, cx);
                }
            }
        }
        if let Err(error) = parsed {
            self.report(format!("{path}: {error}"), cx);
        }
    }
}

fn apply_board(view: &Entity<KanbanView>, board: &Board, global: &Map, cx: &mut App) {
    view.update(cx, |view, cx| {
        if view.board() != board {
            view.set_board(board.clone(), cx);
        }
        view.set_settings(settings::resolve(global, &board.settings), cx);
    });
}

/// The text a board tab saves.
pub(super) fn text(view: &Entity<KanbanView>, cx: &App) -> String {
    codec::write(view.read(cx).board(), Indent::Spaces)
}

/// The body of a board tab.
pub(super) fn document(view: &Entity<KanbanView>, _cx: &App) -> AnyElement {
    view.clone().into_any_element()
}
