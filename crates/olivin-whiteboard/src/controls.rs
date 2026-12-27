//! The controls of the board and of the selection: the groups of buttons in
//! the top right corner of the board, the bar at the bottom, the bar over the
//! selection with the panels under it, and the right button that asks the host
//! for a menu.
//!
//! What each control does is the rule of `docs/contracts.md`, stage 5, wave 8;
//! how it looks is the rule of `docs/design.md`, "Whiteboard: controls".

use gpui::{
    AnyElement, BoxShadow, ClickEvent, Context, Div, MouseButton, MouseDownEvent, Stateful, Window, div, point,
    prelude::*, px,
};
use olivin_canvas::{CanvasDoc, Dash, NodeType, Way};
use olivin_core::{Rect, Vec2};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_M, RADIUS_S, Theme, icon, icon_button, tooltip};

use crate::interact;
use crate::links::{self, LinkDirection};
use crate::shapes::Choice;
use crate::{Arrange, FIT_PADDING, WhiteboardEvent, WhiteboardView, mind};

/// What a right click asks the host to show a menu for.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuTarget {
    /// The empty board, at this board point.
    Board(Vec2),
    /// The selected cards: the click was on one of them.
    Cards,
    /// The one selected link: the click was on it.
    Link,
}

/// What kind of file the host lets the user choose for a new card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Note,
    Media,
}

/// The panel of a control that stands open; one at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Panel {
    Settings,
    Color,
    Arrange,
    Direction,
    Shape,
    Line,
    /// The help panel of the keys and the mouse.
    Help,
}

/// What a click on a control does.
pub(crate) type Action = fn(&mut WhiteboardView, &ClickEvent, &mut Window, &mut Context<WhiteboardView>);

/// One icon button of a control: the debug name, the icon, the tooltip, and
/// what a click does.
#[derive(Clone, Copy)]
pub(crate) struct Button {
    pub(crate) id: &'static str,
    pub(crate) icon: IconName,
    pub(crate) tip: &'static str,
    pub(crate) action: Action,
}

/// How far the floating controls stand from the view's edges, in view pixels.
pub(crate) const CONTROLS_MARGIN: f32 = 8.0;
/// Side of an icon button of the bar at the bottom, in view pixels.
pub(crate) const ADD_BUTTON: f32 = 40.0;
/// Side of an icon button of a floating group, in view pixels.
pub(crate) const GROUP_BUTTON: f32 = 32.0;
/// Side of an icon button of the bar over the selection, in view pixels.
pub(crate) const BAR_BUTTON: f32 = 28.0;
/// Space between two buttons of the bar over the selection, in view pixels.
pub(crate) const BAR_GAP: f32 = 2.0;
/// Space between the selection and its bar, in view pixels.
pub(crate) const BAR_OFFSET: f32 = 8.0;
/// Padding of a panel, in view pixels.
pub(crate) const PANEL_PADDING: f32 = 4.0;
/// Border of a group of controls, in view pixels.
pub(crate) const GROUP_BORDER: f32 = 1.0;
/// Space between a panel and the control it belongs to, in view pixels; the
/// panel of the board settings stands 8 left of its button, the one of the bar
/// 4 below it.
pub(crate) const PANEL_AWAY: f32 = 8.0;
/// Space between the bar over the selection and the panel under it.
pub(crate) const PANEL_GAP: f32 = 4.0;
/// Side of a row of a panel, in view pixels.
pub(crate) const ROW: f32 = 28.0;
/// Side of the box of a field of "Set color", in view pixels.
pub(crate) const COLOR_FIELD: f32 = 24.0;
/// Side of the circle of a field of "Set color", in view pixels.
pub(crate) const COLOR_DOT: f32 = 20.0;
/// The debug names of the fields of "Set color": no colour, then presets 1 to
/// 6, in their order.
pub(crate) const COLOR_IDS: [&str; 7] = [
    "selection-color-none",
    "selection-color-1",
    "selection-color-2",
    "selection-color-3",
    "selection-color-4",
    "selection-color-5",
    "selection-color-6",
];
/// Width of the panel of "Board settings" and of "Line direction", in view
/// pixels.
pub(crate) const NARROW_PANEL: f32 = 180.0;
/// Width of the panel of "Align", in view pixels.
pub(crate) const ARRANGE_PANEL: f32 = 220.0;
/// The debug names of the rows of "Board settings", in their order.
pub(crate) const SETTING_IDS: [&str; 3] =
    ["board-settings-snap-grid", "board-settings-snap-objects", "board-settings-read-only"];

