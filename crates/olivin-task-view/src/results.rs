//! A `tasks` fence. The host opens the dialog for `Edit` with an unchanged task;
//! `Edit` with a changed task requests a guarded write instead.
use std::{collections::HashSet, rc::Rc, time::Duration};

use chrono::{NaiveDate, TimeDelta};
use gpui::{
    Axis, ClipboardItem, Context, Div, Entity, EntityId, EventEmitter, FontWeight, MouseButton, ScrollHandle, Task,
    Window, div, prelude::*, px,
};
use olivin_editor::{Editor, EditorEvent};
use olivin_tasks::{
    Priority, StatusSet, TaskLine,
    dates::parse_day,
    line::{self, DateCommand, DateField, Postpone},
    query::{self, ColumnEdit, Group, Layout, Results, Row, TaskItem},
};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_S, icon, icon_button, scrollbar, theme, tooltip};

use crate::{TaskEvent, TaskRef};

struct Leaf {
    headings: Vec<String>,
    edit: Option<ColumnEdit>,
    rows: Vec<(usize, TaskItem)>,
}

struct Target {
    source: TaskRef,
    task: TaskLine,
}

impl Target {
    fn edit(&self, task: TaskLine) -> TaskEvent {
        TaskEvent::Edit(self.source.clone(), task)
    }
}

#[derive(Clone, Copy)]
enum Menu {
    Status,
    Date(DateField, NaiveDate, bool),
    Pick(DateField),
}

struct Drag {
    view: EntityId,
    target: Rc<Target>,
}

struct Ghost(String);
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().w(px(280.)).truncate().opacity(0.8).bg(theme(cx).surface).text_color(theme(cx).text).child(self.0.clone())
    }
}

pub struct ResultsView {
    leaves: Vec<Leaf>,
    list_scroll: ScrollHandle,
    board_scroll: ScrollHandle,
    column_scrolls: Vec<ScrollHandle>,
    expanded: HashSet<(olivin_core::VaultPath, usize)>,
    total: usize,
    explanation: Option<String>,
    error: Option<String>,
    layout: Layout,
    today: NaiveDate,
    statuses: StatusSet,
    postpone: Postpone,
    filter: Entity<Editor>,
    date: Entity<Editor>,
    menu: Option<(Rc<Target>, Menu)>,
    hold: Option<Task<()>>,
}

impl EventEmitter<TaskEvent> for ResultsView {}

impl ResultsView {
    pub fn new(results: Results<'_>, layout: Layout, today: NaiveDate, cx: &mut Context<Self>) -> Self {
        let input = |placeholder, cx: &mut Context<Self>| {
            let editor = cx.new(|cx| Editor::single_line(String::new(), placeholder, cx));
            cx.subscribe(&editor, |this, editor, event, cx| {
                if matches!(event, EditorEvent::Changed) {
                    if editor == this.filter {
                        this.menu = None;
                    }
                    cx.notify();
                }
            })
            .detach();
            editor
        };
        let mut view = Self {
            leaves: Vec::new(),
            list_scroll: ScrollHandle::new(),
            board_scroll: ScrollHandle::new(),
            column_scrolls: Vec::new(),
            expanded: HashSet::new(),
            total: 0,
            explanation: None,
            error: None,
            layout: Layout::default(),
            today,
            statuses: StatusSet::default(),
            postpone: Postpone::default(),
            filter: input("Filter tasks", cx),
            date: input("Date or phrase", cx),
            menu: None,
            hold: None,
        };
        view.set_results(results, layout, today, cx);
        view
    }

    pub fn set_results(&mut self, results: Results<'_>, layout: Layout, today: NaiveDate, cx: &mut Context<Self>) {
        self.menu = None;
        self.hold = None;
        self.error = None;
        self.layout = layout;
        self.today = today;
        self.total = results.total;
        self.explanation = results.explanation;
        if self.layout.columns.is_some() {
            self.column_scrolls.resize_with(results.groups.len(), ScrollHandle::new);
        }
        self.leaves = results
            .groups
            .into_iter()
            .map(|g| Leaf {
                headings: g.headings,
                edit: g.column_edit,
                rows: g.rows.into_iter().map(|r| (r.depth, r.item.clone())).collect(),
            })
            .collect();
        cx.notify();
    }

