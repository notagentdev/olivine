//! Live boards hosted by a Markdown editor.

use gpui::{AnyView, Render, WeakEntity, div, prelude::*, px};
use olivin_core::Link;
use olivin_editor::{Embed, HostView};
use olivin_task_view::{TaskEvent, TaskRef};
use olivin_tasks::{Status, StatusType, query};
use olivin_ui::theme;
use std::collections::HashSet;

use super::super::{Target, task_state::TaskState, task_tab::index};
use super::*;

impl Workspace {
    pub(in crate::workspace) fn refresh_kanban_embeds(
        &self,
        index: usize,
        embeds: &mut [(Link, Embed)],
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self.tabs.get(index).and_then(|tab| tab.path()) else { return };
        for (link, answer) in embeds {
            let Embed::Note { text, .. } = answer else { continue };
            if link.heading.is_some() || !codec::is_board(text) {
                continue;
            }
            let Ok(board) = codec::parse(text) else { continue };
            let Some(path) = self.session.index().resolve(link.target.trim(), from).cloned() else { continue };
            let view = self.board_view(board, cx);
            Self::observe_board(&view, cx);
            let mut original = std::mem::take(text);
            let workspace = cx.weak_entity();
            let window = self.window;
            App::subscribe(cx, &view, move |view, event: &KanbanEvent, cx| {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = workspace.update(cx, |ws, cx| {
                        if let KanbanEvent::OpenLink { target, new_tab } = event {
                            return ws.kanban_link(&path, target, *new_tab, window, cx);
                        }
                        if !ws.note_text(&path, cx).is_ok_and(|text| text == original) {
                            return ws.report(format!("{path} changed; refresh and try again"), cx);
                        }
                        let mut updated;
                        let board = match event {
                            KanbanEvent::Changed(board) => board,
                            KanbanEvent::SettingsChanged(values) => {
                                updated = view.read(cx).board().clone();
                                updated.settings.clone_from(values);
                                &updated
                            }
                            _ => {
                                // Card commands and Show Markdown need the board's own tab.
                                ws.open_path(&path, window, cx);
                                if let Some(i) = ws.tab_of(&Target::File(path.clone())) {
                                    ws.board_event(i, event, window, cx);
                                }
                                return;
                            }
                        };
                        let text = codec::write(board, ws.kanban_indent());
                        if let Some(i) =
                            ws.tabs.iter().position(|tab| tab.path() == Some(&path) && tab.kanban_source.is_some())
                        {
                            ws.change_kanban(i, board, cx);
                        } else {
                            let edit = Edit { range: 0..original.len(), text: text.clone() };
                            ws.edit_passage(&path, original.clone(), &edit, cx);
                        }
                        original = text;
                        apply_board(&view, board, &ws.kanban_defaults(), cx);
                    });
                });
            })
            .detach();
            *answer = Embed::View(HostView { view: view.into(), height: LEAST_HEIGHT, fit: Some(LEAST_HEIGHT) });
        }
    }
}

/// The menus of a board are drawn inside of it and need this room.
const LEAST_HEIGHT: gpui::Pixels = px(360.);

struct QueryBoard {
    workspace: WeakEntity<Workspace>,
    scroll: gpui::ScrollHandle,
    lanes: Vec<(Status, Vec<QueryCard>, gpui::ScrollHandle)>,
    error: Option<String>,
}

#[derive(Clone)]
struct QueryCard {
    title: String,
    source: TaskRef,
    kind: StatusType,
}

impl TaskState {
    pub(in crate::workspace) fn query_board(
        &self,
        source: &str,
        file: Option<(&VaultPath, &str)>,
        cx: &mut Context<Workspace>,
    ) -> AnyView {
        let mut defaults = self.defaults.clone();
        defaults.today = chrono::Local::now().date_naive();
        if let Some((path, text)) = file {
            defaults.file = Some(path.clone());
            defaults.properties = index::properties(text);
        }
        let mut board = QueryBoard {
            workspace: cx.weak_entity(),
            scroll: gpui::ScrollHandle::new(),
            lanes: Vec::new(),
            error: None,
        };
        match query::parse(source, &defaults) {
            Ok(query) => board.populate(self, query),
            Err(errors) => board.error = Some(query::diagnostics(&errors)),
        }
        cx.new(|_| board).into()
    }
}

