//! Task line editor. The host supplies the vault snapshot and commits the resulting edit atomically.
use std::collections::BTreeMap;

use chrono::NaiveDate;
use gpui::{
    App, ClickEvent, Context, DismissEvent, Div, Entity, EventEmitter, FocusHandle, Focusable, Global, KeyDownEvent,
    MouseButton, ScrollHandle, SharedString, Stateful, Window, div, prelude::*, px,
};
use olivin_editor::{Editor, EditorEvent, Mode};
use olivin_tasks::{Priority as Level, StatusSet, StatusType, TaskLine, dates::parse_day, line, recur::Rule};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_M, RADIUS_S, icon_button, theme, tooltip};

use crate::{TaskEvent, TaskRef};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Field {
    Task,
    Description,
    Priority,
    Recurrence,
    Estimate,
    Status,
    Dates,
    Start,
    Scheduled,
    Due,
    Created,
    Done,
    Cancelled,
    Dependencies,
    Before,
    After,
}
use Field::*;

impl Field {
    fn group(self) -> bool {
        matches!(self, Task | Dates | Dependencies)
    }
    fn label(self) -> &'static str {
        match self {
            Task => "Task",
            Description => "Description",
            Priority => "Priority",
            Recurrence => "Recurrence",
            Estimate => "Estimate",
            Status => "Status",
            Dates => "Dates",
            Start => "Start",
            Scheduled => "Scheduled",
            Due => "Due",
            Created => "Created",
            Done => "Done",
            Cancelled => "Cancelled",
            Dependencies => "Dependencies",
            Before => "Before this",
            After => "After this",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Description => "d",
            Priority => "p",
            Recurrence => "r",
            Estimate => "e",
            Status => "s",
            Start => "t",
            Scheduled => "h",
            Due => "u",
            Created => "c",
            Done => "o",
            Cancelled => "l",
            Before => "b",
            After => "a",
            _ => "",
        }
    }
    fn date(self) -> Option<line::DateField> {
        line::date_field(&self.label().to_ascii_lowercase())
    }
}

#[derive(Clone)]
struct Layout {
    order: Vec<Field>,
    shortcuts: bool,
}
impl Global for Layout {}
impl Default for Layout {
    fn default() -> Self {
        Self {
            order: vec![
                Task,
                Description,
                Priority,
                Recurrence,
                Estimate,
                Status,
                Dates,
                Start,
                Scheduled,
                Due,
                Created,
                Done,
                Cancelled,
                Dependencies,
                Before,
                After,
            ],
            shortcuts: true,
        }
    }
}

impl Layout {
    fn move_to(&mut self, field: Field, target: Field) {
        if field == target || field.group() != target.group() {
            return;
        }
        let mut chunks: Vec<_> = self.order.chunk_by(|_, next| field.group() && !next.group()).collect();
        let index = |f| chunks.iter().position(|chunk| chunk.first() == Some(&f));
        if let (Some(from), Some(to)) = (index(field), index(target)) {
            let moved = chunks.remove(from);
            chunks.insert(to, moved);
        }
        self.order = chunks.concat();
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().p_1().bg(theme(cx).surface).text_color(theme(cx).text).child(self.label())
    }
}

pub struct TaskDialog {
    source: Option<TaskRef>,
    task: TaskLine,
    statuses: StatusSet,
    today: NaiveDate,
    pub options: line::Settings,
    inputs: BTreeMap<Field, Entity<Editor>>,
    focus: FocusHandle,
    active: Field,
    scroll: ScrollHandle,
    layout: Layout,
    arranging: bool,
    expanded: bool,
    error: Option<String>,
    candidates: Vec<(TaskRef, TaskLine)>,
    changes: Vec<(Field, usize)>,
}

impl EventEmitter<TaskEvent> for TaskDialog {}
impl EventEmitter<DismissEvent> for TaskDialog {}
impl Focusable for TaskDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.inputs.get(&Description).map_or_else(|| self.focus.clone(), |e| e.read(cx).focus_handle(cx))
    }
}

fn replace(input: &Entity<Editor>, value: String, cx: &mut App) {
    input.update(cx, |editor, cx| {
        editor.set_text(value, cx);
        editor.move_to_end(cx);
    });
}