impl WhiteboardView {
    /// Removes the selected cards and links: what `delete` does.
    pub fn remove_selection(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        mind::with_branches(&self.doc, &mut self.selected);
        if links::delete(&mut self.doc, &mut self.selected, &mut self.links, &mut self.history) {
            self.mind_removed();
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Shows the selection in the whole view: what `shift-2` does. Links count
    /// with their two cards.
    pub fn zoom_to_selection(&mut self, cx: &mut Context<Self>) {
        let Some(world) = selection_box(&self.doc, &self.selected, &self.links) else {
            return;
        };
        let mut camera = self.camera();
        camera.fit(world, self.viewport(), FIT_PADDING);
        self.camera.set(Some(camera));
        cx.notify();
    }

    /// Zoom 1 about the middle of the view, which stays where it is.
    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        let viewport = self.viewport();
        let mut camera = self.camera();
        camera.center = camera.view_to_world(viewport / 2.0, viewport);
        camera.zoom = 1.0;
        self.camera.set(Some(camera));
        cx.notify();
    }

    /// Starts the edit of the one selected card: its text, or the note a note card shows.
    pub fn edit_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let [id] = self.selected.as_slice() else {
            return;
        };
        let Some(node) = self.doc.node(id).cloned() else {
            return;
        };
        if node.kind == NodeType::File {
            self.begin_note_edit(&node, window, cx);
            return;
        }
        if node.kind != NodeType::Text {
            return;
        }
        let edit = interact::Edit { id: node.id.clone(), before: node.text.clone().unwrap_or_default() };
        self.begin_edit(edit, window, cx);
    }

    /// A new text card with its middle at `at`, selected, with its text in
    /// edit: what a double click on the empty board does.
    pub fn add_card_at(&mut self, at: Vec2, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        self.end_edit(window, cx);
        let edit = interact::new_card(&mut self.doc, &mut self.selected, &mut self.history, at);
        cx.emit(WhiteboardEvent::Changed);
        cx.notify();
        self.begin_edit(edit, window, cx);
    }

    /// Ends an open edit of a text or of a label without a window, writing what
    /// was typed: what `escape` does. A settings change that turns the board
    /// read-only calls it, so that nothing is written after the switch.
    pub(crate) fn drop_edit(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        if let Some(label) = self.label_edit.take() {
            let text = label.editor.read(cx).text().to_owned();
            changed |= crate::write_label(&mut self.doc, &mut self.history, &label.edge, &text);
        }
        if let Some(editing) = self.edit.take() {
            let text = editing.editor.read(cx).text().to_owned();
            if editing.note.is_some() {
                self.end_note_edit(editing, text, cx);
            } else {
                changed |= interact::end_edit(&mut self.doc, &mut self.history, &editing.edit, &text);
            }
        }
        if changed {
            cx.emit(WhiteboardEvent::Changed);
        }
        cx.notify();
    }

