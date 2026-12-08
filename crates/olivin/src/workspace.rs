//! An open vault on screen: sidebar, tabs, status bar. Contract: `docs/contracts.md`.
//!
//! A stand-in for now: the vault's name and shape above, its graph below. The
//! inside changes in the next task; the public API stays.

use std::time::Instant;

use gpui::{Context, Entity, EventEmitter, IntoElement, Render, Window, div, prelude::*};
use olivin_core::{FileKind, VaultPath};
use olivin_graph_view::GraphView;
use olivin_index::GraphOptions;
use olivin_ui::theme;

use crate::Session;

pub enum WorkspaceEvent {
    /// The user wants to leave this vault.
    CloseVault,
}

/// An open vault on screen.
pub struct Workspace {
    session: Session,
    warnings: Vec<String>,
    graph: Entity<GraphView>,
}

impl EventEmitter<WorkspaceEvent> for Workspace {}

impl Workspace {
    pub fn new(session: Session, warnings: Vec<String>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let graph = cx.new(|cx| {
            let started = Instant::now();
            let graph = session.graph(&GraphOptions::default());
            if std::env::var_os("OLIVIN_PERF").is_some() {
                eprintln!(
                    "olivin perf: graph in {:?}, {} nodes, {} edges",
                    started.elapsed(),
                    graph.nodes.len(),
                    graph.edges.len()
                );
            }
            let mut view = GraphView::new(cx);
            view.set_graph(graph, cx);
            view
        });
        Self { session, warnings, graph }
    }

    /// Opens a note or canvas in a tab. Not this task: the workspace is a stand-in.
    pub fn open_path(&mut self, _path: &VaultPath, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// Shows the graph. It is already on screen in the stand-in.
    pub fn open_graph(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// Writes every unsaved tab now. Nothing can be unsaved yet.
    pub fn save_all(&mut self, _cx: &mut Context<Self>) {}

    fn note_count(&self) -> usize {
        self.session.entries().iter().filter(|entry| !entry.is_dir && entry.path.kind() == FileKind::Note).count()
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let hover = theme.surface_hover;
        let name = self.session.vault().name();
        let notes = self.note_count();

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.background)
            .text_color(theme.text)
            .text_sm()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .bg(theme.surface)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().child(name))
                    .child(div().text_color(theme.text_muted).child(format!("{notes} notes")))
                    .children(
                        self.warnings
                            .first()
                            .map(|warning| div().flex_1().text_color(theme.text_muted).child(warning.clone())),
                    )
                    .child(
                        div()
                            .id("close vault")
                            .ml_auto()
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover))
                            .child("Close vault")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(WorkspaceEvent::CloseVault))),
                    ),
            )
            .child(div().flex_1().overflow_hidden().child(self.graph.clone()))
    }
}
