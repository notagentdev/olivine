//! Kanban's table layout. Sorting and filtering never change a card's address.

use chrono::{Datelike, Local, Months, NaiveDate};
use gpui::{
    AnyElement, App, Axis, Context, CursorStyle, Div, Entity, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, ScrollHandle, Window, div, prelude::*, px,
};
use olivin_editor::Editor;
use olivin_kanban::{
    Card,
    ops::{self, Address},
    projection::{self, Table},
    settings::{self, NewLineTrigger},
};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_M, icon, icon_button, scrollbar, theme};

use crate::{KanbanEvent, KanbanView};

#[cfg(test)]
#[path = "table_tests.rs"]
mod table_tests;

#[derive(Default)]
struct State {
    scroll: ScrollHandle,
    picker_scroll: ScrollHandle,
    sort: Option<(String, bool)>,
    resize: Option<Resize>,
    active: Option<(Address, Card, Panel)>,
}

struct Resize {
    id: String,
    start: Pixels,
    original: Pixels,
    width: Pixels,
}

#[derive(Clone)]
enum Panel {
    Menu,
    List,
    Date(NaiveDate),
    Edit(Entity<Editor>),
}

fn card(view: &KanbanView, at: Address) -> Option<&Card> {
    view.board.lanes.get(at.0)?.cards.get(at.1)
}

fn rank(value: &str, query: &str) -> Option<u8> {
    let value = value.to_lowercase();
    if value == query {
        Some(0)
    } else if value.starts_with(query) {
        Some(1)
    } else {
        value.contains(query).then_some(2)
    }
}

fn rows(view: &KanbanView, state: &State, query: &str) -> Table {
    let s = &view.settings;
    let mut table = projection::table(&view.board, |_, _, card| {
        let mut f = projection::facts(card, &s.date_trigger, &s.time_trigger);
        if let Some(page) = f.links.last().and_then(|link| view.linked.get(&link.target)) {
            f.linked = s
                .metadata_keys
                .iter()
                .filter_map(|k| page.field(&k.metadata_key, &k.label, k.should_hide_label, k.contains_markdown))
                .collect();
        }
        if let Some(date) = f.date.as_ref().and_then(|d| settings::parse_date(&d.text, &s.date_format)) {
            let time = f.time.as_ref().and_then(|t| settings::parse_time(&t.text, &s.time_format));
            let mut display = settings::format(date.and_time(time.unwrap_or_default()), &s.date_display_format);
            if let Some(t) = &f.time {
                display.push_str(&format!(" {}", t.text));
            }
            if s.show_relative_date {
                display.push_str(&format!(" ({})", settings::relative_date(date, Local::now().date_naive())));
            }
            f.display_date_time = Some(display);
        }
        f
    });
    let tags = &view.board_state.filter_tags;
    if !tags.is_empty() {
        table
            .rows
            .retain(|row| row.cells.get("card-tags").is_some_and(|s| s.split(", ").any(|tag| tags.contains(tag))));
    }
    if !query.is_empty() {
        let score = |row: &projection::Row| row.cells.values().filter_map(|value| rank(value, query)).min();
        table.rows.retain(|row| score(row).is_some());
        table.rows.sort_by_cached_key(score);
    }
    if let Some((id, descending)) = &state.sort {
        table.rows.sort_by_cached_key(|row| row.cells.get(id).map(|value| value.to_lowercase()));
        if *descending {
            table.rows.reverse();
        }
    }
    table
}

fn width(view: &KanbanView, state: &State, id: &str) -> Pixels {
    if let Some(resize) = &state.resize
        && resize.id == id
    {
        return resize.width;
    }
    let stored = view.board.settings.get("table-sizing").and_then(|v| v.get(id)).and_then(|v| v.as_f64());
    px(stored.or_else(|| view.settings.table_sizing.get(id).copied()).unwrap_or(180.) as f32).max(px(60.))
}