    /// What the right button does: a menu of what lies under it.
    pub(crate) fn on_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A press that is not in an open edit writes it and shows no menu.
        if self.edit.is_some() || self.label_edit.is_some() {
            self.end_edit(window, cx);
            return;
        }
        let camera = self.camera();
        let world = camera.view_to_world(self.view_at(event.position), self.viewport());
        let position = event.position;
        // A card under the pointer wins over a link; the body of a group does
        // not.
        let card = self.doc.nodes.iter().rev().find(|node| node.kind != NodeType::Group && node.rect().contains(world));
        if let Some(id) = card.map(|node| node.id.clone()) {
            if !self.selected.contains(&id) {
                self.selected = vec![id];
            }
            self.links.clear();
            self.panel = None;
            cx.emit(WhiteboardEvent::Menu { target: MenuTarget::Cards, position });
            cx.notify();
            return;
        }
        if let Some(id) = links::under(&self.doc, world, camera.zoom) {
            self.selected.clear();
            self.links = vec![id];
            self.panel = None;
            cx.emit(WhiteboardEvent::Menu { target: MenuTarget::Link, position });
            cx.notify();
            return;
        }
        self.panel = None;
        // Only a group can be under the pointer here, and a group that is
        // selected offers the menu of the cards it was selected with.
        let target = match self.doc.node_at(world) {
            Some(node) if self.selected.contains(&node.id) => MenuTarget::Cards,
            _ => MenuTarget::Board(world),
        };
        cx.emit(WhiteboardEvent::Menu { target, position });
        cx.notify();
    }

    /// The groups of buttons in the top right corner: the board settings, then
    /// zoom and fit, then undo and redo.
    pub(crate) fn control_groups(&self, palette: &Theme, cx: &mut Context<Self>) -> Div {
        let side = GROUP_BUTTON;
        let mut column = div()
            .absolute()
            .top(px(CONTROLS_MARGIN))
            .right(px(CONTROLS_MARGIN))
            .flex()
            .flex_col()
            .gap_2()
            .child(panel(palette).child(control(
                "board-settings",
                IconName::Gear,
                "Board settings",
                side,
                cx,
                Self::settings_click,
            )))
            .child(
                panel(palette)
                    .child(control("board-zoom-in", IconName::ZoomIn, "Zoom in", side, cx, Self::zoom_in))
                    .child(control("board-fit", IconName::ScreenFull, "Fit the board", side, cx, Self::fit_click))
                    .child(control(
                        "board-reset-zoom",
                        IconName::ScreenNormal,
                        "Reset zoom",
                        side,
                        cx,
                        Self::reset_click,
                    ))
                    .child(control("board-zoom-out", IconName::ZoomOut, "Zoom out", side, cx, Self::zoom_out)),
            )
            .child(
                panel(palette)
                    .child(control("board-undo", IconName::Discard, "Undo", side, cx, Self::undo_click))
                    .child(control("board-redo", IconName::Redo, "Redo", side, cx, Self::redo_click)),
            );
        if self.panel == Some(Panel::Settings) {
            // Left of its button, 8 apart, their tops in line.
            column = column.child(
                settings_panel(self, palette, cx)
                    .absolute()
                    // The border of the group its button stands in is what
                    // their tops and the 8 between them have to clear.
                    .top(px(PANEL_PADDING + GROUP_BORDER))
                    .right(px(GROUP_BUTTON + PANEL_PADDING + PANEL_AWAY + GROUP_BORDER)),
            );
        }
        column
    }

    /// The bar at the bottom: a card, a note from the vault, a media file from
    /// the vault. A read-only board has none.
    pub(crate) fn add_button(&self, palette: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.locked() {
            return None;
        }
        Some(
            div()
                .absolute()
                .bottom(px(12.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    panel(palette)
                        .flex_row()
                        .child(control(
                            "board-add-card",
                            IconName::Note,
                            "Add a card",
                            ADD_BUTTON,
                            cx,
                            Self::add_card_click,
                        ))
                        .child(control(
                            "board-add-note",
                            IconName::FileText,
                            "Add note from vault",
                            ADD_BUTTON,
                            cx,
                            Self::add_note_click,
                        ))
                        .child(control(
                            "board-add-media",
                            IconName::FileMedia,
                            "Add media from vault",
                            ADD_BUTTON,
                            cx,
                            Self::add_media_click,
                        )),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn page_controls(&self, palette: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        if self.locked() || self.drag.is_some() || self.edit.is_some() || self.label_edit.is_some() {
            return None;
        }
        let node = self.doc.node(self.hovered_pdf.as_deref()?)?;
        let page = crate::pdf_page(node)?;
        let key = crate::cards::text_key(node.file.as_deref()?, node.subpath.as_deref());
        let last = self.pdf_pages.get(key.as_ref()).copied().unwrap_or(page);
        let corner = self.camera().world_to_view(node.rect().min, self.viewport());
        let mut bar =
            panel(palette).flex_row().absolute().left(px(corner.x + BAR_OFFSET)).top(px(corner.y + BAR_OFFSET));
        for (id, icon, tip, next) in [
            ("board-page-prev", IconName::ChevronLeft, "Previous page", page.checked_sub(1).filter(|n| *n > 0)),
            ("board-page-next", IconName::ChevronRight, "Next page", page.checked_add(1).filter(|n| *n <= last)),
        ] {
            let card = node.id.clone();
            bar = bar.child(
                control(id, icon, tip, BAR_BUTTON, cx, move |view, _, window, cx| {
                    window.focus(&view.focus_handle);
                    if let Some(next) = next {
                        view.set_card_subpath(&card, Some(format!("#page={next}")), cx);
                    }
                })
                .when(next.is_none(), |button| button.opacity(0.4)),
            );
        }
        Some(bar)
    }

    /// The bar over the selection with its panel, if anything is selected and
    /// nothing is being dragged or written.
    pub(crate) fn selection_controls(&self, palette: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !bar_shown(self) {
            return None;
        }
        let selection = selection_box(&self.doc, &self.selected, &self.links)?;
        let buttons = bar_buttons(self);
        let area = bar_area(self.camera(), self.viewport(), selection, buttons.len());
        let mut bar = panel(palette)
            .flex_row()
            .gap(px(BAR_GAP))
            .absolute()
            .left(px(area.min.x))
            .top(px(area.min.y))
            .debug_selector(|| "selection-bar".to_owned())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for button in &buttons {
            bar = bar.child(control(button.id, button.icon, button.tip, BAR_BUTTON, cx, button.action));
        }
        let open = match self.panel {
            Some(open @ (Panel::Color | Panel::Arrange | Panel::Direction | Panel::Shape | Panel::Line)) => Some(open),
            _ => None,
        };
        if let Some(open) = open
            && let Some(index) = buttons.iter().position(|button| button.id == panel_button(open))
        {
            let content = match open {
                Panel::Arrange => arrange_panel(palette, cx),
                Panel::Direction => direction_panel(self, palette, cx),
                Panel::Line => line_panel(self, palette, cx),
                Panel::Shape => self.shape_panel(Choice::Selection, palette, cx),
                _ => color_panel(self, palette, cx),
            };
            // Below the bar, 4 apart, its left edge at the left edge of its
            // button.
            bar = bar.child(
                content
                    .absolute()
                    .left(px(PANEL_PADDING + index as f32 * (BAR_BUTTON + BAR_GAP)))
                    .top(px(BAR_BUTTON + 2.0 * PANEL_PADDING + PANEL_GAP + GROUP_BORDER)),
            );
        }
        Some(bar.into_any_element())
    }

    fn zoom_in(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by(crate::ZOOM_STEP, cx);
    }

    fn zoom_out(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by(1.0 / crate::ZOOM_STEP, cx);
    }

    fn fit_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.fit_all(cx);
    }

    fn reset_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.reset_zoom(cx);
    }

    fn undo_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.undo_now(cx);
    }

    fn redo_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.redo_now(cx);
    }

    fn add_card_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let viewport = self.viewport();
        let at = self.camera().view_to_world(viewport / 2.0, viewport);
        self.add_card_at(at, window, cx);
    }

    fn add_note_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.pick(PickKind::Note, cx);
    }

    fn add_media_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.pick(PickKind::Media, cx);
    }

    /// Asks the host for a file, to be added with its middle at the middle of
    /// the view.
    fn pick(&mut self, kind: PickKind, cx: &mut Context<Self>) {
        let viewport = self.viewport();
        let at = self.camera().view_to_world(viewport / 2.0, viewport);
        cx.emit(WhiteboardEvent::PickFile { kind, at });
    }

    fn settings_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(Panel::Settings, cx);
    }

    fn remove_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.remove_selection(cx);
    }

    fn color_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(Panel::Color, cx);
    }

    fn shape_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(Panel::Shape, cx);
    }

    fn align_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(Panel::Arrange, cx);
    }

    fn direction_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(Panel::Direction, cx);
    }

    fn line_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(Panel::Line, cx);
    }

    fn connect_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.connect_selection(cx);
    }

    fn zoom_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom_to_selection(cx);
    }

    fn edit_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_card(window, cx);
    }

    fn edit_label_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_label(window, cx);
    }

    fn remove_label_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.remove_label(cx);
    }

    /// Opens the panel `panel`, or closes it when it is the one open.
    fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.panel = if self.panel == Some(panel) { None } else { Some(panel) };
        cx.notify();
    }

    /// Flips the setting of row `index` of "Board settings" and leaves the
    /// panel open.
    fn toggle_setting(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut settings = self.settings;
        match index {
            0 => settings.snap_to_grid = !settings.snap_to_grid,
            1 => settings.snap_to_objects = !settings.snap_to_objects,
            2 => settings.read_only = !settings.read_only,
            _ => return,
        }
        self.set_settings(settings, cx);
    }
}

