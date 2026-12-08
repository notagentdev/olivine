//! The Olivin desktop app.

// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod demo;

use gpui::{
    App, Application, Bounds, Context, Entity, SharedString, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, size,
};
use olivin_editor::Editor;
use olivin_graph_view::GraphView;
use olivin_ui::theme;
use olivin_whiteboard::WhiteboardView;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Note,
    Graph,
    Whiteboard,
}

struct Workspace {
    tab: Tab,
    editor: Entity<Editor>,
    graph: Entity<GraphView>,
    whiteboard: Entity<WhiteboardView>,
}

impl Workspace {
    fn new(cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| Editor::new(demo::NOTE.to_string(), cx));
        let graph = cx.new(|cx| {
            let mut view = GraphView::new(cx);
            view.set_graph(demo::graph(300), cx);
            view
        });
        let whiteboard = cx.new(|cx| WhiteboardView::new(demo::canvas(), cx));
        Self { tab: Tab::Graph, editor, graph, whiteboard }
    }

    fn tab_button(&self, tab: Tab, label: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let hover = theme.surface_hover;
        div()
            .id(SharedString::from(label))
            .px_3()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_color(if self.tab == tab { theme.accent } else { theme.text })
            .hover(move |style| style.bg(hover))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tab = tab;
                cx.notify();
            }))
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let content = match self.tab {
            Tab::Note => self.editor.clone().into_any_element(),
            Tab::Graph => self.graph.clone().into_any_element(),
            Tab::Whiteboard => self.whiteboard.clone().into_any_element(),
        };
        div()
            .flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.text)
            .text_sm()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .w(px(220.))
                    .h_full()
                    .p_2()
                    .bg(theme.surface)
                    .border_r_1()
                    .border_color(theme.border)
                    .child(self.tab_button(Tab::Note, "Note", cx))
                    .child(self.tab_button(Tab::Graph, "Graph", cx))
                    .child(self.tab_button(Tab::Whiteboard, "Whiteboard", cx)),
            )
            .child(div().flex_1().h_full().overflow_hidden().child(content))
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        olivin_ui::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1200.), px(800.)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Olivin".into()), ..Default::default() }),
            ..Default::default()
        };
        if let Err(error) = cx.open_window(options, |_, cx| cx.new(Workspace::new)) {
            eprintln!("olivin: cannot open the window: {error}");
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