impl TaskDialog {
    pub fn new(
        source: Option<TaskRef>,
        mut task: TaskLine,
        statuses: &StatusSet,
        today: NaiveDate,
        cx: &mut Context<Self>,
    ) -> Self {
        if task.marker.is_empty() {
            task.marker = "- ".into();
        }
        if task.status == '\0' {
            task.status = ' ';
        }
        let layout = cx.try_global::<Layout>().cloned().unwrap_or_default();
        let mut inputs = BTreeMap::new();
        for &field in &layout.order {
            let input = match field {
                Description => cx.new(|cx| {
                    let mut e = Editor::new(task.description.clone(), cx);
                    e.set_mode(Mode::Source, cx);
                    e
                }),
                Estimate => cx.new(|cx| {
                    Editor::single_line(task.estimate.map(line::format_estimate).unwrap_or_default(), "1h30m", cx)
                }),
                Recurrence => {
                    cx.new(|cx| Editor::single_line(task.recurrence.clone().unwrap_or_default(), "every week", cx))
                }
                Before | After => cx.new(|cx| Editor::single_line(String::new(), "Find tasks…", cx)),
                _ => {
                    let Some(date) = field.date() else { continue };
                    let value = date
                        .get(&task)
                        .map(|d| line::format_time(d, task.times.get(&date).copied(), Default::default()))
                        .unwrap_or_default();
                    cx.new(|cx| Editor::single_line(value, "Date or phrase", cx))
                }
            };
            cx.subscribe(&input, move |this, input, event, cx| {
                if matches!(event, EditorEvent::Changed) {
                    let text = input.read(cx).text();
                    if field == Description && text.contains(['\r', '\n']) {
                        replace(&input, flatten(text), cx);
                    } else if field.date().is_some()
                        && text.ends_with(' ')
                        && matches!(text.trim().to_ascii_lowercase().as_str(), "td" | "tm" | "yd" | "tw" | "nw" | "we")
                        && let Some(day) = parse_day(text, this.today)
                    {
                        replace(&input, day.to_string(), cx);
                    }
                    this.active = field;
                    if matches!(field, Before | After)
                        && let Some(i) = this.visible().position(|f| f == field)
                    {
                        this.scroll.scroll_to_top_of_item(i);
                    }
                    this.error = None;
                    cx.notify();
                }
            })
            .detach();
            inputs.insert(field, input);
        }
        Self {
            source,
            task,
            statuses: statuses.clone(),
            today,
            options: line::Settings::default(),
            inputs,
            focus: cx.focus_handle(),
            active: Description,
            scroll: ScrollHandle::new(),
            layout,
            arranging: false,
            expanded: false,
            error: None,
            candidates: vec![],
            changes: vec![],
        }
    }

    /// Supply all task lines (including their original text) before editing dependencies.
    pub fn set_candidates(&mut self, mut tasks: Vec<(TaskRef, TaskLine)>, cx: &mut Context<Self>) {
        if let Some(source) = &self.source {
            tasks.retain(|(r, _)| r.path != source.path || r.line != source.line);
            tasks.sort_by_key(|(r, _)| if r.path == source.path { r.line.abs_diff(source.line) } else { usize::MAX });
        }
        self.candidates = tasks;
        self.changes.clear();
        cx.notify();
    }

    /// Host subscribes to this editor's suggestion requests with the source vault in scope.
    pub fn description_editor(&self) -> Option<&Entity<Editor>> {
        self.inputs.get(&Description)
    }

    fn text<'a>(&'a self, field: Field, cx: &'a App) -> &'a str {
        self.inputs.get(&field).map_or("", |input| input.read(cx).text())
    }

    fn linked(&self, field: Field, i: usize) -> bool {
        let Some((_, other)) = self.candidates.get(i) else { return false };
        let (first, second) = if field == Before { (other, &self.task) } else { (&self.task, other) };
        first.id.as_ref().is_some_and(|id| second.depends_on.contains(id)) ^ self.changes.contains(&(field, i))
    }