fn resize(view: &mut KanbanView, state: &Entity<State>, x: Pixels, finish: bool, cx: &mut Context<KanbanView>) {
    let change = state.update(cx, |state, _| {
        let drag = state.resize.as_mut()?;
        drag.width = (drag.original + x - drag.start).max(px(60.));
        if finish { state.resize.take() } else { None }
    });
    if let Some(drag) = change
        && drag.width != drag.original
    {
        let width = f64::from(f32::from(drag.width));
        view.settings.table_sizing.insert(drag.id.clone(), width);
        let _ = view.edit(cx, |board| {
            let mut sizes = board.settings.get("table-sizing").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            sizes.insert(drag.id, width.into());
            board.settings.insert("table-sizing".into(), sizes.into());
            Ok(())
        });
    }
    cx.notify();
}

fn band(cx: &App) -> Div {
    div().flex().flex_none().h(px(30.)).border_b_1().border_color(theme(cx).border)
}

fn cell(width: Pixels, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h_full()
        .w(width)
        .px(px(8.))
        .border_r_1()
        .border_color(theme(cx).border)
        .overflow_hidden()
}

fn header(
    view: &KanbanView,
    state: &Entity<State>,
    id: &str,
    label: String,
    cx: &Context<KanbanView>,
) -> impl IntoElement {
    let t = theme(cx);
    let current = state.read(cx);
    let width = width(view, current, id);
    let sorted = current.sort.as_ref().filter(|(key, _)| key == id);
    let dragging = current.resize.as_ref().is_some_and(|r| r.id == id);
    let key = id.to_owned();
    let sort = state.clone();
    let drag = state.clone();
    let column = key.clone();
    cell(width, cx)
        .relative()
        .cursor_pointer()
        .debug_selector(|| format!("head-{id}"))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, _, _, cx| {
                sort.update(cx, |state, _| {
                    state.sort = match &state.sort {
                        Some((id, true)) if id == &key => None,
                        Some((id, false)) if id == &key => Some((key.clone(), true)),
                        _ => Some((key.clone(), false)),
                    };
                });
                cx.notify();
            }),
        )
        .child(div().min_w_0().truncate().child(label))
        .when_some(sorted, |d, (_, desc)| {
            d.child(icon(if *desc { IconName::ArrowDown } else { IconName::ArrowUp }).text_color(t.text_muted))
        })
        .child(
            div()
                .absolute()
                .right_0()
                .top_0()
                .bottom_0()
                .w(px(5.))
                .cursor(CursorStyle::ResizeLeftRight)
                .debug_selector(|| format!("divider-{id}"))
                .when(dragging, |d| d.bg(t.accent))
                .hover(|d| d.bg(t.accent))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        drag.update(cx, |state, _| {
                            state.resize =
                                Some(Resize { id: column.clone(), start: e.position.x, original: width, width })
                        });
                        cx.notify();
                    }),
                ),
        )
}

#[derive(Clone, Copy)]
enum Action {
    Menu,
    Edit,
    List,
    Date,
    Month(NaiveDate),
    SetDate(Option<NaiveDate>),
    Move(usize),
    Toggle,
    Duplicate,
    Delete,
    Archive,
    Copy,
    NewNote,
    MoveBoard,
    Close,
}

