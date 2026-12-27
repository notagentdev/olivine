use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, Bounds, Context, CursorStyle, Div, DragMoveEvent, EntityId, InteractiveElement,
    IntoElement, KeyDownEvent, ListAlignment, ListOffset, ListState, ParentElement, Pixels, Point, Render,
    StatefulInteractiveElement, Styled, WeakEntity, Window, canvas, div, px,
};
use olivin_bases::expr::Value;
use olivin_bases::query::{Group, ViewResult};
use olivin_core::{FileKind, VaultPath};
use olivin_ui::{IconName, icon, icon_button, theme};

use crate::cards::{card_surface, positive_option};
use crate::selection::{group_property, note_key};
use crate::{BaseView, BaseViewEvent, NotePlace};

const GAP: Pixels = px(12.);
const LINE: Pixels = px(2.);
const OVERDRAW: Pixels = px(200.);

#[derive(Clone, Copy)]
struct Drag {
    entity: EntityId,
    revision: usize,
    column: usize,
    row: Option<usize>,
}

#[derive(Default)]
struct Positions {
    viewport: Bounds<Pixels>,
    columns: Vec<Bounds<Pixels>>,
}

#[derive(Default)]
pub(crate) struct Board {
    revision: usize,
    pan: gpui::ScrollHandle,
    positions: Rc<RefCell<Positions>>,
    drag: Option<Drag>,
    lists: Vec<ListState>,
    #[cfg(test)]
    pub(crate) drawn: std::cell::Cell<usize>,
}

impl Board {
    pub(crate) fn reset(&mut self, result: &ViewResult) {
        self.revision = self.revision.wrapping_add(1);
        self.drag = None;
        let tops: Vec<usize> = self.lists.iter().map(|state| state.logical_scroll_top().item_ix).collect();
        self.lists = result
            .groups
            .iter()
            .enumerate()
            .map(|(index, group)| {
                let state = ListState::new(group.rows.len(), ListAlignment::Top, OVERDRAW);
                if let Some(top) = tops.get(index).copied().filter(|top| *top < group.rows.len()) {
                    state.scroll_to(ListOffset { item_ix: top, offset_in_item: px(0.) });
                }
                state
            })
            .collect();
    }

    fn target(&self, drag: Drag, position: Point<Pixels>) -> Option<usize> {
        let places = self.positions.borrow();
        if !places.viewport.contains(&position) {
            return None;
        }
        if drag.row.is_some() {
            return places
                .columns
                .iter()
                .position(|column| column.contains(&position))
                .filter(|index| *index != drag.column);
        }
        // A head drops before the column when left of its centre, and after it when right of it.
        let index = places.columns.partition_point(|column| column.center().x <= position.x);
        (index != drag.column && index != drag.column + 1).then_some(index)
    }
}

#[derive(Clone, Copy)]
enum GroupBy<'a> {
    Note(&'a str),
    Folder,
    ReadOnly,
}

impl GroupBy<'_> {
    fn editable(self) -> bool {
        !matches!(self, Self::ReadOnly)
    }

    fn moves(self, path: &VaultPath) -> bool {
        match self {
            Self::Folder => true,
            Self::Note(_) => path.kind() == FileKind::Note,
            Self::ReadOnly => false,
        }
    }
}

/// The pointer preview uses the same face as the card on the board.
struct Ghost {
    base: WeakEntity<BaseView>,
    drag: Drag,
    width: Pixels,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.base
            .update(cx, |base, cx| {
                if self.drag.revision == base.board.revision
                    && let Some(row) = self.drag.row
                    && let Some(row) = base.result.groups.get(self.drag.column).and_then(|group| group.rows.get(row))
                {
                    return card_surface(cx)
                        .w(self.width)
                        .opacity(0.8)
                        .debug_selector(|| "base-drag-ghost".into())
                        .child(base.card_face(row, self.width, cx));
                }
                div()
            })
            .unwrap_or_else(|_| div())
    }
}

fn order_key(key: &Value) -> Option<String> {
    (!matches!(key, Value::Null)).then(|| key.display())
}

fn folder_path(key: &Value) -> Option<Option<VaultPath>> {
    match key {
        Value::Null => Some(None),
        Value::Text(path) if path.is_empty() => Some(None),
        Value::Text(path) => VaultPath::new(path).map(Some),
        _ => None,
    }
}