    fn event(&self, cx: &App) -> Result<TaskEvent, String> {
        let mut task = self.task.clone();
        task.description = flatten(self.text(Description, cx));
        let estimate = self.text(Estimate, cx).trim();
        task.estimate = if estimate.is_empty() {
            None
        } else {
            Some(line::parse_estimate(estimate).ok_or("Invalid estimate (use 1h30m)")?)
        };
        let rule = self.text(Recurrence, cx).trim();
        if !rule.is_empty() && Some(rule) != task.recurrence.as_deref() {
            Rule::parse(rule)?;
        }
        task.recurrence = (!rule.is_empty()).then(|| rule.to_string());
        for &field in &self.layout.order {
            if let Some(date) = field.date() {
                let (text, time) = line::split_time(self.text(field, cx).trim());
                date.set(&mut task, None);
                if !text.is_empty() {
                    let day = parse_day(text, self.today).ok_or_else(|| format!("Invalid {} date", field.label()))?;
                    date.set(&mut task, Some(day));
                    if let Some(time) = time {
                        task.times.insert(date, time);
                    }
                }
            }
        }
        let mut edits = Vec::new();
        if !self.changes.is_empty() {
            let mut lines: Vec<_> = self.candidates.iter().map(|(_, t)| t.clone()).collect();
            let own = lines.len();
            lines.push(task);
            // Apply removals first so reversing an edge doesn't produce a transient cycle.
            for add in [false, true] {
                for &(field, i) in &self.changes {
                    if self.linked(field, i) != add {
                        continue;
                    }
                    let (a, b) = if field == Before { (i, own) } else { (own, i) };
                    let (first, second) = line::dependency(&lines, a, b, add)?;
                    if let Some(line) = lines.get_mut(a) {
                        *line = first;
                    }
                    if let Some(line) = lines.get_mut(b) {
                        *line = second;
                    }
                }
            }
            task = lines.pop().ok_or("Missing task")?;
            for ((reference, old), new) in self.candidates.iter().zip(lines) {
                if *old != new {
                    edits.push((reference.clone(), new));
                }
            }
        }
        match &self.source {
            Some(r) if edits.is_empty() => Ok(TaskEvent::Edit(r.clone(), task)),
            Some(r) => {
                edits.insert(0, (r.clone(), task));
                Ok(TaskEvent::EditLines(edits))
            }
            None if edits.is_empty() => Ok(TaskEvent::Create(task)),
            None => Err("Create this task first to update other lines".into()),
        }
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        match self.event(cx) {
            Ok(event) => cx.emit(event),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }

    fn cycle(&mut self, field: Field, back: bool, cx: &mut Context<Self>) {
        if field == Priority {
            let values = [Level::Highest, Level::High, Level::Medium, Level::Normal, Level::Low, Level::Lowest];
            if let Some(p) = adjacent(&values, self.task.priority, back) {
                self.task.priority = p;
            }
        } else {
            let values: Vec<_> = self.statuses.statuses.iter().map(|s| s.symbol).collect();
            let Some(status) = adjacent(&values, self.task.status, back) else { return };
            let old = self.statuses.kind(self.task.status);
            let new = self.statuses.kind(status);
            self.task.status = status;
            for (field, kind) in [(Done, StatusType::Done), (Cancelled, StatusType::Cancelled)] {
                if old != new
                    && (old == kind || new == kind)
                    && let Some(input) = self.inputs.get(&field)
                {
                    let Some(date) = field.date() else { continue };
                    date.set(&mut self.task, None);
                    if new == kind {
                        self.options.stamp(&mut self.task, date, self.today);
                    }
                    let value = date
                        .get(&self.task)
                        .map(|d| line::format_time(d, self.task.times.get(&date).copied(), Default::default()))
                        .unwrap_or_default();
                    replace(input, value, cx);
                }
            }
        }
        cx.notify();
    }

    fn visible(&self) -> impl Iterator<Item = Field> + '_ {
        self.layout.order.iter().copied().filter(|f| self.arranging || !f.group())
    }

    fn select(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        self.active = field;
        if !self.arranging
            && let Some(input) = self.inputs.get(&field)
        {
            input.read(cx).focus_handle(cx).focus(window);
        } else {
            self.focus.focus(window);
        }
        if let Some(i) = self.visible().position(|f| f == field) {
            self.scroll.scroll_to_item(i);
        }
        cx.notify();
    }