fn act(
    view: &mut KanbanView,
    state: &Entity<State>,
    at: Address,
    action: Action,
    window: &mut Window,
    cx: &mut Context<KanbanView>,
) {
    let Some(card) = card(view, at).cloned() else { return };
    let s = &view.settings;
    let date = || projection::facts(&card, &s.date_trigger, &s.time_trigger).date;
    let panel = match action {
        Action::Menu => Some(Panel::Menu),
        Action::List => Some(Panel::List),
        Action::Month(month) => Some(Panel::Date(month)),
        Action::Date => Some(Panel::Date(
            date()
                .and_then(|d| settings::parse_date(&d.text, &s.date_format))
                .unwrap_or_else(|| Local::now().date_naive()),
        )),
        Action::Edit => {
            let editor = cx.new(|cx| {
                let mut editor = Editor::new(card.text.clone(), cx);
                editor.move_to_end(cx);
                editor
            });
            window.focus(&editor.focus_handle(cx));
            window.prevent_default();
            Some(Panel::Edit(editor))
        }
        _ => None,
    };
    state.update(cx, |state, _| state.active = panel.map(|panel| (at, card.clone(), panel)));
    cx.notify();
    match action {
        Action::Copy => cx.emit(KanbanEvent::CopyCardLink(at)),
        Action::MoveBoard => cx.emit(KanbanEvent::MoveToBoard(at)),
        Action::NewNote => cx.emit(KanbanEvent::NewNoteFromCard(at)),
        Action::SetDate(day) => {
            let token = date();
            let value = day
                .map(|day| {
                    let text = settings::format(day.and_time(Default::default()), &s.date_format);
                    if s.link_date_to_daily_note {
                        format!("{}[[{text}]]", s.date_trigger)
                    } else {
                        format!("{}{{{text}}}", s.date_trigger)
                    }
                })
                .unwrap_or_default();
            let mut text = card.text.clone();
            if let Some(old) = token {
                if text.get(old.range.clone()).is_some() {
                    text.replace_range(old.range, &value);
                }
            } else if !value.is_empty() {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(&value);
            }
            if text != card.text {
                let _ = view.edit(cx, |b| ops::edit_card(b, at, text));
            }
        }
        Action::Move(lane) if lane != at.0 => {
            let today = view.completion_date();
            let _ = view.edit(cx, |b| ops::move_card_dated(b, at, (lane, 0), today));
        }
        Action::Toggle => {
            let today = view.completion_date();
            let _ = view.edit(cx, |b| ops::toggle_card_dated(b, at, today));
        }
        Action::Duplicate => {
            let _ = view.edit(cx, |b| ops::duplicate_card(b, at).map(drop));
        }
        Action::Delete => {
            let _ = view.edit(cx, |b| ops::delete_card(b, at).map(drop));
        }
        Action::Archive => {
            let stamp = s.archive_stamp(Local::now().naive_local());
            let max = s.max_archive_size;
            let _ = view.edit(cx, |b| ops::archive_card(b, at, stamp, max));
        }
        _ => {}
    }
}

fn picker(view: &KanbanView, state: &Entity<State>, at: Address, panel: Panel, cx: &Context<KanbanView>) -> AnyElement {
    let t = theme(cx);
    let choice = |name: String, action| {
        let state = state.clone();
        div()
            .flex_none()
            .h(px(28.))
            .px(px(6.))
            .cursor_pointer()
            .hover(|d| d.bg(t.surface_hover))
            .debug_selector(|| format!("choice-{name}"))
            .child(name)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _, window, cx| {
                    cx.stop_propagation();
                    act(view, &state, at, action, window, cx);
                }),
            )
    };
    let scroll = &state.read(cx).picker_scroll;
    let popup = div()
        .id("table-picker")
        .flex()
        .flex_col()
        .w(px(260.))
        .max_h(gpui::relative(1.))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .bg(t.surface)
        .border_1()
        .border_color(t.border)
        .rounded(RADIUS_M)
        .p(px(8.));
    let popup = match panel {
        Panel::List => popup
            .children(view.board.lanes.iter().enumerate().map(|(i, lane)| choice(lane.title.clone(), Action::Move(i)))),
        Panel::Menu => popup.children(
            [
                ("Edit card", Action::Edit),
                ("Change list", Action::List),
                ("Change date", Action::Date),
                ("Duplicate card", Action::Duplicate),
                ("Copy link to card", Action::Copy),
                ("New note from card", Action::NewNote),
                ("Move to board…", Action::MoveBoard),
                ("Archive card", Action::Archive),
                ("Delete card", Action::Delete),
            ]
            .map(|(label, action)| choice(label.into(), action)),
        ),
        Panel::Date(day) => {
            let first = day.with_day(1).unwrap_or(day);
            let offset = (first.weekday().num_days_from_sunday() + 7
                - u32::from(view.settings.date_picker_week_start.unwrap_or(0)) % 7)
                % 7;
            let days = first.iter_days().take_while(|d| d.month() == first.month());
            popup
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .when_some(first.checked_sub_months(Months::new(1)), |d, prev| {
                            d.child(choice("‹".into(), Action::Month(prev)))
                        })
                        .child(first.format("%B %Y").to_string())
                        .when_some(first.checked_add_months(Months::new(1)), |d, next| {
                            d.child(choice("›".into(), Action::Month(next)))
                        }),
                )
                .child(div().flex().flex_wrap().children((0..offset).map(|_| div().w(px(34.)))).children(days.map(
                    |date| {
                        choice(date.day().to_string(), Action::SetDate(Some(date)))
                            .w(px(34.))
                            .when(day == date, |d| d.bg(t.selection))
                    },
                )))
                .child(choice("Remove date".into(), Action::SetDate(None)))
        }
        Panel::Edit(_) => return div().into_any_element(),
    };
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .child(popup.child(choice("Cancel".into(), Action::Close)))
        .child(scrollbar("picker-bar", Axis::Vertical, scroll))
        .into_any_element()
}