    pub fn set_errors(&mut self, errors: &[query::Error], cx: &mut Context<Self>) {
        self.menu = None;
        self.hold = None;
        self.leaves.clear();
        self.explanation = None;
        self.error = Some(query::diagnostics(errors));
        cx.notify();
    }

    pub fn configure(&mut self, statuses: StatusSet, postpone: Postpone, cx: &mut Context<Self>) {
        self.statuses = statuses;
        self.postpone = postpone;
        self.menu = None;
        cx.notify();
    }

    // Reborrow the snapshot so copy and paint use the very same filtered tree.
    fn visible(&self, cx: &gpui::App) -> Results<'_> {
        let needle =
            if self.layout.visible("toolbar") { self.filter.read(cx).text().to_lowercase() } else { String::new() };
        let mut roots = HashSet::new();
        let mut groups = Vec::new();
        for leaf in &self.leaves {
            let mut rows = Vec::new();
            let mut count = 0;
            let mut show = false;
            for &(depth, ref item) in &leaf.rows {
                if depth == 0 {
                    show = needle.is_empty() || item.task.description.to_lowercase().contains(&needle);
                    if show {
                        count += 1;
                        if !needle.is_empty() {
                            roots.insert((&item.path, item.line));
                        }
                    }
                }
                if show {
                    rows.push(Row { item, depth });
                }
            }
            if !rows.is_empty() {
                groups.push(Group { headings: leaf.headings.clone(), column_edit: leaf.edit.clone(), rows, count });
            }
        }
        Results {
            groups,
            total: if needle.is_empty() { self.total } else { roots.len() },
            explanation: self.explanation.clone(),
        }
    }

    fn show(&mut self, target: &Rc<Target>, menu: Menu, cx: &mut Context<Self>) {
        self.hold = None;
        if matches!(menu, Menu::Pick(_)) {
            self.date.update(cx, |input, cx| input.set_text(String::new(), cx));
        }
        self.menu = Some((target.clone(), menu));
        cx.notify();
    }

    fn choose_date(&mut self, field: DateField, day: Option<NaiveDate>, postpone: bool, cx: &mut Context<Self>) {
        if let Some((target, _)) = self.menu.take() {
            if let Some(day) = day.filter(|_| postpone) {
                cx.emit(TaskEvent::Postpone(target.source.clone(), day));
            } else {
                let command = day.map_or(DateCommand::Remove, DateCommand::Set);
                let changed = line::change_date(&target.task, field, command, &self.statuses);
                if changed != target.task {
                    cx.emit(target.edit(changed));
                }
            }
        }
        cx.notify();
    }

    fn menu(&self, target: &Rc<Target>, menu: Menu, cx: &Context<Self>) -> Div {
        let colors = theme(cx);
        let button = |label: String| {
            div()
                .id(gpui::SharedString::from(label.clone()))
                .px(px(6.))
                .h(px(26.))
                .rounded(RADIUS_S)
                .cursor_pointer()
                .hover(|s| s.bg(colors.surface_hover))
                .debug_selector(|| format!("choice:{label}"))
                .child(label)
        };
        let bar = div().flex().flex_none().items_center().flex_wrap().bg(colors.surface).child(
            icon_button("close", IconName::Close, cx).debug_selector(|| "close".into()).on_click(cx.listener(
                |this, _, _, cx| {
                    this.menu = None;
                    cx.notify();
                },
            )),
        );
        match menu {
            Menu::Status => bar.children(self.statuses.statuses.iter().map(|status| {
                let symbol = status.symbol;
                button(format!("[{symbol}] {}", status.name)).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((target, _)) = this.menu.take() {
                        cx.emit(TaskEvent::SetStatus(target.source.clone(), symbol));
                    }
                    cx.notify();
                }))
            })),
            Menu::Date(field, first, postpone) => {
                let step = if history(field) { -1 } else { 1 };
                bar.children((0..6).filter_map(|i| first.checked_add_signed(TimeDelta::days(i * step))).map(|day| {
                    button(day.to_string())
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_date(field, Some(day), postpone, cx)))
                }))
                .child(button("Other date…".into()).on_click(cx.listener({
                    let target = target.clone();
                    move |this, _, _, cx| this.show(&target, Menu::Pick(field), cx)
                })))
                .child(
                    button("Remove".into())
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_date(field, None, false, cx))),
                )
            }
            Menu::Pick(field) => {
                let input = self.date.read(cx).text();
                let day = parse_day(input, self.today);
                bar.child(format!("{field:?}"))
                    .child(div().w(px(200.)).h(px(28.)).debug_selector(|| "date-input".into()).child(self.date.clone()))
                    .when_some(day, |bar, day| {
                        bar.child(
                            button(format!("Set {day}")).on_click(
                                cx.listener(move |this, _, _, cx| this.choose_date(field, Some(day), false, cx)),
                            ),
                        )
                    })
                    .when(day.is_none() && !input.is_empty(), |bar| {
                        bar.child(div().text_color(colors.error).child("Invalid date"))
                    })
            }
        }
    }

    fn fields(&self, item: &TaskItem, target: &Rc<Target>, cx: &Context<Self>) -> Div {
        let colors = theme(cx);
        let task = &item.task;
        let mut fields =
            div().flex().items_center().gap(px(4.)).text_size(FONT_UI_SMALLER).text_color(colors.text_muted);
        let dataview = line::dialect(&item.markdown, Default::default()) == olivin_tasks::Dialect::Dataview;
        let priority = match task.priority {
            Priority::Highest => "🔺",
            Priority::High => "⏫",
            Priority::Medium => "🔼",
            Priority::Normal => "",
            Priority::Low => "🔽",
            Priority::Lowest => "⏬",
        };
        if self.layout.visible("priority") && !priority.is_empty() {
            let label =
                if dataview { format!("[priority:: {:?}]", task.priority).to_lowercase() } else { priority.into() };
            fields = fields.child(div().id("priority").tooltip(tooltip(format!("{:?}", task.priority))).child(label));
        }
        for (key, symbol, value) in [
            ("id", "🆔", task.id.clone()),
            ("estimate", "⏱️", task.estimate.map(olivin_tasks::line::format_estimate)),
            ("depends on", "⛔", (!task.depends_on.is_empty()).then(|| task.depends_on.join(", "))),
            ("recurrence rule", "🔁", task.recurrence.clone()),
            ("on completion", "🏁", task.on_completion.clone()),
        ] {
            if self.layout.visible(key)
                && let Some(value) = value
            {
                let field = div().id(key).flex().items_center().tooltip(tooltip(format!("{key}: {value}")));
                if dataview {
                    let name = match key {
                        "depends on" => "dependsOn",
                        "recurrence rule" => "repeat",
                        "on completion" => "onCompletion",
                        _ => key,
                    };
                    fields = fields.child(field.child(format!("[{name}:: {value}]")));
                    continue;
                }
                let field = if key == "recurrence rule" {
                    field.child(icon(IconName::Refresh).size(px(14.)).text_color(colors.text_muted))
                } else {
                    field.child(symbol)
                };
                fields = fields.child(field.when(!self.layout.short, |field| field.child(value)));
            }
        }
        use DateField::*;
        for (field, key, symbol) in [
            (Created, "created date", "➕"),
            (Start, "start date", "🛫"),
            (Scheduled, "scheduled date", "⏳"),
            (Due, "due date", "📅"),
            (Done, "done date", "✅"),
            (Cancelled, "cancelled date", "❌"),
        ] {
            if self.layout.visible(key)
                && let Some(day) = field.get(task)
            {
                let color = if field == Due && day < self.today {
                    colors.error
                } else if day == self.today {
                    colors.warning
                } else {
                    colors.text_muted
                };
                let display = line::format_time(
                    day,
                    task.times.get(&field).copied(),
                    if dataview { olivin_tasks::Dialect::Dataview } else { olivin_tasks::Dialect::Emoji },
                );
                let first = if history(field) { day.pred_opt() } else { day.max(self.today).succ_opt() };
                let pick = target.clone();
                let shift = target.clone();
                let date = div()
                    .id(key)
                    .debug_selector(|| key.into())
                    .flex()
                    .items_center()
                    .text_color(color)
                    .cursor_pointer()
                    .tooltip(tooltip(format!("{key}: {display}")))
                    .on_click(cx.listener(move |this, _, _, cx| this.show(&pick, Menu::Pick(field), cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, _, cx| {
                            this.show(&shift, Menu::Date(field, first.unwrap_or(day), false), cx)
                        }),
                    );
                fields = fields.child(if dataview {
                    let name = if field == Done { "completion" } else { key.trim_end_matches(" date") };
                    date.child(format!("[{name}:: {display}]"))
                } else if self.layout.short {
                    date.child(symbol)
                } else {
                    date.child(icon(IconName::Calendar).size(px(14.)).text_color(color)).child(display)
                });
            }
        }
        fields.when(self.layout.visible("urgency"), |d| d.child(format!("{:.2}", query::urgency(task, self.today))))
    }

    fn actions(&self, item: &TaskItem, target: &Rc<Target>, cx: &Context<Self>) -> Div {
        let mut actions = div().flex().flex_none().opacity(0.).group_hover("task", |s| s.opacity(1.));
        if self.layout.visible("edit button") {
            let edit = target.clone();
            actions = actions.child(
                icon_button("edit", IconName::Edit, cx)
                    .debug_selector(|| "edit".into())
                    .tooltip(tooltip("Edit task"))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(edit.edit(edit.task.clone())))),
            );
        }
        if self.layout.visible("postpone button")
            && item.invalid_dates.is_empty()
            && let Some((field, day)) = line::postpone_target(&item.task, &self.statuses, self.today, self.postpone)
        {
            let menu = Menu::Date(field, day, true);
            let right = target.clone();
            let hold = target.clone();
            let click = target.clone();
            actions = actions.child(
                icon_button("postpone", IconName::ArrowRight, cx)
                    .debug_selector(|| "postpone".into())
                    .tooltip(tooltip(format!("Postpone {field:?} to {day}")))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.show(&right, menu, cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            let hold = hold.clone();
                            this.hold = Some(cx.spawn(async move |view, cx| {
                                cx.background_executor().timer(Duration::from_millis(500)).await;
                                let _ = view.update(cx, |this, cx| this.show(&hold, menu, cx));
                            }));
                        }),
                    )
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.hold = None))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.hold.take().is_some() {
                            cx.emit(TaskEvent::Postpone(click.source.clone(), day));
                        }
                    })),
            );
        }
        actions
    }

    fn row(&self, row: &Row, index: usize, writable: bool, cx: &Context<Self>) -> impl IntoElement {
        let colors = theme(cx);
        let item = row.item;
        let task = &item.task;
        let target = Rc::new(Target {
            source: TaskRef { path: item.path.clone(), line: item.line, text: item.markdown.clone() },
            task: task.clone(),
        });
        let columns = self.layout.columns.is_some();
        let mut line = div()
            .id(("row", index))
            .group("task")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .min_h(px(28.))
            .pl(px(16. * row.depth as f32))
            .when(columns, |d| d.flex_wrap().p(px(4.)).bg(colors.surface).rounded(RADIUS_S))
            .hover(|s| s.bg(colors.surface_hover))
            .debug_selector(|| format!("task:{}", item.line));
        if item.list_item {
            return line.child("•").child(task.description.clone());
        }
        let toggle = target.clone();
        let status = target.clone();
        let checked = task.status == 'x';
        let checkbox = div()
            .id("box")
            .debug_selector(|| "box".into())
            .size(px(16.))
            .flex_none()
            .flex()
            .justify_center()
            .items_center()
            .border_1()
            .border_color(colors.text_muted)
            .rounded(RADIUS_S)
            .cursor_pointer()
            .text_color(colors.text_muted)
            .when(checked, |d| d.bg(colors.accent).child(icon(IconName::Check).text_color(colors.background)))
            .when(!checked && task.status != ' ', |d| d.child(task.status.to_string()))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(TaskEvent::Toggle(toggle.source.clone()))))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.show(&status, Menu::Status, cx)));
        let description =
            if self.layout.visible("tags") { task.description.clone() } else { item.description_without_tags() };
        let key = (item.path.clone(), item.line);
        let expanded = self.expanded.contains(&key);
        if !item.continuation.is_empty() {
            line = line.child(
                div()
                    .id("fold")
                    .debug_selector(|| "fold".into())
                    .cursor_pointer()
                    .child(icon(if expanded { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(14.)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded.remove(&key) {
                            this.expanded.insert(key.clone());
                        }
                        cx.notify();
                    })),
            );
        }
        line = line
            .child(checkbox)
            .child(
                div()
                    .id("description")
                    .min_w(px(28.))
                    .flex_1()
                    .tooltip(tooltip(description.clone()))
                    .child(div().truncate().child(description))
                    .when(expanded, |d| {
                        d.child(
                            div()
                                .debug_selector(|| "continuation".into())
                                .text_color(colors.text_muted)
                                .text_size(FONT_UI_SMALLER)
                                .child(item.continuation.join("\n")),
                        )
                    }),
            )
            .child(
                self.fields(item, &target, cx).when(columns, |d| d.flex_wrap()).when(!columns, |d| d.overflow_hidden()),
            );
        if self.layout.visible(if row.depth == 0 { "backlink" } else { "nested backlink" }) {
            let source = target.clone();
            line = line.child(
                div()
                    .id("backlink")
                    .debug_selector(|| "backlink".into())
                    .text_size(FONT_UI_SMALLER)
                    .text_color(colors.text_muted)
                    .truncate()
                    .cursor_pointer()
                    .child(item.backlink())
                    .on_click(cx.listener(move |_, click: &gpui::ClickEvent, _, cx| {
                        cx.emit(TaskEvent::Open {
                            path: source.source.path.clone(),
                            line: Some(source.source.line),
                            new_tab: click.modifiers().secondary(),
                        })
                    })),
            );
        }
        line.child(self.actions(item, &target, cx)).when(writable && row.depth == 0, |line| {
            line.on_drag(Drag { view: cx.entity_id(), target }, |drag, _, _, cx| {
                cx.new(|_| Ghost(drag.target.task.description.clone()))
            })
        })
    }

    fn groups(&self, groups: &[Group], cx: &Context<Self>) -> Div {
        let colors = theme(cx);
        let columns = self.layout.columns.is_some();
        let mut body = div().flex().flex_col().when(columns, |d| d.gap(px(8.)));
        let mut previous: &[String] = &[];
        for (i, group) in groups.iter().enumerate() {
            let shared = previous.iter().zip(&group.headings).take_while(|(a, b)| a == b).count();
            for (depth, heading) in group.headings.iter().enumerate().skip(shared) {
                let count = self.layout.visible("group count") && depth + 1 == group.headings.len();
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .h(px(32.))
                        .flex_none()
                        .bg(colors.background)
                        .child(div().font_weight(FontWeight::BOLD).truncate().child(heading.clone()))
                        .when(count, |d| d.child(div().text_color(colors.text_faint).child(group.count.to_string()))),
                );
            }
            previous = &group.headings;
            body = body.child(
                div().id(("leaf", i)).flex().flex_col().flex_none().when(columns, |d| d.gap(px(8.))).children(
                    group
                        .rows
                        .iter()
                        .enumerate()
                        .map(|(index, row)| self.row(row, index, group.column_edit.is_some(), cx)),
                ),
            );
        }
        body
    }

    fn columns(&self, results: &Results, cx: &Context<Self>) -> impl IntoElement {
        let columns = results.groups.chunk_by(|a, b| a.headings.first() == b.headings.first());
        div()
            .id("board")
            .flex()
            .gap(px(12.))
            .p(px(16.))
            .size_full()
            .overflow_x_scroll()
            .track_scroll(&self.board_scroll)
            .children(columns.zip(&self.column_scrolls).enumerate().map(|(i, (groups, scroll))| {
                let edit = groups.first().and_then(|g| g.column_edit.clone());
                let column = div()
                    .id(("column", i))
                    .debug_selector(|| format!("column:{i}"))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .when_some(edit, |column, edit| {
                        column
                            .drag_over::<Drag>(|s, _, _, cx| {
                                s.bg(theme(cx).surface_hover).border_b_2().border_color(theme(cx).accent)
                            })
                            .on_drop(cx.listener(move |_, drag: &Drag, _, cx| {
                                if drag.view != cx.entity_id() {
                                    return;
                                }
                                let target = &drag.target;
                                let mut item =
                                    TaskItem::new(target.task.clone(), target.source.path.clone(), target.source.line);
                                edit.apply(&mut item);
                                if item.task != target.task {
                                    cx.emit(target.edit(item.task));
                                }
                            }))
                    })
                    .child(self.groups(groups, cx));
                div().relative().flex_none().w(px(280.)).h_full().child(column).child(scrollbar(
                    ("column-bar", i),
                    Axis::Vertical,
                    scroll,
                ))
            }))
    }
}