/// The buttons of the bar over the selection, in order, each only when its
/// condition holds.
pub(crate) fn bar_buttons(view: &WhiteboardView) -> Vec<Button> {
    let zoom = Button {
        id: "selection-zoom",
        icon: IconName::Target,
        tip: "Zoom to selection",
        action: WhiteboardView::zoom_click,
    };
    if view.locked() {
        return vec![zoom];
    }
    let no_card = view.selected.is_empty();
    let one_link = no_card && view.links.len() == 1;
    let links_without_card = no_card && !view.links.is_empty();
    let one_text_card = match view.selected.as_slice() {
        [id] => view.doc.node(id).is_some_and(|node| node.kind == NodeType::Text),
        _ => false,
    };
    let mut buttons = vec![
        Button { id: "selection-remove", icon: IconName::Trash, tip: "Remove", action: WhiteboardView::remove_click },
        Button {
            id: "selection-color",
            icon: IconName::SymbolColor,
            tip: "Set color",
            action: WhiteboardView::color_click,
        },
        zoom,
    ];
    if view.links.is_empty() && view.selected.iter().all(|id| view.doc.drawings.contains_key(id)) {
        buttons.retain(|button| button.id != "selection-color");
    }
    if one_text_card && view.links.is_empty() {
        buttons.push(Button {
            id: "selection-edit",
            icon: IconName::Edit,
            tip: "Edit",
            action: WhiteboardView::edit_click,
        });
    }
    let text = |id: &String| view.doc.node(id).is_some_and(|node| node.kind == NodeType::Text);
    if !no_card && view.links.is_empty() && view.selected.iter().all(text) {
        buttons.push(Button {
            id: "selection-shape",
            icon: IconName::CircleLarge,
            tip: "Shape",
            action: WhiteboardView::shape_click,
        });
    }
    if view.selected.len() >= 2 {
        buttons.push(Button {
            id: "selection-connect",
            icon: IconName::Link,
            tip: "Connect",
            action: WhiteboardView::connect_click,
        });
        buttons.push(Button {
            id: "selection-align",
            icon: IconName::Layout,
            tip: "Align",
            action: WhiteboardView::align_click,
        });
    }
    if links_without_card {
        buttons.push(Button {
            id: "selection-direction",
            icon: IconName::ArrowSwap,
            tip: "Line direction",
            action: WhiteboardView::direction_click,
        });
        buttons.push(Button {
            id: "selection-line",
            icon: IconName::Paintcan,
            tip: "Line",
            action: WhiteboardView::line_click,
        });
    }
    if one_link && links_without_card {
        buttons.push(Button {
            id: "selection-edit-label",
            icon: IconName::Edit,
            tip: "Edit label",
            action: WhiteboardView::edit_label_click,
        });
    }
    if links_without_card && view.links.iter().any(|id| has_label(view, id)) {
        buttons.push(Button {
            id: "selection-remove-label",
            icon: IconName::ClearAll,
            tip: "Remove label",
            action: WhiteboardView::remove_label_click,
        });
    }
    buttons
}