    fn reorder(&mut self, field: Field, target: Field, window: &mut Window, cx: &mut Context<Self>) {
        self.layout.move_to(field, target);
        cx.set_global(self.layout.clone());
        self.select(field, window, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let key = k.key.as_str();
        if self.description_editor().is_some_and(|input| {
            let editor = input.read(cx);
            editor.focus_handle(cx).is_focused(window) && editor.suggestions_shown()
        }) {
            return;
        }
        let back = matches!(key, "left" | "up");
        match key {
            "escape" => cx.emit(DismissEvent),
            "enter" => self.apply(cx),
            "tab" => {
                let rows = self.visible().collect::<Vec<_>>();
                if let Some(next) = adjacent(&rows, self.active, k.modifiers.shift) {
                    self.select(next, window, cx);
                }
            }
            "left" | "right" | "up" | "down" if self.arranging => {
                let rows = self.visible().filter(|f| f.group() == self.active.group()).collect::<Vec<_>>();
                if let Some(target) = adjacent(&rows, self.active, back) {
                    self.reorder(self.active, target, window, cx);
                }
            }
            "left" | "right" | "up" | "down" if matches!(self.active, Priority | Status) => {
                self.cycle(self.active, back, cx)
            }
            _ if self.layout.shortcuts && k.modifiers.alt && (!cfg!(target_os = "macos") || k.modifiers.control) => {
                let field = self.visible().find(|f| f.key() == key);
                let Some(field) = field else { return };
                self.select(field, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }
}

fn flatten(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

fn adjacent<T: Copy + Eq>(values: &[T], value: T, back: bool) -> Option<T> {
    let Some(i) = values.iter().position(|v| *v == value) else { return values.first().copied() };
    let next = if back { i.checked_sub(1).unwrap_or(values.len() - 1) } else { (i + 1) % values.len() };
    values.get(next).copied()
}

fn button(id: &'static str, label: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let t = theme(cx);
    div()
        .id(id)
        .debug_selector(|| id.into())
        .flex()
        .items_center()
        .justify_center()
        .rounded(RADIUS_S)
        .h(px(28.))
        .px_2()
        .bg(t.control)
        .hover(|s| s.bg(if id == "apply" { t.accent_hover } else { t.control_hover }))
        .cursor_pointer()
        .child(label.into())
}

impl TaskDialog {
    fn links(&self, field: Field, cx: &Context<Self>) -> Div {
        let query = self.text(field, cx).trim();
        let mut picker = div().flex().flex_col();
        let mut matches = if query.is_empty() {
            Vec::new()
        } else {
            line::dependency_matches(self.candidates.iter().map(|(_, task)| task), query)
        }
        .into_iter()
        .peekable();
        for (i, (reference, task)) in self.candidates.iter().enumerate() {
            let linked = self.linked(field, i);
            let found = matches.next_if(|item| std::ptr::eq(*item, task)).is_some();
            if !found && !linked {
                continue;
            }
            let mark = if linked { "−" } else { "+" };
            picker = picker.child(
                div()
                    .id((field.label(), i))
                    .debug_selector(|| format!("{field:?}-{i}"))
                    .h(px(28.))
                    .truncate()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme(cx).surface_hover))
                    .tooltip(tooltip(reference.path.as_str().to_owned()))
                    .child(format!("{mark} {}", task.description))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.changes.contains(&(field, i)) {
                            this.changes.retain(|v| *v != (field, i));
                        } else {
                            this.changes.push((field, i));
                        }
                        if let Some(input) = this.inputs.get(&field) {
                            replace(input, String::new(), cx);
                        }
                        this.error = None;
                        cx.notify();
                    })),
            );
        }
        picker
    }

    fn row(&self, field: Field, cx: &Context<Self>) -> Div {
        let t = theme(cx);
        let active = field == self.active;
        let row = div().flex().items_center().flex_shrink_0().py(px(2.)).min_h(px(32.));
        if self.arranging {
            return row.child(
                div()
                    .id(field.label())
                    .debug_selector(|| format!("move-{field:?}"))
                    .w_full()
                    .h(px(28.))
                    .rounded(RADIUS_S)
                    .pl(if field.group() { px(4.) } else { px(24.) })
                    .when(field.group(), |s| s.bg(t.background))
                    .when(active, |s| s.bg(t.selection))
                    .child(format!("↕  {}", field.label()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| this.select(field, window, cx)),
                    )
                    .on_drag(field, |f, _, _, cx| cx.new(|_| *f))
                    .on_drop(cx.listener(move |this, from: &Field, window, cx| this.reorder(*from, field, window, cx))),
            );
        }
        let label = div()
            .flex()
            .gap_1()
            .w(px(120.))
            .flex_shrink_0()
            .text_color(t.text_muted)
            .child(field.label())
            .when(self.layout.shortcuts, |s| s.child(div().underline().child(field.key())));
        let row = row.child(label);
        if matches!(field, Priority | Status) {
            let value = if field == Priority {
                format!("{:?}", self.task.priority)
            } else {
                self.statuses.get(self.task.status).map_or_else(|| self.task.status.to_string(), |s| s.name.clone())
            };
            return row.child(
                button(field.label(), value, cx).when(active, |s| s.border_1().border_color(t.accent)).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.select(field, window, cx);
                        this.cycle(field, false, cx);
                    }),
                ),
            );
        }
        let Some(input) = self.inputs.get(&field) else { return row };
        let height = if field == Description { if self.expanded { 192. } else { 96. } } else { 28. };
        let editor = div()
            .flex_1()
            .min_w_0()
            .h(px(height))
            .debug_selector(|| format!("input-{field:?}"))
            .rounded(RADIUS_S)
            .overflow_hidden()
            .border_1()
            .border_color(if active { t.accent } else { t.border })
            .capture_any_mouse_down(cx.listener(move |this, _, _, cx| {
                this.active = field;
                cx.notify();
            }))
            .child(input.clone());
        let mut control = div().flex().items_center().gap_1().child(editor);
        match field {
            Description => {
                let input = input.clone();
                control = control
                    .on_drop(move |text: &String, _, cx| input.update(cx, |e, cx| e.insert(&flatten(text), cx)))
                    .child(
                        button("resize", if self.expanded { "−" } else { "+" }, cx)
                            .tooltip(tooltip("Resize description"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.expanded = !this.expanded;
                                cx.notify();
                            })),
                    );
            }
            Recurrence | Estimate | Before | After => (),
            _ => {
                for (id, label, step) in [("previous", "−", -1), ("today", "Today", 0), ("next", "+", 1)] {
                    control =
                        control.child(button(id, label, cx).debug_selector(|| format!("{id}-{field:?}")).on_click(
                            cx.listener(move |this, _, window, cx| {
                                let (text, time) = line::split_time(this.text(field, cx));
                                let date = parse_day(text, this.today).unwrap_or(this.today);
                                let day = match step {
                                    -1 => date.pred_opt(),
                                    1 => date.succ_opt(),
                                    _ => Some(this.today),
                                };
                                if let Some(day) = day
                                    && let Some(input) = this.inputs.get(&field)
                                {
                                    replace(input, line::format_time(day, time, Default::default()), cx);
                                }
                                this.error = None;
                                this.select(field, window, cx);
                            }),
                        ));
                }
            }
        }
        row.child(
            div()
                .id(field.label())
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .child(control)
                .when(matches!(field, Before | After), |s| s.child(self.links(field, cx))),
        )
    }
}