fn history(field: DateField) -> bool {
    matches!(field, DateField::Created | DateField::Done | DateField::Cancelled)
}

impl Render for ResultsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx);
        let results = self.visible(cx);
        let mut root = div().size_full().flex().flex_col().text_size(FONT_UI_SMALL).text_color(colors.text);
        if self.layout.visible("toolbar") || self.error.is_some() {
            root = root.child(
                div()
                    .flex()
                    .flex_none()
                    .h(px(28.))
                    .items_center()
                    .child(div().flex_1().h_full().debug_selector(|| "filter".into()).child(self.filter.clone()))
                    .child(
                        icon_button("copy", IconName::Copy, cx)
                            .debug_selector(|| "copy".into())
                            .tooltip(tooltip("Copy as Markdown"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let text = this.error.clone().unwrap_or_else(|| this.visible(cx).markdown());
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                            })),
                    ),
            );
        }
        if let Some(error) = &self.error {
            return root.child(div().text_color(colors.error).child(error.clone()));
        }
        if let Some(explanation) = &results.explanation {
            root = root.child(explanation.clone());
        }
        let count = || {
            div().flex_none().text_color(colors.text_faint).child(format!(
                "{} task{}",
                results.total,
                if results.total == 1 { "" } else { "s" }
            ))
        };
        let show = self.layout.visible("task count");
        root.when(show && self.layout.count_at_top, |d| d.child(count()))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .when(self.layout.columns.is_some(), |d| {
                        d.child(self.columns(&results, cx)).child(scrollbar(
                            "board-bar",
                            Axis::Horizontal,
                            &self.board_scroll,
                        ))
                    })
                    .when(self.layout.columns.is_none(), |d| {
                        d.child(
                            div()
                                .id("list")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.list_scroll)
                                .child(self.groups(&results.groups, cx)),
                        )
                        .child(scrollbar("list-bar", Axis::Vertical, &self.list_scroll))
                    }),
            )
            .when(show && !self.layout.count_at_top, |d| d.child(count()))
            .when_some(self.menu.as_ref(), |d, (target, menu)| d.child(self.menu(target, *menu, cx)))
    }
}

#[cfg(test)]
#[path = "results_tests.rs"]
mod results_tests;