/// Whether the link of the selection `id` has a label.
fn has_label(view: &WhiteboardView, id: &str) -> bool {
    view.doc.edges.iter().any(|edge| edge.id == id && edge.label.is_some())
}

/// Whether the bar over the selection is drawn: something is selected, and
/// nothing is being dragged or written.
pub(crate) fn bar_shown(view: &WhiteboardView) -> bool {
    let idle = view.drag.is_none() && view.edit.is_none() && view.label_edit.is_none();
    idle && (!view.selected.is_empty() || !view.links.is_empty())
}

/// The box of the selection in board units: the cards, and both cards of every
/// selected link.
pub(crate) fn selection_box(doc: &CanvasDoc, selected: &[String], links: &[String]) -> Option<Rect> {
    let cards = selected.iter().filter_map(|id| doc.node(id)).map(|node| node.rect());
    let ends = links
        .iter()
        .filter_map(|id| doc.edges.iter().find(|edge| &edge.id == id))
        .flat_map(|edge| [doc.node(&edge.from_node), doc.node(&edge.to_node)])
        .flatten()
        .map(|node| node.rect());
    cards.chain(ends).reduce(Rect::union)
}

/// Where the bar over the selection stands, in view pixels: in the middle of
/// the width of the selection, 8 above it, or 8 below it when that is above
/// the view.
pub(crate) fn bar_area(camera: olivin_core::Camera, viewport: Vec2, selection: Rect, buttons: usize) -> Rect {
    // The bar is a group of controls: its border is part of its box, so that
    // it stands centred and 8 away from the selection.
    let width =
        buttons as f32 * BAR_BUTTON + buttons.saturating_sub(1) as f32 * BAR_GAP + 2.0 * (PANEL_PADDING + GROUP_BORDER);
    let height = BAR_BUTTON + 2.0 * (PANEL_PADDING + GROUP_BORDER);
    let min = camera.world_to_view(selection.min, viewport);
    let max = camera.world_to_view(selection.max, viewport);
    let left = (min.x + max.x) / 2.0 - width / 2.0;
    let above = min.y - BAR_OFFSET - height;
    let top = if above < 0.0 { max.y + BAR_OFFSET } else { above };
    Rect::from_origin_size(Vec2::new(left, top), Vec2::new(width, height))
}

