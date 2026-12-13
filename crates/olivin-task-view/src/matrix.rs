//! Eisenhower matrix over the host's task note snapshot.
use crate::{ColorBy, TaskEvent, board::Ghost};
use chrono::NaiveDate;
use gpui::{
    App, Axis, Context, EntityId, EventEmitter, FocusHandle, Focusable, FontWeight, ScrollHandle, Window, div,
    prelude::*, px,
};
use olivin_core::VaultPath;
use olivin_tasks::TaskNote;
use olivin_ui::{FONT_UI_SMALL, RADIUS_M, scrollbar, theme};

type Note = (VaultPath, TaskNote);

pub struct Matrix {
    pub open_on_click: bool,
    notes: Vec<Note>,
    today: NaiveDate,
    color_by: ColorBy,
    focus: FocusHandle,
    revision: u64,
    scrolls: [[ScrollHandle; 2]; 2],
}

#[derive(Clone)]
struct Drag {
    owner: EntityId,
    revision: u64,
    index: usize,
}

fn due(note: &TaskNote) -> Option<NaiveDate> {
    note.due.as_deref()?.get(..10)?.parse().ok()
}

fn quadrant(note: &TaskNote, today: NaiveDate) -> (bool, bool) {
    let important = matches!(note.priority.as_str(), "high" | "highest");
    let urgent = due(note).is_some_and(|date| (date - today).num_days() <= 2);
    (important, urgent)
}

impl Matrix {
    pub fn new(notes: Vec<Note>, today: NaiveDate, color_by: ColorBy, cx: &mut Context<Self>) -> Self {
        Self {
            open_on_click: false,
            notes,
            today,
            color_by,
            focus: cx.focus_handle(),
            revision: 0,
            scrolls: Default::default(),
        }
    }

    pub fn set_notes(&mut self, notes: Vec<Note>, today: NaiveDate, color_by: ColorBy, cx: &mut Context<Self>) {
        self.notes = notes;
        self.today = today;
        self.color_by = color_by;
        self.revision += 1;
        cx.notify();
    }

    fn cell(&self, important: bool, urgent: bool, scroll: &ScrollHandle, cx: &Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        let title = match (important, urgent) {
            (true, true) => "Important · Urgent",
            (true, false) => "Important · Not urgent",
            (false, true) => "Not important · Urgent",
            (false, false) => "Not important · Not urgent",
        };
        let mut cell = div()
            .id(title)
            .debug_selector(move || title.into())
            .size_full()
            .track_scroll(scroll)
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(8.))
            .overflow_y_scroll()
            .border_1()
            .border_color(t.border)
            .child(div().flex_none().font_weight(FontWeight::BOLD).child(title))
            .drag_over::<Drag>(|s, _, _, cx| s.bg(theme(cx).surface_hover).border_color(theme(cx).accent))
            .on_drop(cx.listener(move |this, drag: &Drag, _, cx| {
                if drag.owner != cx.entity_id() || drag.revision != this.revision {
                    return;
                }
                let Some((path, note)) = this.notes.get(drag.index) else { return };
                if quadrant(note, this.today) == (important, urgent) {
                    return;
                }
                let mut next = note.clone();
                next.priority = if important { "high" } else { "normal" }.into();
                if !urgent {
                    next.due = None;
                } else if due(note).is_none_or(|date| date > this.today) {
                    next.due = Some(this.today.to_string());
                }
                cx.emit(TaskEvent::EditNote(path.clone(), next));
            }));
        for (index, (_, note)) in self.notes.iter().enumerate() {
            if note.archived || note.status == "done" || quadrant(note, self.today) != (important, urgent) {
                continue;
            }
            let drag = Drag { owner: cx.entity_id(), revision: self.revision, index };
            let label = note.title.clone();
            cell = cell.child(
                div()
                    .id(index)
                    .debug_selector(move || format!("matrix-{index}"))
                    .relative()
                    .flex_none()
                    .rounded(RADIUS_M)
                    .bg(t.surface)
                    .p(px(8.))
                    .truncate()
                    .children(self.color_by.bar(note, t.accent))
                    .child(label.clone())
                    .when(self.open_on_click, |d| {
                        d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                            if let Some((path, _)) = this.notes.get(index) {
                                cx.emit(TaskEvent::Open { path: path.clone(), line: None, new_tab: false });
                            }
                        }))
                    })
                    .on_drag(drag, move |_, _, _, cx| cx.new(|_| Ghost(label.clone()))),
            );
        }
        div().id(title).relative().flex_1().min_w_0().h_full().child(cell).child(scrollbar(
            "cell-bar",
            Axis::Vertical,
            scroll,
        ))
    }
}

impl EventEmitter<TaskEvent> for Matrix {}
impl Focusable for Matrix {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for Matrix {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .bg(t.background)
            .text_color(t.text)
            .text_size(FONT_UI_SMALL)
            .children([true, false].into_iter().zip(&self.scrolls).map(|(important, [urgent, later])| {
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.cell(important, true, urgent, cx))
                    .child(self.cell(important, false, later, cx))
            }))
    }
}

#[cfg(test)]
#[path = "matrix_tests.rs"]
mod matrix_tests;