impl Render for TaskDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        let close = cx.listener(|_: &mut Self, _: &ClickEvent, _, cx| cx.emit(DismissEvent));
        let header = div()
            .track_focus(&self.focus)
            .flex()
            .h(px(44.))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .child(div().flex_1().child(if self.source.is_some() { "Edit task" } else { "Create task" }))
            .when(self.arranging, |s| {
                s.child(button("reset", "Reset", cx).on_click(cx.listener(|this, _, _, cx| {
                    this.layout = Layout::default();
                    cx.set_global(this.layout.clone());
                    cx.notify();
                })))
                .child(
                    button("shortcuts", if self.layout.shortcuts { "Shortcuts on" } else { "Shortcuts off" }, cx)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.layout.shortcuts = !this.layout.shortcuts;
                            cx.set_global(this.layout.clone());
                            cx.notify();
                        })),
                )
            })
            .child(
                icon_button("gear", IconName::Settings, cx)
                    .debug_selector(|| "gear".into())
                    .tooltip(tooltip("Arrange fields"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.arranging = !this.arranging;
                        this.select(if this.active.group() { Description } else { this.active }, window, cx);
                    })),
            )
            .child(icon_button("close", IconName::Close, cx).debug_selector(|| "close".into()).on_click(close));
        let body = div()
            .id("task-fields")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(self.visible().map(|field| self.row(field, cx)));
        let footer = div()
            .flex()
            .h(px(48.))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .child(div().flex_1().text_color(t.error).children(self.error.clone()))
            .child(button("cancel", "Cancel", cx).on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))))
            .child(
                button("apply", "Apply", cx)
                    .bg(t.accent)
                    .text_color(t.on_accent)
                    .on_click(cx.listener(|this, _, _, cx| this.apply(cx))),
            );
        div()
            .size_full()
            .p(px(32.))
            .flex()
            .justify_center()
            .items_center()
            .bg(t.scrim)
            .occlude()
            .capture_key_down(cx.listener(Self::key))
            .child(
                div()
                    .relative()
                    .w(px(560.))
                    .max_w_full()
                    .h(px(600.))
                    .max_h_full()
                    .flex()
                    .flex_col()
                    .px(px(12.))
                    .text_size(FONT_UI_SMALL)
                    .text_color(t.text)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .rounded(RADIUS_M)
                    .shadow_lg()
                    .on_mouse_down_out(cx.listener(|_, _, _, cx| {
                        cx.emit(DismissEvent);
                        cx.stop_propagation();
                    }))
                    .child(header)
                    .child(body)
                    .child(olivin_ui::scrollbar("task-fields-bar", gpui::Axis::Vertical, &self.scroll))
                    .child(footer),
            )
    }
}

#[cfg(test)]
#[path = "dialog_tests.rs"]
mod dialog_tests;