/// The rows of "Board settings": the name of each setting, and whether it is
/// on.
pub(crate) fn setting_rows(view: &WhiteboardView) -> [(&'static str, bool); 3] {
    [
        ("Snap to grid", view.settings.snap_to_grid),
        ("Snap to objects", view.settings.snap_to_objects),
        ("Read-only", view.settings.read_only),
    ]
}

/// The rows of "Align": their debug names, their names and the arrange they
/// do, in the order of `Arrange`.
pub(crate) fn arrange_rows() -> [(&'static str, &'static str, Arrange); 13] {
    [
        ("arrange-align-left", "Align left", Arrange::AlignLeft),
        ("arrange-align-center", "Align center", Arrange::AlignCenter),
        ("arrange-align-right", "Align right", Arrange::AlignRight),
        ("arrange-align-top", "Align top", Arrange::AlignTop),
        ("arrange-align-middle", "Align middle", Arrange::AlignMiddle),
        ("arrange-align-bottom", "Align bottom", Arrange::AlignBottom),
        ("arrange-row", "Arrange in a row", Arrange::Row),
        ("arrange-column", "Arrange in a column", Arrange::Column),
        ("arrange-grid", "Arrange in a grid", Arrange::Grid),
        ("arrange-distribute-horizontal", "Distribute horizontal spacing", Arrange::DistributeHorizontal),
        ("arrange-distribute-vertical", "Distribute vertical spacing", Arrange::DistributeVertical),
        ("arrange-justify-horizontal", "Justify horizontally", Arrange::JustifyHorizontal),
        ("arrange-justify-vertical", "Justify vertically", Arrange::JustifyVertical),
    ]
}

/// The rows of "Line direction": their debug names, their names and the
/// direction they write.
pub(crate) fn direction_rows() -> [(&'static str, &'static str, LinkDirection); 3] {
    [
        ("direction-none", "Nondirectional", LinkDirection::None),
        ("direction-forward", "Unidirectional", LinkDirection::Forward),
        ("direction-both", "Bidirectional", LinkDirection::Both),
    ]
}

/// The strokes of "Line": their debug names, their names and the stroke.
pub(crate) fn dash_rows() -> [(&'static str, &'static str, Dash); 4] {
    [
        ("line-solid", "Solid", Dash::Solid),
        ("line-dotted", "Dotted", Dash::Dotted),
        ("line-short", "Short dashes", Dash::Short),
        ("line-long", "Long dashes", Dash::Long),
    ]
}

/// The ways of "Line": their debug names, their names and the way.
pub(crate) fn way_rows() -> [(&'static str, &'static str, Way); 3] {
    [
        ("line-curved", "Curved", Way::Curved),
        ("line-straight", "Straight", Way::Straight),
        ("line-square", "Square", Way::Square),
    ]
}

/// The colour every selected card and link has: `None` when nothing is
/// selected or when they differ.
pub(crate) fn common_color(doc: &CanvasDoc, selected: &[String], links: &[String]) -> Option<Option<String>> {
    let cards = selected.iter().filter_map(|id| doc.node(id)).map(|node| node.color.clone());
    let ends =
        links.iter().filter_map(|id| doc.edges.iter().find(|edge| &edge.id == id)).map(|edge| edge.color.clone());
    let mut found: Option<Option<String>> = None;
    for color in cards.chain(ends) {
        match &found {
            None => found = Some(color),
            Some(other) if *other != color => return None,
            Some(_) => {}
        }
    }
    found
}

/// The button that opens `panel`.
fn panel_button(panel: Panel) -> &'static str {
    match panel {
        Panel::Settings => "board-settings",
        Panel::Color => "selection-color",
        Panel::Arrange => "selection-align",
        Panel::Direction => "selection-direction",
        Panel::Shape => "selection-shape",
        Panel::Line => "selection-line",
        Panel::Help => "board-help",
    }
}

