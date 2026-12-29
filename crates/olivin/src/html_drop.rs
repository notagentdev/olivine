//! An opt-in external selection drop target for the active note.

use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Entity, IntoElement, Render, Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use olivin_editor::Editor;
use olivin_web_view::{HtmlDrop, HtmlDropEvent};

use super::{TabKind, Workspace};

struct DropWindow {
    surface: Entity<HtmlDrop>,
}

#[cfg(test)]
mod tests {
    use super::{DropWindow, Workspace};
    use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};
    use crate::{keys, root::Launch};
    use gpui::{AnyWindowHandle, Entity, TestAppContext, VisualTestContext, px, size};
    use olivin_web_view::{HtmlDrop, HtmlDropEvent};
    use std::rc::Rc;

    fn setup(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, &mut VisualTestContext) {
        let fixture = Fixture::new(&[("a.md", "note")]);
        let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
        let (root, cx) = start(cx, &fixture, launch);
        cx.simulate_resize(size(px(1000.), px(700.)));
        repaint(cx);
        let workspace = workspace(cx, &root);
        (fixture, workspace, cx)
    }

    fn open_drop(cx: &mut VisualTestContext) -> (AnyWindowHandle, Entity<HtmlDrop>) {
        let before = cx.read(|app| app.windows());
        cx.dispatch_action(keys::DropHtmlSelection);
        repaint(cx);
        let window =
            cx.read(|app| app.windows()).into_iter().find(|window| !before.contains(window)).expect("drop window");
        let surface = cx.read(|app| {
            window
                .downcast::<DropWindow>()
                .expect("drop root")
                .entity(app)
                .expect("drop entity")
                .read(app)
                .surface
                .clone()
        });
        (window, surface)
    }

    #[gpui::test]
    fn command_and_synthetic_drop_insert_markdown_and_close_window(cx: &mut TestAppContext) {
        let (_fixture, ws, cx) = setup(cx);
        let editor = ws.read_with(cx, |ws, _| ws.note_for_test().expect("note").clone());
        editor.update(cx, |editor, cx| editor.set_html_paste(Some(Rc::new(|| None)), cx));
        let (window, surface) = open_drop(cx);
        surface.update(cx, |_, cx| {
            cx.emit(HtmlDropEvent::Html { html: "<strong>chosen</strong>".into(), text: "chosen".into() })
        });
        cx.run_until_parked();
        repaint(cx);
        assert_eq!(text(cx, &ws).as_deref(), Some("**chosen**note"));
        assert!(!cx.read(|app| app.windows()).contains(&window));
    }

    #[gpui::test]
    fn synthetic_drop_ignores_changed_and_closed_notes(cx: &mut TestAppContext) {
        let (_fixture, ws, cx) = setup(cx);
        let (window, surface) = open_drop(cx);
        let editor = ws.read_with(cx, |ws, _| ws.note_for_test().expect("note").clone());
        editor.update(cx, |editor, cx| editor.insert("x", cx));
        surface.update(cx, |_, cx| cx.emit(HtmlDropEvent::Text("bad".into())));
        cx.run_until_parked();
        assert!(!editor.read_with(cx, |editor, _| editor.text().contains("bad")));
        assert!(!cx.read(|app| app.windows()).contains(&window));
        let (_window, surface) = open_drop(cx);
        cx.dispatch_action(keys::CloseTab);
        repaint(cx);
        surface.update(cx, |_, cx| cx.emit(HtmlDropEvent::Text("bad".into())));
        cx.run_until_parked();
        assert!(!editor.read_with(cx, |editor, _| editor.text().contains("bad")));
    }
}

impl DropWindow {
    fn new(
        workspace: Entity<Workspace>,
        editor: Entity<Editor>,
        version: u64,
        selection: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let owner = workspace.downgrade();
        let editor_id = editor.entity_id();
        let editor = editor.downgrade();
        let surface = cx.new(|cx| HtmlDrop::new(window, cx));
        cx.subscribe_in(&surface, window, move |_, _, event: &HtmlDropEvent, window, cx| {
            let (html, text) = match event {
                HtmlDropEvent::Html { html, text } => (Some(html.clone()), text.clone()),
                HtmlDropEvent::Text(text) => (None, text.clone()),
            };
            let owner = owner.clone();
            let valid = Rc::new(move |cx: &App| {
                owner.upgrade().is_some_and(|workspace| {
                    workspace
                        .read(cx)
                        .tabs
                        .iter()
                        .any(|tab| matches!(&tab.kind, TabKind::Note(note) if note.entity_id() == editor_id))
                })
            });
            let valid_now = valid(cx);
            if valid_now {
                editor
                    .update(cx, |editor, cx| {
                        editor.paste_external_selection(html, text, version, selection.clone(), valid, cx);
                    })
                    .ok();
            }
            window.remove_window();
        })
        .detach();
        surface.update(cx, |surface, cx| surface.set_placed(true, false, cx));
        Self { surface }
    }
}

impl Render for DropWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.surface.clone())
    }
}

impl Workspace {
    pub(super) fn open_html_drop(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self
            .active
            .and_then(|index| self.tabs.get(index))
            .and_then(|tab| if let TabKind::Note(editor) = &tab.kind { Some(editor.clone()) } else { None })
        else {
            return;
        };
        let version = editor.read(cx).text_version();
        let selection = editor.read(cx).selection();
        let workspace = cx.entity();
        cx.defer(move |cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(500.), px(300.)), cx))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Drop formatted selection".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            if let Err(error) = cx.open_window(options, move |window, cx| {
                cx.new(|cx| DropWindow::new(workspace, editor, version, selection, window, cx))
            }) {
                eprintln!("Cannot open selection drop window: {error}");
            }
        });
    }
}