fn finish_edit(view: &mut KanbanView, state: &Entity<State>, commit: bool, cx: &mut Context<KanbanView>) {
    let active = state.update(cx, |state, _| state.active.take());
    if commit
        && let Some((at, before, Panel::Edit(editor))) = active
        && card(view, at) == Some(&before)
    {
        let text = editor.read(cx).text().to_owned();
        if text != before.text {
            let _ = view.edit(cx, |b| ops::edit_card(b, at, text));
        }
    }
    cx.notify();
}

fn edit_cell(editor: Entity<Editor>, state: &Entity<State>, newline: NewLineTrigger, cx: &Context<KanbanView>) -> Div {
    let cancel = state.clone();
    let outside = state.clone();
    let cell = div()
        .size_full()
        .border_2()
        .border_color(theme(cx).accent)
        .child(editor)
        .on_mouse_down_out(cx.listener(move |view, _, _, cx| finish_edit(view, &outside, true, cx)))
        .capture_key_down(cx.listener(move |view, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "escape" {
                cx.stop_propagation();
                window.prevent_default();
                finish_edit(view, &cancel, false, cx);
                window.focus(&view.focus);
            }
        }));
    // The editor handles Enter as a bound action before raw key-down listeners run.
    let state = state.clone();
    let commit = move |view: &mut KanbanView, window: &mut Window, cx: &mut Context<KanbanView>| {
        cx.stop_propagation();
        finish_edit(view, &state, true, cx);
        window.focus(&view.focus);
    };
    match newline {
        NewLineTrigger::ShiftEnter => {
            cell.capture_action(cx.listener(move |view, _: &olivin_editor::Enter, window, cx| commit(view, window, cx)))
        }
        NewLineTrigger::Enter => cell.capture_action(
            cx.listener(move |view, _: &olivin_editor::ShiftEnter, window, cx| commit(view, window, cx)),
        ),
    }
}

fn data_cell(
    view: &KanbanView,
    state: &Entity<State>,
    at: Address,
    id: &str,
    value: String,
    query: &str,
    cx: &Context<KanbanView>,
) -> Div {
    let t = theme(cx);
    let d = cell(width(view, state.read(cx), id), cx)
        .debug_selector(|| format!("{id}-{}-{}", at.0, at.1))
        .when(!query.is_empty() && rank(&value, query).is_some(), |d| d.bg(t.selection));
    let label = div().flex_1().min_w_0().truncate().child(value);
    let press = |action| {
        let state = state.clone();
        cx.listener(move |view, _: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            act(view, &state, at, action, window, cx);
        })
    };
    match id {
        "card" => {
            if let Some((active, _, Panel::Edit(editor))) = &state.read(cx).active
                && *active == at
            {
                return d.px_0().child(edit_cell(editor.clone(), state, view.settings.new_line_trigger, cx));
            }
            let edit = press(Action::Edit);
            d.gap(px(4.))
                .on_mouse_down(MouseButton::Right, press(Action::Menu))
                .child(
                    div()
                        .flex_none()
                        .size(px(14.))
                        .border_1()
                        .border_color(t.text_muted)
                        .cursor_pointer()
                        .debug_selector(|| format!("toggle-{}-{}", at.0, at.1))
                        .when(card(view, at).is_some_and(|c| c.status != ' '), |d| {
                            d.child(icon(IconName::Check).size(px(12.)).text_color(t.accent))
                        })
                        .on_mouse_down(MouseButton::Left, press(Action::Toggle)),
                )
                .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                    if e.click_count == 2 {
                        edit(e, window, cx);
                    }
                })
                .child(label)
                .child(
                    icon_button("actions", IconName::Ellipsis, cx)
                        .flex_none()
                        .size(px(16.))
                        .debug_selector(|| format!("actions-{}-{}", at.0, at.1))
                        .on_mouse_down(MouseButton::Left, press(Action::Menu)),
                )
        }
        "date" | "lane" => d
            .cursor_pointer()
            .child(label)
            .child(icon(IconName::ChevronDown).text_color(t.text_muted))
            .on_mouse_down(MouseButton::Left, press(if id == "date" { Action::Date } else { Action::List })),
        _ => d.child(label),
    }
}

