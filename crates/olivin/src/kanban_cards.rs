//! Card actions that need the vault rather than just the board model.

use gpui::{AppContext, ClipboardItem, Context, Entity, Focusable, Window};
use olivin_core::{FileKind, Link, LinkKind, VaultPath};
use olivin_index::NewLink;
use olivin_kanban::{
    Board, codec,
    ops::{self, Address},
};
use olivin_kanban_view::KanbanView;

use super::super::{LinkAction, TabKind, Target, Workspace, link_action};
use crate::switcher::{Switcher, SwitcherEvent};

impl Workspace {
    pub(super) fn kanban_link(
        &mut self,
        from: &VaultPath,
        target: &str,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target.contains("://") || target.starts_with("mailto:") {
            return self.open_note_url(target, window, cx);
        }
        let (target, heading) =
            target.split_once('#').map_or((target, None), |(path, part)| (path, Some(part.to_owned())));
        let link =
            Link { kind: LinkKind::Wiki, target: target.into(), heading, alias: None, embed: false, range: 0..0 };
        if new_tab && let LinkAction::Open(path) = link_action(self.session.index(), from, &link) {
            self.open_menu_tab(&path, window, cx);
        } else {
            self.follow_note_link(from, &link, window, cx);
        }
    }

    pub(super) fn copy_card_link(&mut self, index: usize, path: &VaultPath, at: Address, cx: &mut Context<Self>) {
        let Some(TabKind::Kanban(view)) = self.tabs.get(index).map(|tab| &tab.kind) else { return };
        let mut board = view.read(cx).board().clone();
        let id = match ops::ensure_block_id(&mut board, at) {
            Ok(id) => id,
            Err(error) => return self.report(error.to_string(), cx),
        };
        if view.read(cx).board() != &board {
            self.change_kanban(index, &board, cx);
        }
        let heading = format!("^{id}");
        let link = NewLink { heading: Some(&heading), ..self.clipboard_link() };
        let text = self.session.index().link_markup(path, path, &link);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    pub(super) fn card_note(
        &mut self,
        index: usize,
        from: &VaultPath,
        at: Address,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(TabKind::Kanban(view)) = self.tabs.get(index).map(|tab| &tab.kind) else { return };
        let mut board = view.read(cx).board().clone();
        let Some(card) = board.lanes.get(at.0).and_then(|lane| lane.cards.get(at.1)) else { return };
        let title = ops::note_title(card);
        let title = if title.is_empty() { "Untitled" } else { &title };
        let settings = view.read(cx).settings();
        let folder = match settings.new_note_folder.trim() {
            "" if matches!(self.session.config().new_notes, olivin_vault::NewNotePlace::SameFolder) => from.parent(),
            "" => self.configured_note_folder(),
            name => match VaultPath::new(name) {
                Some(path) => Some(path),
                None => return self.report("Invalid Kanban note folder", cx),
            },
        };
        let mut text = String::new();
        let template = settings.new_note_template.trim();
        if !template.is_empty() {
            let Some(path) = VaultPath::new(template) else { return self.report("Invalid Kanban template path", cx) };
            match self.note_text(&path, cx) {
                Ok(template) => {
                    text = olivin_vault::fill(&template, title, &olivin_vault::now(), &self.session.config().templates)
                }
                Err(error) => return self.report(format!("{path}: {error}"), cx),
            }
        }
        let (path, change) = match self.session.create_numbered(folder.as_ref(), title, "md", &text) {
            Ok(created) => created,
            Err(error) => return self.report(error.to_string(), cx),
        };
        self.wrote_file(&path, &text, cx);
        self.changed(change, cx);
        let link = self.session.index().link_markup(&path, from, &self.new_link());
        if let Err(error) = ops::link_note(&mut board, at, &link) {
            return self.report(error.to_string(), cx);
        }
        self.change_kanban(index, &board, cx);
        self.opened_in(path, true, cx, window);
    }

    pub(super) fn pick_kanban(
        &mut self,
        view: &Entity<KanbanView>,
        from: VaultPath,
        at: Address,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let candidates: Vec<_> = self
            .session
            .entries()
            .iter()
            .filter(|entry| !entry.is_dir && entry.path != from && entry.path.kind() == FileKind::Note)
            .map(|entry| entry.path.clone())
            .collect();
        let root = self.session.vault().root().to_path_buf();
        let view = view.clone();
        let original = view.read(cx).board().clone();
        cx.spawn_in(window, async move |this, cx| {
            let paths = cx
                .background_executor()
                .spawn(async move {
                    candidates
                        .into_iter()
                        .filter(|path| {
                            std::fs::read_to_string(path.to_fs(&root)).is_ok_and(|text| codec::is_board(&text))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.kanban_index(&view) != this.active || this.switcher.is_some() {
                    return;
                }
                if paths.is_empty() {
                    return this.report("No other Kanban boards found", cx);
                }
                let picker = cx.new(Switcher::boards);
                cx.subscribe_in(&picker, window, move |this, picker, event: &SwitcherEvent, window, cx| match event {
                    SwitcherEvent::Query(query) => {
                        let query = query.to_lowercase();
                        let rows = paths
                            .iter()
                            .filter(|path| path.as_str().to_lowercase().contains(&query))
                            .map(|path| crate::FileMatch { path: path.clone(), positions: Vec::new() })
                            .collect();
                        picker.update(cx, |picker, cx| picker.set_matches(rows, cx));
                    }
                    SwitcherEvent::Open(path) | SwitcherEvent::OpenRight(path) => {
                        this.dismiss_modal(window, cx);
                        if let Err(error) = this.transfer_card(&view, &original, at, path, cx) {
                            this.report(error, cx);
                        }
                    }
                    SwitcherEvent::Dismiss | SwitcherEvent::Create(_) => this.dismiss_modal(window, cx),
                })
                .detach();
                window.focus(&picker.focus_handle(cx));
                this.switcher = Some(picker);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // Copy first: a failed destination save must never remove the original card.
    fn transfer_card(
        &mut self,
        view: &Entity<KanbanView>,
        original: &Board,
        at: Address,
        path: &VaultPath,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let index = self.kanban_index(view).ok_or("Board closed")?;
        let tab = self.tabs.get(index).ok_or("Board closed")?;
        if tab.path() == Some(path)
            || view.read(cx).board() != original
            || tab.kanban_source.as_ref().is_none_or(|editor| codec::parse(editor.read(cx).text()).is_err())
        {
            return Err("The source board changed; retry the move".into());
        }
        let target = self.index_of(&Target::File(path.clone()));
        if target.and_then(|i| self.tabs.get(i)).is_some_and(|tab| tab.save.dirty)
            || self.pending_passage_base(path).is_some()
        {
            return Err(format!("Save {path} before moving a card there"));
        }
        let old = self.session.vault().read(path).map_err(|error| error.to_string())?;
        let mut destination = codec::parse(&old).map_err(|error| error.to_string())?;
        if destination.lanes.is_empty() {
            ops::add_lane(&mut destination, "Todo".into(), false);
        }
        let mut source = original.clone();
        ops::transfer_card(&mut source, at, &mut destination, (0, 0)).map_err(|error| error.to_string())?;
        let text = codec::write(&destination, self.kanban_indent());
        let result = self.write_tab(path, Some(&old), &text, cx)?;
        if let Some(target) = target {
            self.reload(target, path, &text, cx);
        }
        self.saved_document(path.clone(), text, result, cx);
        self.change_kanban(index, &source, cx);
        self.save(index, cx);
        Ok(())
    }
}
