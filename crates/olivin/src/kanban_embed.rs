//! Live boards hosted by a Markdown editor.

use gpui::px;
use olivin_core::Link;
use olivin_editor::{Embed, HostView};

use super::super::Target;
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
            *answer = Embed::View(HostView { view: view.into(), height: px(360.) });
        }
    }
}

#[cfg(test)]
#[path = "kanban_embed_tests.rs"]
mod tests;