/// The table layout of the board.
pub fn render(view: &mut KanbanView, window: &mut Window, cx: &mut Context<KanbanView>) -> AnyElement {
    let state = window.use_keyed_state("kanban-table", cx, |_, _| State::default());
    state.update(cx, |state, _| {
        if let Some((at, before, _)) = &mut state.active
            && card(view, *at) != Some(before)
        {
            if let Some(found) = view
                .board
                .lanes
                .iter()
                .enumerate()
                .find_map(|(i, lane)| lane.cards.iter().position(|c| c == before).map(|j| (i, j)))
            {
                *at = found;
            } else {
                state.active = None;
            }
        }
    });
    let current = state.read(cx);
    let query = view.search_query().trim().to_lowercase();
    let table = rows(view, current, &query);
    let t = theme(cx);
    let total = table.columns.iter().fold(px(0.), |sum, (id, _)| sum + width(view, current, id));
    let head = band(cx)
        .relative()
        .left(current.scroll.offset().x)
        .w(total)
        .bg(t.surface)
        .text_color(t.text_muted)
        .children(table.columns.iter().map(|(id, name)| header(view, &state, id, name.clone(), cx)));
    let empty = table.rows.is_empty();
    let body = div()
        .id("table-body")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_scroll()
        .track_scroll(&current.scroll)
        .when(empty, |d| d.child(div().w(total)))
        .children(table.rows.into_iter().enumerate().map(|(index, mut row)| {
            let at = (row.lane, row.index);
            let editing = matches!(&current.active, Some((a, _, Panel::Edit(_))) if *a == at);
            band(cx)
                .id(("table-row", index))
                .w(total)
                .when(editing, |d| d.h(px(120.)))
                .hover(|d| d.bg(t.surface_hover))
                .children(table.columns.iter().map(|(id, _)| {
                    data_cell(view, &state, at, id, row.cells.remove(id).unwrap_or_default(), &query, cx)
                }))
        }));
    let finish = || {
        let state = state.clone();
        cx.listener(move |view, e: &MouseUpEvent, _, cx| resize(view, &state, e.position.x, true, cx))
    };
    let moving = state.clone();
    div()
        .relative()
        .size_full()
        .text_size(FONT_UI_SMALL)
        .text_color(t.text)
        .when(current.resize.is_some(), |d| {
            d.on_mouse_move(
                cx.listener(move |view, e: &MouseMoveEvent, _, cx| resize(view, &moving, e.position.x, false, cx)),
            )
            .on_mouse_up(MouseButton::Left, finish())
            .on_mouse_up_out(MouseButton::Left, finish())
        })
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .child(head)
        .child(body)
        .child(scrollbar("table-x", Axis::Horizontal, &current.scroll))
        .child(scrollbar("table-y", Axis::Vertical, &current.scroll))
        .when(empty, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(t.text_faint)
                    .child("No cards match"),
            )
        })
        .when_some(current.active.as_ref(), |d, (at, _, panel)| d.child(picker(view, &state, *at, panel.clone(), cx)))
        .into_any_element()
}