impl QueryBoard {
    fn populate(&mut self, tasks: &TaskState, query: query::Query) {
        use StatusType::*;
        for kind in [Todo, InProgress, OnHold, Done, Cancelled] {
            if let Some(status) = tasks.statuses.statuses.iter().find(|status| status.kind == kind) {
                self.lanes.push((status.clone(), Vec::new(), gpui::ScrollHandle::new()));
            }
        }
        // Grouping (e.g. by tags) can return a source line more than once.
        let mut seen = HashSet::new();
        let result = query.run(&tasks.index.items, &tasks.query_context());
        for row in result.groups.into_iter().flat_map(|group| group.rows) {
            let item = row.item;
            if item.list_item || !seen.insert((&item.path, item.line)) {
                continue;
            }
            let kind = tasks.statuses.kind(item.task.status);
            if let Some((_, cards, _)) = self.lanes.iter_mut().find(|(status, ..)| status.kind == kind) {
                cards.push(QueryCard {
                    title: item.task.description.clone(),
                    source: TaskRef { path: item.path.clone(), line: item.line, text: item.markdown.clone() },
                    kind,
                });
            }
        }
    }

    fn send(&self, event: TaskEvent, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.workspace.update(cx, |ws, cx| ws.task_event(event, window, cx));
    }
}

impl Render for QueryCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().bg(theme(cx).surface).p_2().child(self.title.clone())
    }
}

impl Render for QueryBoard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx);
        let mut board = div()
            .id("query-board")
            .size_full()
            .flex()
            .gap_2()
            .overflow_x_scroll()
            .map(|mut board| {
                // The wheel up and down scrolls the note, not the lanes.
                board.style().restrict_scroll_to_axis = Some(true);
                board
            })
            .track_scroll(&self.scroll)
            .text_color(colors.text);
        if let Some(error) = &self.error {
            board = board.text_color(colors.error).child(error.clone());
        }
        for (i, (status, cards, scroll)) in self.lanes.iter().enumerate() {
            let kind = status.kind;
            let symbol = status.symbol;
            let mut lane = div()
                .id(("lane", i))
                .debug_selector(|| format!("query-lane-{kind:?}"))
                .size_full()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .rounded_md()
                .bg(colors.surface)
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(status.name.clone())
                .on_drop(cx.listener(move |this, card: &QueryCard, window, cx| {
                    if card.kind != kind {
                        this.send(TaskEvent::SetStatus(card.source.clone(), symbol), window, cx);
                    }
                }));
            for (j, card) in cards.iter().enumerate() {
                let path = card.source.path.clone();
                let line = card.source.line;
                lane = lane.child(
                    div()
                        .id(("card", j))
                        .debug_selector(|| format!("query-card-{path}-{line}"))
                        .flex_none()
                        .p_2()
                        .rounded_md()
                        .bg(colors.background)
                        .cursor_pointer()
                        .child(card.title.clone())
                        .on_drag(card.clone(), |card, _, _, cx| cx.new(|_| card.clone()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.send(
                                TaskEvent::Open { path: path.clone(), line: Some(line), new_tab: false },
                                window,
                                cx,
                            );
                        })),
                );
            }
            board =
                board.child(div().relative().w(px(186.)).h_full().flex_none().child(lane).child(olivin_ui::scrollbar(
                    ("query-lane-bar", i),
                    gpui::Axis::Vertical,
                    scroll,
                )));
        }
        div().relative().size_full().child(board).child(olivin_ui::scrollbar(
            "query-board-bar",
            gpui::Axis::Horizontal,
            &self.scroll,
        ))
    }
}

#[cfg(test)]
#[path = "kanban_embed_tests.rs"]
mod tests;