impl BaseView {
    fn group_by(&self) -> GroupBy<'_> {
        match self.view.group_by.as_ref().map(|sort| sort.property.as_str()) {
            Some("file.folder") => GroupBy::Folder,
            Some(property) => note_key(property).map_or(GroupBy::ReadOnly, GroupBy::Note),
            None => GroupBy::ReadOnly,
        }
    }

    fn new_in_column(&self, index: usize, cx: &mut Context<Self>) {
        let Some(group) = self.result.groups.get(index) else { return };
        let (properties, place) = match self.group_by() {
            GroupBy::Note(key) => {
                (group_property(&group.key).into_iter().map(|value| (key.to_owned(), value)).collect(), NotePlace::Host)
            }
            GroupBy::Folder => {
                let Some(folder) = folder_path(&group.key) else { return };
                (Vec::new(), NotePlace::Folder(folder))
            }
            GroupBy::ReadOnly => return,
        };
        cx.emit(BaseViewEvent::NewNote { properties, place });
    }

    fn drop_on_board(&mut self, drag: Drag, position: Point<Pixels>, cx: &mut Context<Self>) {
        if drag.entity != cx.entity_id() || drag.revision != self.board.revision {
            return;
        }
        let Some(target) = self.board.target(drag, position) else { return };
        if let Some(row) = drag.row {
            let Some(row) = self.result.groups.get(drag.column).and_then(|group| group.rows.get(row)) else { return };
            let Some(group) = self.result.groups.get(target) else { return };
            let path = row.path.clone();
            let by = self.group_by();
            if !by.moves(&path) {
                return;
            }
            match by {
                GroupBy::Note(key) => {
                    cx.emit(BaseViewEvent::SetProperty { path, key: key.to_owned(), value: group_property(&group.key) })
                }
                GroupBy::Folder => {
                    if let Some(folder) = folder_path(&group.key) {
                        cx.emit(BaseViewEvent::MoveFile { path, folder });
                    }
                }
                GroupBy::ReadOnly => {}
            }
        } else if self.group_by().editable() {
            let mut keys: Vec<_> = self.result.groups.iter().map(|group| order_key(&group.key)).collect();
            if drag.column < keys.len() && target <= keys.len() {
                let key = keys.remove(drag.column);
                let index = if target > drag.column { target - 1 } else { target };
                keys.insert(index, key);
                self.view.group_order = Some(keys);
                cx.emit(BaseViewEvent::ViewChanged(self.view.clone()));
                cx.notify();
            }
        }
    }

    fn draggable<T: StatefulInteractiveElement>(
        &self,
        element: T,
        column: usize,
        row: Option<usize>,
        width: Pixels,
        cx: &Context<Self>,
    ) -> T {
        let base = cx.weak_entity();
        let drag = Drag { entity: cx.entity_id(), revision: self.board.revision, column, row };
        element.on_drag(drag, move |drag, _, window, cx| {
            let _ = base.update(cx, |base, cx| {
                base.focus.focus(window);
                base.board.drag = Some(*drag);
                cx.notify();
            });
            cx.new(|_| Ghost { base: base.clone(), drag: *drag, width })
        })
    }

    pub(crate) fn board_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.board.drag.take().is_some() && cx.stop_active_drag(window) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn board_head(&self, group: &Group, index: usize, width: Pixels, by: GroupBy<'_>, cx: &Context<Self>) -> Div {
        let key = if matches!(by, GroupBy::Folder) && folder_path(&group.key) == Some(None) {
            &Value::Null
        } else {
            &group.key
        };
        let label = div()
            .id("base-kanban-handle")
            .min_w_0()
            .flex_1()
            .debug_selector(|| {
                format!(
                    "base-kanban-head:{index}:{}",
                    if matches!(key, Value::Null) { "None".to_owned() } else { key.display() }
                )
            })
            .child(self.group_label(key, group.rows.len(), cx));
        let label = if by.editable() {
            self.draggable(label.cursor(CursorStyle::OpenHand), index, None, width, cx)
        } else {
            label
        };
        div().flex().items_center().justify_between().gap(px(4.)).h(px(32.)).flex_none().child(label).when(
            by.editable(),
            |d| {
                d.child(
                    icon_button("base-kanban-add", IconName::Add, cx)
                        .flex_none()
                        .cursor_pointer()
                        .debug_selector(|| format!("base-kanban-add:{index}"))
                        .on_click(cx.listener(move |this, _, _, cx| this.new_in_column(index, cx))),
                )
            },
        )
    }

    fn board_card(&self, column: usize, index: usize, width: Pixels, cx: &Context<Self>) -> AnyElement {
        #[cfg(test)]
        self.board.drawn.set(self.board.drawn.get() + 1);
        let Some(row) = self.result.groups.get(column).and_then(|group| group.rows.get(index)) else {
            return div().into_any_element();
        };
        let card = self.card(row, index, width, cx);
        let card =
            if self.group_by().moves(&row.path) { self.draggable(card, column, Some(index), width, cx) } else { card };
        div().pb(px(8.)).child(card).into_any_element()
    }

    fn board_column(
        &self,
        group: &Group,
        index: usize,
        width: Pixels,
        drag: Option<(Drag, usize)>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let by = self.group_by();
        let colors = theme(cx);
        let card_target = drag.is_some_and(|(drag, target)| drag.row.is_some() && target == index);
        let head_target = drag.filter(|(drag, _)| drag.row.is_none()).map(|(_, index)| index);
        let positions = self.board.positions.clone();
        let measure = canvas(move |bounds, _, _| positions.borrow_mut().columns.push(bounds), |_, (), _, _| {})
            .absolute()
            .inset_0();
        div()
            .id(("base-kanban-column", index))
            .flex_none()
            .flex()
            .flex_col()
            .relative()
            .h_full()
            .w(width)
            .debug_selector(|| format!("base-kanban-column:{index}"))
            .when(card_target, |d| d.bg(colors.surface_hover))
            .child(measure)
            .child(self.board_head(group, index, width, by, cx))
            .when_some(self.board.lists.get(index), |column, state| {
                let rows = self.rows(state, cx, move |this, row, cx| this.board_card(index, row, width, cx));
                column.child(div().id("base-kanban-scroll").flex_1().min_h_0().child(rows)).child(olivin_ui::scrollbar(
                    ("column-bar", index),
                    gpui::Axis::Vertical,
                    state,
                ))
            })
            .when(by.editable(), |d| {
                d.child(
                    div()
                        .id("base-kanban-new")
                        .h(px(32.))
                        .flex_none()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .cursor_pointer()
                        .text_color(colors.text_muted)
                        .debug_selector(|| format!("base-kanban-new:{index}"))
                        .hover(|d| d.text_color(colors.text))
                        .child(icon(IconName::Add))
                        .child("New")
                        .when(card_target, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .w_full()
                                    .h(LINE)
                                    .bg(colors.accent)
                                    .debug_selector(|| "base-kanban-drop-card".into()),
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| this.new_in_column(index, cx))),
                )
            })
            .when(head_target == Some(index), |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .w(LINE)
                        .left(-(GAP + LINE) / 2.)
                        .bg(colors.accent)
                        .debug_selector(|| "base-kanban-drop-head".into()),
                )
            })
            .when(index + 1 == self.result.groups.len() && head_target == Some(index + 1), |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .w(LINE)
                        .right(-(GAP + LINE) / 2.)
                        .bg(colors.accent)
                        .debug_selector(|| "base-kanban-drop-head".into()),
                )
            })
    }

    pub(crate) fn render_board(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let width = px(positive_option(&self.view, "columnWidth", 260.));
        #[cfg(test)]
        self.board.drawn.set(0);
        let drag = self
            .board
            .drag
            .filter(|_| cx.has_active_drag())
            .and_then(|drag| self.board.target(drag, window.mouse_position()).map(|target| (drag, target)));
        let positions = self.board.positions.clone();
        positions.borrow_mut().columns.clear();
        let measure =
            canvas(move |bounds, _, _| positions.borrow_mut().viewport = bounds, |_, (), _, _| {}).absolute().inset_0();
        div()
            .id("base-kanban")
            .size_full()
            .relative()
            .child(measure)
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<Drag>, _, cx| {
                if this.board.drag.is_some_and(|drag| drag.entity == event.drag(cx).entity) {
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, drag: &Drag, window, cx| {
                this.board.drag = None;
                this.drop_on_board(*drag, window.mouse_position(), cx);
                cx.notify();
            }))
            .child(
                div()
                    .id("base-kanban-pan")
                    .size_full()
                    .overflow_x_scroll()
                    .map(|mut d| {
                        // The wheel up and down scrolls the note, not the columns.
                        d.style().restrict_scroll_to_axis = Some(self.fit);
                        d
                    })
                    .track_scroll(&self.board.pan)
                    .flex()
                    .p(px(16.))
                    .gap(GAP)
                    .children(
                        self.result
                            .groups
                            .iter()
                            .enumerate()
                            .map(|(index, group)| self.board_column(group, index, width, drag, cx)),
                    ),
            )
            .child(olivin_ui::scrollbar("board-pan", gpui::Axis::Horizontal, &self.board.pan))
    }
}