/// The look of a panel of a control: a group of controls.
pub(crate) fn panel(palette: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .p(px(PANEL_PADDING))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .rounded(RADIUS_M)
        .shadow(vec![BoxShadow {
            color: palette.shadow,
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(8.0),
            spread_radius: px(0.0),
        }])
}

/// One icon button: `side` square, debug-named, with a tooltip, and a press
/// that stops at the button instead of reaching the board behind it.
fn control(
    id: &'static str,
    name: IconName,
    tip: &'static str,
    side: f32,
    cx: &mut Context<WhiteboardView>,
    on_click: impl Fn(&mut WhiteboardView, &ClickEvent, &mut Window, &mut Context<WhiteboardView>) + 'static,
) -> Stateful<Div> {
    icon_button(id, name, cx)
        .size(px(side))
        .debug_selector(move || id.to_owned())
        .tooltip(tooltip(tip))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(on_click))
}

/// One row of a panel: 28 high, its name at the left in the small font and,
/// when it is on, a check mark at its right in the accent colour.
pub(crate) fn row(
    palette: &Theme,
    id: &'static str,
    name: &'static str,
    on: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let hover = palette.surface_hover;
    let text = palette.text;
    let accent = palette.accent;
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .h(px(ROW))
        .w_full()
        .px(px(8.0))
        .rounded(RADIUS_S)
        .text_size(FONT_UI_SMALL)
        .text_color(text)
        .hover(move |style| style.bg(hover))
        .debug_selector(move || id.to_owned())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(on_click)
        .child(name)
        .when(on, move |row| row.child(icon(IconName::Check).text_color(accent)))
}

/// The panel of "Board settings": one row per setting, each flipping it and
/// leaving the panel open.
fn settings_panel(view: &WhiteboardView, palette: &Theme, cx: &mut Context<WhiteboardView>) -> Div {
    let mut panel = panel(palette)
        .w(px(NARROW_PANEL))
        .debug_selector(|| "board-settings-panel".to_owned())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    let rows = setting_rows(view);
    for (index, ((name, on), id)) in rows.into_iter().zip(SETTING_IDS).enumerate() {
        let action = cx.listener(move |view: &mut WhiteboardView, _: &ClickEvent, _: &mut Window, cx| {
            view.toggle_setting(index, cx);
        });
        panel = panel.child(row(palette, id, name, on, action));
    }
    panel
}

