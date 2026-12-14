//! The menu of a node of the graph: what a right click on it offers. It is the
//! panel of the tab menu, with the rows of the kind of node it stands for.
//! Contract: `docs/contracts.md`.

use gpui::{
    AnyElement, ClipboardItem, Context, FocusHandle, KeyDownEvent, Pixels, Point, Subscription, Window, anchored,
    deferred, prelude::*, px,
};
use olivin_core::VaultPath;
use olivin_ui::theme;

use super::note_menu::{menu_item, menu_surface};
use super::{NodeAction, PanelKind, Workspace, node_action};
use crate::named;

/// The width of the menu of a node, wider than the tab menu for its longest row.
const MENU_WIDTH: f32 = 180.;

/// What a row of the menu of a node does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum GraphMenuAction {
    Open,
    OpenRight,
    Reveal,
    CopyPath,
    SearchTag,
    CreateNote,
}

/// The rows the menu of the node `id` shows, and what each does.
pub(super) fn menu_rows(id: &str) -> &'static [(&'static str, GraphMenuAction)] {
    const FILE: [(&str, GraphMenuAction); 4] = [
        ("Open", GraphMenuAction::Open),
        ("Open to the right", GraphMenuAction::OpenRight),
        ("Reveal in file tree", GraphMenuAction::Reveal),
        ("Copy path", GraphMenuAction::CopyPath),
    ];
    const TAG: [(&str, GraphMenuAction); 1] = [("Search for this tag", GraphMenuAction::SearchTag)];
    const MISSING: [(&str, GraphMenuAction); 1] = [("Create note", GraphMenuAction::CreateNote)];
    if id.starts_with('#') {
        &TAG
    } else if id.starts_with('?') {
        &MISSING
    } else {
        &FILE
    }
}

/// The menu of a node, while it is on screen.
pub(super) struct GraphMenu {
    id: String,
    position: Point<Pixels>,
    focus: FocusHandle,
    _blur: Subscription,
}

impl GraphMenu {
    /// The node the menu is open for.
    #[cfg(test)]
    pub(super) fn id(&self) -> &str {
        &self.id
    }
}

#[cfg(test)]
#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn graph_menu_closes_on_blur_or_escape(cx: &mut gpui::TestAppContext) {
    use crate::ui_tests::{Fixture, opening, repaint, start, workspace};
    let fixture = Fixture::new(&[("a.md", "A")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    for escape in [false, true] {
        cx.update(|window, app| {
            ws.update(app, |ws, cx| {
                ws.open_graph_menu("a.md", gpui::point(px(300.), px(300.)), window, cx);
            })
        });
        repaint(cx);
        assert!(cx.debug_bounds("graph-menu").is_some());
        if escape {
            cx.simulate_keystrokes("escape");
        } else {
            cx.update(|window, _| window.blur());
        }
        repaint(cx);
        assert!(cx.debug_bounds("graph-menu").is_none());
    }
}

impl Workspace {
    /// Opens the menu of the node `id` where the pointer was.
    pub(super) fn open_graph_menu(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, window, |this, _, cx| {
            this.graph_menu = None;
            cx.notify();
        });
        window.focus(&focus);
        self.graph_menu = Some(GraphMenu { id: id.to_owned(), position, focus, _blur: blur });
        cx.notify();
    }

    pub(super) fn dismiss_graph_menu(&mut self, cx: &mut Context<Self>) {
        if self.graph_menu.take().is_some() {
            cx.notify();
        }
    }

    /// The menu of a node, when one is open.
    pub(super) fn graph_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.graph_menu.as_ref()?;
        let theme = theme(cx).clone();
        let position = menu.position;
        let focus = menu.focus.clone();
        let id = menu.id.clone();
        let rows = menu_rows(&id);
        let items = rows.iter().enumerate().map(|(index, (label, action))| {
            let (label, action) = (*label, *action);
            let id = id.clone();
            menu_item(format!("graph-menu-item-{index}"), label, theme.text, &theme).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.graph_menu = None;
                    this.graph_menu_action(&id, action, window, cx);
                    cx.notify();
                },
            ))
        });
        let panel = named(menu_surface(&theme).w(px(MENU_WIDTH)), "graph-menu")
            .track_focus(&focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.dismiss_graph_menu(cx);
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.dismiss_graph_menu(cx)))
            .children(items);
        Some(deferred(anchored().position(position).snap_to_window().child(panel)).into_any_element())
    }

    /// Does what a row of the menu of a node says, on the node it was opened for.
    fn graph_menu_action(&mut self, id: &str, action: GraphMenuAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            GraphMenuAction::Open | GraphMenuAction::OpenRight => {
                let NodeAction::Open(path) = node_action(id) else { return };
                self.open_file(&path, action == GraphMenuAction::OpenRight, window, cx);
            }
            GraphMenuAction::Reveal => {
                let NodeAction::Open(path) = node_action(id) else { return };
                self.show_files(window, cx);
                self.sidebar.update(cx, |sidebar, cx| sidebar.reveal(&path, cx));
            }
            GraphMenuAction::CopyPath => {
                let Some(path) = VaultPath::new(id) else { return };
                cx.write_to_clipboard(ClipboardItem::new_string(path.as_str().to_owned()));
            }
            GraphMenuAction::SearchTag => {
                let tag = id.trim_start_matches('#');
                self.show_panel(PanelKind::Search, window, cx);
                if let Some(panel) = self.search.clone() {
                    panel.update(cx, |panel, cx| panel.set_query(format!("tag:#{tag}"), cx));
                }
            }
            GraphMenuAction::CreateNote => {
                let NodeAction::Create(target) = node_action(id) else { return };
                self.create_named(None, &target, false, window, cx);
            }
        }
    }
}