/// The panel of "Set color": no colour, then the presets 1 to 6, with a ring
/// around the colour all selected things have.
fn color_panel(view: &WhiteboardView, palette: &Theme, cx: &mut Context<WhiteboardView>) -> Div {
    let common = common_color(&view.doc, &view.selected, &view.links);
    let mut panel = panel(palette)
        .flex_row()
        .gap(px(BAR_GAP))
        .debug_selector(|| "selection-color-panel".to_owned())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    for (index, id) in COLOR_IDS.into_iter().enumerate() {
        let preset = index as u8;
        let color = (preset > 0).then(|| preset.to_string());
        let on = common.as_ref() == Some(&color);
        let fill = palette.canvas_color(preset).unwrap_or(palette.background);
        let border = palette.border;
        let accent = palette.accent;
        let action = cx.listener(move |view: &mut WhiteboardView, _: &ClickEvent, _: &mut Window, cx| {
            view.set_color(color.clone(), cx);
            view.panel = None;
            cx.notify();
        });
        panel = panel.child(
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .size(px(COLOR_FIELD))
                .rounded_full()
                .debug_selector(move || id.to_owned())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(action)
                .when(on, |field| field.border_2().border_color(accent))
                .child(
                    div()
                        .size(px(COLOR_DOT))
                        .rounded_full()
                        .bg(fill)
                        .when(preset == 0, |dot| dot.border_1().border_color(border)),
                ),
        );
    }
    panel
}

/// The panel of "Align": one row per arrange, in the order of `Arrange`.
fn arrange_panel(palette: &Theme, cx: &mut Context<WhiteboardView>) -> Div {
    let mut panel = panel(palette)
        .w(px(ARRANGE_PANEL))
        .debug_selector(|| "selection-align-panel".to_owned())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    for (id, name, how) in arrange_rows() {
        let action = cx.listener(move |view: &mut WhiteboardView, _: &ClickEvent, _: &mut Window, cx| {
            view.arrange(how, cx);
            view.panel = None;
            cx.notify();
        });
        panel = panel.child(row(palette, id, name, false, action));
    }
    panel
}

/// The panel of "Line direction": the direction all selected links have is
/// checked.
fn direction_panel(view: &WhiteboardView, palette: &Theme, cx: &mut Context<WhiteboardView>) -> Div {
    let current = view.link_direction();
    let mut panel = panel(palette)
        .w(px(NARROW_PANEL))
        .debug_selector(|| "selection-direction-panel".to_owned())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    for (id, name, direction) in direction_rows() {
        let action = cx.listener(move |view: &mut WhiteboardView, _: &ClickEvent, _: &mut Window, cx| {
            view.set_link_direction(direction, cx);
            view.panel = None;
            cx.notify();
        });
        panel = panel.child(row(palette, id, name, current == Some(direction), action));
    }
    panel
}

/// The panel of "Line": the strokes, a line, then the ways; what all selected
/// links have is checked. A click sets it on all of them and closes the panel.
fn line_panel(view: &WhiteboardView, palette: &Theme, cx: &mut Context<WhiteboardView>) -> Div {
    let dash = links::common(&view.doc, &view.links, olivin_canvas::Edge::dash);
    let way = links::common(&view.doc, &view.links, olivin_canvas::Edge::way);
    let mut panel = panel(palette)
        .w(px(NARROW_PANEL))
        .debug_selector(|| "selection-line-panel".to_owned())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    for (id, name, stroke) in dash_rows() {
        let action = cx.listener(move |view: &mut WhiteboardView, _: &ClickEvent, _: &mut Window, cx| {
            view.set_link_dash(stroke, cx);
            view.panel = None;
            cx.notify();
        });
        panel = panel.child(row(palette, id, name, dash == Some(stroke), action));
    }
    panel = panel.child(div().h(px(1.0)).w_full().bg(palette.border));
    for (id, name, kind) in way_rows() {
        let action = cx.listener(move |view: &mut WhiteboardView, _: &ClickEvent, _: &mut Window, cx| {
            view.set_link_way(kind, cx);
            view.panel = None;
            cx.notify();
        });
        panel = panel.child(row(palette, id, name, way == Some(kind), action));
    }
    panel
}
