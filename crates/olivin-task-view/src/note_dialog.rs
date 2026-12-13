//! Task note form. The host owns the vault, form preferences and note body.
use crate::TaskEvent;
use chrono::{Datelike, Days, Months, NaiveDate};
use gpui::{prelude::*, *};
use olivin_core::{Edit, VaultPath};
use olivin_editor::{Editor, EditorEvent, Mode};
use olivin_tasks::{
    TaskNote,
    capture::{self, CaptureSettings, Captured, Suggestion},
    model::{Dependency, Reminder},
    notes::{self, FieldKind, FieldMap, Form, Preferences},
    rrule::{self, Action, Rule},
    time,
};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_M, RADIUS_S, scrollbar, theme};
use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
    time::Duration,
};

#[cfg(test)]
#[path = "note_dialog_tests.rs"]
mod note_dialog_tests;

fn standard_form() -> Form {
    let mut form = Form::default();
    for (name, keys) in [
        ("Task", "title status priority tags contexts projects timeEstimate archived"),
        ("Dates", "scheduled due completedDate recurrence recurrence_anchor complete_instances skipped_instances"),
        ("Links", "blockedBy attachments"),
        ("Alerts", "reminders"),
        ("History", "dateCreated dateModified timeEntries"),
    ] {
        form.groups.push((name.into(), keys.split_whitespace().map(str::to_owned).collect()));
    }
    form.required.insert("title".into());
    form
}

fn value(t: &TaskNote, key: &str) -> String {
    match key {
        "title" => t.title.clone(),
        "priority" => t.priority.clone(),
        "status" => t.status.clone(),
        "tags" => t.tags.join(", "),
        "contexts" => t.contexts.join(", "),
        "projects" => t.projects.join(", "),
        "timeEstimate" => t.time_estimate.map(|n| n.to_string()).unwrap_or_default(),
        "due" => t.due.clone().unwrap_or_default(),
        "scheduled" => t.scheduled.clone().unwrap_or_default(),
        "recurrence" => t.recurrence.clone().unwrap_or_default(),
        "recurrence_anchor" => t.recurrence_anchor.clone().unwrap_or_default(),
        "completedDate" => t.completed_date.clone().unwrap_or_default(),
        "dateCreated" => t.date_created.clone().unwrap_or_default(),
        "dateModified" => t.date_modified.clone().unwrap_or_default(),
        "complete_instances" => t.complete_instances.join(", "),
        "skipped_instances" => t.skipped_instances.join(", "),
        _ => t
            .extra
            .get(key)
            .map(|v| {
                if let Some(items) = v.as_array() {
                    items.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                } else {
                    v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string())
                }
            })
            .unwrap_or_default(),
    }
}

fn optional(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_owned())
}

/// The selected form and completion sources can be supplied by the vault before opening the dialog.
pub struct TaskNoteDialog {
    path: Option<VaultPath>,
    original: TaskNote,
    task: TaskNote,
    map: FieldMap,
    settings: CaptureSettings,
    today: NaiveDate,
    pub first_weekday: chrono::Weekday,
    calendar: Option<(String, NaiveDate)>,
    chosen: Option<NaiveDate>,
    form: Form,
    page: usize,
    fields_scroll: ScrollHandle,
    suggestions_scroll: ScrollHandle,
    editors: BTreeMap<String, Entity<Editor>>,
    raw: Entity<Editor>,
    parsed: Captured,
    previous_line: String,
    resolved: BTreeMap<String, VaultPath>,
    manual: HashSet<String>,
    invalid: HashSet<String>,
    choices: BTreeMap<String, Vec<Suggestion>>,
    suggestions: Vec<Suggestion>,
    selected: usize,
    replace: Range<usize>,
    pub enter_saves: bool,
    pub keep_due_offset: bool,
    pub default_status: String,
    error: String,
    reminder: Option<Reminder>,
    repeat_confirm: bool,
    undo: Option<(TaskNote, Task<()>)>,
    _keys: Subscription,
}
impl EventEmitter<TaskEvent> for TaskNoteDialog {}
impl EventEmitter<DismissEvent> for TaskNoteDialog {}
impl Focusable for TaskNoteDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.raw.focus_handle(cx)
    }
}

impl TaskNoteDialog {
    pub fn new(
        path: Option<VaultPath>,
        task: TaskNote,
        map: &FieldMap,
        settings: &CaptureSettings,
        today: NaiveDate,
        cx: &mut Context<Self>,
    ) -> Self {
        let raw = cx.new(|cx| {
            if path.is_some() {
                return Editor::single_line(task.title.clone(), "Title", cx);
            }
            let mut editor = Editor::new(task.title.clone(), cx);
            editor.set_mode(Mode::Source, cx);
            editor.move_to_end(cx);
            editor
        });
        cx.subscribe(&raw, |this, _, event, cx| {
            if matches!(event, EditorEvent::Changed) {
                this.capture(cx)
            }
        })
        .detach();
        let view = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let _ = view.update(cx, |this, cx| this.key(&event.keystroke, window, cx));
        });
        let mut choices = BTreeMap::new();
        for (key, items) in [
            ("tag", &task.tags),
            ("context", &task.contexts),
            ("project", &task.projects),
            ("status", &settings.statuses),
            ("priority", &settings.priorities),
        ] {
            choices.insert(
                key.into(),
                items.iter().map(|s| Suggestion { value: s.clone(), label: s.clone(), tokens: vec![] }).collect(),
            );
        }
        let mut dialog = Self {
            path,
            original: task.clone(),
            task,
            map: map.clone(),
            settings: settings.clone(),
            today,
            first_weekday: chrono::Weekday::Mon,
            calendar: None,
            chosen: None,
            form: standard_form(),
            page: 0,
            fields_scroll: ScrollHandle::new(),
            suggestions_scroll: ScrollHandle::new(),
            editors: BTreeMap::new(),
            raw,
            parsed: Captured::default(),
            previous_line: String::new(),
            resolved: BTreeMap::new(),
            manual: HashSet::new(),
            invalid: HashSet::new(),
            choices,
            suggestions: vec![],
            selected: 0,
            replace: 0..0,
            enter_saves: true,
            keep_due_offset: true,
            default_status: "open".into(),
            error: String::new(),
            reminder: None,
            repeat_confirm: false,
            undo: None,
            _keys: keys,
        };
        dialog.sync_custom();
        dialog
    }

    /// Seed a new task from `notes::convert`. The host keeps the original prefix for link insertion.
    /// Existing alias targets are handled in place by `notes::convert_existing`, not by this dialog.
    pub fn prefill(&mut self, selection: &notes::Conversion, cx: &mut Context<Self>) {
        if self.path.is_some() || selection.target.is_some() {
            return;
        }
        let mut text = selection.source.clone();
        if !selection.details.is_empty() {
            text.push('\n');
            text.push_str(&selection.details);
        }
        self.raw.update(cx, |editor, cx| {
            editor.set_text(text, cx);
            editor.move_to_end(cx);
        });
        self.capture(cx);
    }

    pub fn set_preferences(&mut self, prefs: &Preferences, cx: &mut Context<Self>) {
        let form = if self.path.is_some() { &prefs.edit } else { &prefs.create };
        self.form = form.clone();
        if self.form.groups.is_empty() {
            self.form.groups = standard_form().groups;
        }
        self.sync_custom();
        self.page = 0;
        cx.notify();
    }
    fn sync_custom(&mut self) {
        let keys = self
            .settings
            .field_types
            .keys()
            .chain(self.task.extra.keys())
            .filter(|k| k.as_str() != "attachments")
            .cloned()
            .collect::<HashSet<_>>();
        let mut keys: Vec<_> = keys.into_iter().collect();
        keys.sort();
        self.form.sync_custom(&keys);
    }
    /// Keys are capture selectors (tag, project, context, …) or `attachments` for the vault picker.
    pub fn set_suggestions(&mut self, key: &str, items: Vec<Suggestion>) {
        self.choices.insert(key.into(), items);
    }
    /// Resolve project links and dependency uids through the host's vault index.
    pub fn set_resolved_links(&mut self, links: BTreeMap<String, VaultPath>, cx: &mut Context<Self>) {
        self.resolved = links;
        cx.notify();
    }
    /// Body text for the host to take alongside CreateNote. It is not a YAML property.
    pub fn details(&self) -> &str {
        &self.parsed.details
    }

    fn capture(&mut self, cx: &mut Context<Self>) {
        self.undo = None;
        self.error.clear();
        let raw = self.raw.read(cx);
        if self.path.is_some() {
            self.task.title = raw.text().into();
            cx.notify();
            return;
        }
        let line = raw.text().lines().next().unwrap_or_default();
        if !self.previous_line.is_empty() {
            self.settings
                .released
                .retain(|span| line.get(span.clone()).is_some_and(|s| self.previous_line.get(span.clone()) == Some(s)));
        }
        line.clone_into(&mut self.previous_line);
        self.parsed = capture::parse(raw.text(), &self.settings, self.today);
        self.task.title.clone_from(&self.parsed.task.title);
        // Always start derived values from the supplied defaults, never the previous parse.
        let t = &self.parsed.task;
        for (key, slot, defaults, items) in [
            ("tags", &mut self.task.tags, &self.original.tags, &t.tags),
            ("projects", &mut self.task.projects, &self.original.projects, &t.projects),
            ("contexts", &mut self.task.contexts, &self.original.contexts, &t.contexts),
        ] {
            if !self.manual.contains(key) {
                slot.clone_from(defaults);
                for item in items {
                    if !slot.contains(item) {
                        slot.push(item.clone());
                    }
                }
            }
        }
        for key in ["tags", "projects", "contexts"] {
            if !self.manual.contains(key) {
                self.refresh(key, cx);
            }
        }
        for key in ["status", "priority", "timeEstimate", "due", "scheduled", "recurrence"] {
            if self.manual.contains(key) {
                continue;
            }
            let derived = value(&self.parsed.task, key);
            let text = if derived.is_empty() { value(&self.original, key) } else { derived };
            self.set(key, text, cx);
        }
        let custom: Vec<_> = self
            .settings
            .triggers
            .keys()
            .filter(|k| !matches!(k.as_str(), "tag" | "context" | "project" | "status" | "priority"))
            .cloned()
            .collect();
        for key in custom {
            if self.manual.contains(&key) {
                continue;
            }
            if let Some(v) = self.parsed.task.extra.get(&key).or_else(|| self.original.extra.get(&key)) {
                self.task.extra.insert(key.clone(), v.clone());
            } else {
                self.task.extra.shift_remove(&key);
            }
            self.refresh(&key, cx);
        }
        self.sync_custom();
        self.complete_menu(cx);
        cx.notify();
    }
    fn complete_menu(&mut self, cx: &App) {
        self.suggestions.clear();
        self.selected = 0;
        let raw = self.raw.read(cx);
        let end = raw.cursor();
        let Some(prefix) = raw.text().get(..end).filter(|s| !s.contains('\n')) else { return };
        for (start, _) in prefix.char_indices().rev() {
            if start > 0 && !prefix.get(..start).is_some_and(|s| s.ends_with(char::is_whitespace)) {
                continue;
            }
            let Some(word) = prefix.get(start..) else { continue };
            for (key, trigger) in &self.settings.triggers {
                if trigger.is_empty() || trigger.chars().count() > 10 {
                    continue;
                }
                let Some(tail) = word.strip_prefix(trigger).or_else(|| word.strip_prefix(key)?.strip_prefix(':'))
                else {
                    continue;
                };
                let Some(items) = self.choices.get(key) else { continue };
                if tail.ends_with(char::is_whitespace) {
                    return;
                }
                self.replace = end - tail.len()..end;
                self.suggestions =
                    capture::suggest(items, tail.trim_start_matches(['[', '"', ' '])).into_iter().cloned().collect();
                return;
            }
        }
    }
    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(item) = self.suggestions.get(index) else { return };
        let text = if item.value.contains(' ') && !item.value.starts_with("[[") {
            format!("\"{}\" ", item.value)
        } else {
            format!("{} ", item.value)
        };
        let edit = Edit { range: self.replace.clone(), text };
        self.raw.update(cx, |editor, cx| {
            editor.edit(&edit, cx);
            editor.move_to(edit.range.start + edit.text.len(), cx);
        });
        self.suggestions.clear();
        cx.notify();
    }
    fn key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.raw.focus_handle(cx).is_focused(window);
        if !raw && !self.editors.values().any(|e| e.focus_handle(cx).is_focused(window)) {
            return;
        }
        let menu = raw && !self.suggestions.is_empty();
        match key.key.as_str() {
            "escape" if self.calendar.is_some() => self.calendar = None,
            "escape" if menu => self.suggestions.clear(),
            "escape" => cx.emit(DismissEvent),
            "enter" if key.modifiers.secondary() => self.save(cx),
            "enter" if key.modifiers.shift && raw && self.path.is_none() => {
                self.raw.update(cx, |e, cx| e.insert("\n", cx))
            }
            "up" | "down" if menu => {
                let n = self.suggestions.len();
                self.selected = (self.selected + if key.key == "up" { n - 1 } else { 1 }) % n;
            }
            "enter" | "tab" if menu => self.choose(self.selected, cx),
            "enter" if self.enter_saves => self.save(cx),
            "backspace" if raw && self.raw.read(cx).selection().is_empty() => {
                let Some((span, _)) = self.parsed.spans.iter().find(|(r, _)| r.end == self.raw.read(cx).cursor())
                else {
                    return;
                };
                self.settings.released.push(span.clone());
                self.capture(cx);
                self.suggestions.clear();
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
    fn refresh(&self, key: &str, cx: &mut Context<Self>) {
        if let Some(field) = self.editors.get(key) {
            let text = value(&self.task, key);
            if field.read(cx).text() != text {
                field.update(cx, |e, cx| e.set_text(text, cx));
            }
        }
    }
    fn set(&mut self, key: &str, text: String, cx: &mut Context<Self>) {
        self.update_field(key, &text);
        self.refresh(key, cx);
    }
    fn update_field(&mut self, key: &str, text: &str) {
        self.invalid.remove(key);
        let list = || text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
        match key {
            "status" => self.task.status = text.into(),
            "priority" => self.task.priority = text.into(),
            "tags" => self.task.tags = list(),
            "projects" => self.task.projects = list(),
            "contexts" => self.task.contexts = list(),
            "timeEstimate" => {
                self.task.time_estimate = text.parse().ok();
                if !text.is_empty() && self.task.time_estimate.is_none() {
                    self.invalid.insert(key.into());
                }
            }
            "due" => self.task.due = optional(text),
            "scheduled" => self.task.scheduled = optional(text),
            "recurrence" => self.task.recurrence = optional(text),
            "recurrence_anchor" => self.task.recurrence_anchor = optional(text),
            "completedDate" => self.task.completed_date = optional(text),
            "dateCreated" => self.task.date_created = optional(text),
            "dateModified" => self.task.date_modified = optional(text),
            "complete_instances" => self.task.complete_instances = list(),
            "skipped_instances" => self.task.skipped_instances = list(),
            _ => {
                if text.is_empty() {
                    self.task.extra.shift_remove(key);
                    return;
                }
                let kind = self.settings.field_types.get(key).copied().unwrap_or(FieldKind::Text);
                if let Some(v) = kind.parse(text) {
                    self.task.extra.insert(key.into(), v);
                } else {
                    self.invalid.insert(key.into());
                }
            }
        }
    }
    fn validate(&self) -> Result<(), String> {
        if let Some(key) = self.invalid.iter().next() {
            return Err(format!("Invalid {}", self.map.key(key)));
        }
        if self.task.title.trim().is_empty() {
            return Err("Enter a title".into());
        }
        if let Some(key) = self.form.missing(&self.task).first() {
            return Err(format!("Required: {}", self.map.key(key)));
        }
        for day in [&self.task.scheduled, &self.task.due, &self.task.completed_date].into_iter().flatten() {
            if time::shift(day, 0, false).is_none() {
                return Err("Use YYYY-MM-DD or YYYY-MM-DDTHH:MM".into());
            }
        }
        if self.task.recurrence.is_some() {
            Rule::from_task(&self.task)?;
        }
        if self.reminder.is_some() {
            return Err("Update or cancel the reminder first".into());
        }
        Ok(())
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        if let Err(message) = self.validate() {
            self.error = message;
            cx.notify();
            return;
        }
        if let Some(path) = &self.path {
            cx.emit(TaskEvent::EditNote(path.clone(), self.task.clone()));
        } else {
            cx.emit(TaskEvent::CreateNote(self.task.clone()));
        }
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(5.)).flex_wrap()
}
fn column() -> Div {
    div().flex().flex_col().gap(px(6.)).flex_none()
}
fn button(
    id: impl Into<String>,
    label: impl Into<SharedString>,
    cx: &Context<TaskNoteDialog>,
    run: impl Fn(&mut TaskNoteDialog, &mut Context<TaskNoteDialog>) + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let t = theme(cx);
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(|| id)
        .cursor_pointer()
        .rounded(RADIUS_S)
        .bg(t.control)
        .text_color(t.text)
        .text_size(FONT_UI_SMALLER)
        .px(px(6.))
        .py(px(4.))
        .hover(|s| s.bg(t.control_hover))
        .child(label.into())
        .on_click(cx.listener(move |this, _, _, cx| {
            this.error.clear();
            run(this, cx);
            cx.notify();
        }))
}
impl TaskNoteDialog {
    fn input(&mut self, key: &str, initial: String, temporary: bool, cx: &mut Context<Self>) -> Div {
        let id = if temporary { format!("\0{key}") } else { key.to_owned() };
        let field = self.editors.entry(id).or_insert_with(|| {
            let field = cx.new(|cx| Editor::single_line(initial, "", cx));
            let name = key.to_owned();
            cx.subscribe(&field, move |this, field, event, cx| {
                if matches!(event, EditorEvent::Changed) {
                    if !temporary {
                        this.manual.insert(name.clone());
                        this.update_field(&name, field.read(cx).text());
                        this.undo = None;
                    }
                    this.error.clear();
                    cx.notify();
                }
            })
            .detach();
            field
        });
        div()
            .debug_selector(|| format!("input-{key}"))
            .h(px(30.))
            .min_w(px(100.))
            .flex_1()
            .px(px(5.))
            .bg(theme(cx).background)
            .rounded(RADIUS_S)
            .child(field.clone())
    }
    fn text<'a>(&self, key: &str, cx: &'a App) -> &'a str {
        self.editors.get(&format!("\0{key}")).map(|e| e.read(cx).text().trim()).unwrap_or_default()
    }
    fn pick_day(&self, key: &str, cx: &Context<Self>) -> Stateful<Div> {
        let key = key.to_owned();
        let date = if key == "completedDate" {
            self.chosen
        } else {
            time::shift(&value(&self.task, &key), 0, true).and_then(|s| s.parse().ok())
        };
        let label = if key == "completedDate" { date.map(|day: NaiveDate| day.to_string()) } else { None };
        button(format!("pick-{key}"), label.unwrap_or_else(|| "Pick day".into()), cx, move |this, _| {
            this.calendar = Some((key.clone(), date.unwrap_or(this.today)));
        })
    }
    fn calendar(&self, key: &str, month: NaiveDate, cx: &Context<Self>) -> Div {
        let mut head = row().child(month.format("%B %Y").to_string());
        for (name, date) in
            [("Previous", month.checked_sub_months(Months::new(1))), ("Next", month.checked_add_months(Months::new(1)))]
        {
            if let Some(date) = date {
                let key = key.to_owned();
                head = head.child(button(name, name, cx, move |this, _| this.calendar = Some((key.clone(), date))));
            }
        }
        let mut headers = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
        headers.rotate_left(self.first_weekday.num_days_from_monday() as usize);
        let mut grid = column().child(head).child(row().children(headers.map(|day| div().w(px(42.)).child(day))));
        let mut week = row();
        let first = month.with_day(1).unwrap_or(month);
        for _ in 0..first.weekday().days_since(self.first_weekday) {
            week = week.child(div().w(px(42.)));
        }
        for day in first.iter_days().take_while(|day| day.month() == month.month()) {
            let key = key.to_owned();
            week = week.child(
                button(day.to_string(), day.day().to_string(), cx, move |this, cx| {
                    if key == "completedDate" {
                        this.chosen = Some(day);
                    } else {
                        this.manual.insert(key.clone());
                        this.set(&key, day.to_string(), cx);
                        this.undo = None;
                    }
                    this.calendar = None;
                })
                .w(px(42.))
                .when(day == self.today, |b| b.text_color(theme(cx).accent_text)),
            );
            if day.weekday().succ() == self.first_weekday {
                grid = grid.child(week);
                week = row();
            }
        }
        grid.child(week).child(button("close-calendar", "Cancel", cx, |this, _| this.calendar = None))
    }
    fn date_controls(&self, key: &str, cx: &Context<Self>) -> Div {
        let mut bar = row().child(self.pick_day(key, cx));
        let today = self.today;
        for (name, date) in [
            ("Today", Some(today)),
            ("Tomorrow", today.succ_opt()),
            (
                "Weekend",
                today.checked_add_days(Days::new(u64::from((12 - today.weekday().num_days_from_monday()) % 7))),
            ),
            ("Next week", today.checked_add_days(Days::new(7))),
            ("Next month", today.checked_add_months(Months::new(1))),
        ] {
            if let Some(day) = date {
                let key = key.to_owned();
                bar = bar.child(button(format!("{key}-{name}"), name, cx, move |this, cx| {
                    this.manual.insert(key.clone());
                    this.set(&key, day.to_string(), cx);
                    this.undo = None;
                }));
            }
        }
        for (name, days) in [("−1w", -7), ("−1d", -1), ("+1d", 1), ("+1w", 7), ("No time", 0)] {
            if let Some(next) = time::shift(&value(&self.task, key), days, days == 0) {
                let key = key.to_owned();
                bar = bar.child(button(format!("{key}-{name}"), name, cx, move |this, cx| {
                    this.manual.insert(key.clone());
                    this.set(&key, next.clone(), cx);
                    this.undo = None;
                }));
            }
        }
        bar
    }
    fn finish_day(&mut self, day: NaiveDate, action: Action, cx: &mut Context<Self>) {
        let before = self.task.clone();
        let statuses = notes::statuses();
        if self.task.recurrence.is_some() {
            if let Err(message) = rrule::record(&mut self.task, day, action, &statuses, true, self.keep_due_offset) {
                self.error = message;
                return;
            }
        } else {
            notes::complete(&mut self.task, day, &statuses);
        }
        self.refresh_dates(cx);
        let timer = cx.background_executor().timer(Duration::from_secs(15));
        self.undo = Some((
            before,
            cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |this, cx| {
                    this.undo = None;
                    cx.notify();
                });
            }),
        ));
    }
    fn refresh_dates(&mut self, cx: &mut Context<Self>) {
        for key in
            ["status", "completedDate", "scheduled", "due", "recurrence", "complete_instances", "skipped_instances"]
        {
            self.manual.insert(key.into());
            self.refresh(key, cx);
        }
    }
    fn completion(&self, cx: &Context<Self>) -> Div {
        let mut bar = row().child(self.pick_day("completedDate", cx));
        let date = |s: &str| time::shift(s, 0, true)?.parse::<NaiveDate>().ok();
        for (label, day) in [
            ("Today", Some(self.today)),
            ("Scheduled", self.task.scheduled.as_deref().and_then(date)),
            ("Due", self.task.due.as_deref().and_then(date)),
            ("Chosen", self.chosen.or_else(|| self.task.completed_date.as_deref().and_then(date))),
        ] {
            if let Some(day) = day {
                bar =
                    bar.child(button(format!("complete-{label}"), format!("Complete {label}"), cx, move |this, cx| {
                        this.finish_day(day, Action::Complete, cx)
                    }));
                if self.task.recurrence.is_some() {
                    bar = bar.child(button(format!("skip-{label}"), format!("Skip {label}"), cx, move |this, cx| {
                        this.finish_day(day, Action::Skip, cx)
                    }));
                }
            }
        }
        if self.undo.is_some() {
            bar = bar.child(button("undo", "Undo", cx, |this, cx| {
                if let Some((before, _)) = this.undo.take() {
                    this.task = before;
                    this.refresh_dates(cx);
                }
            }));
        }
        if self.path.is_some()
            && self.task.recurrence.is_none()
            && !self.task.extra.contains_key("recurrence_parent")
            && notes::statuses().iter().any(|s| s.completed && s.value == self.task.status)
        {
            if self.repeat_confirm {
                bar = bar
                    .child(button("repeat-confirm", "Confirm repeat", cx, |this, cx| {
                        if let Err(message) = this.validate() {
                            this.error = message;
                            return;
                        }
                        if notes::repeat(&mut this.task, "", &notes::statuses(), &this.default_status, false).is_some()
                        {
                            this.refresh_dates(cx);
                            this.save(cx);
                        }
                    }))
                    .child(button("repeat-cancel", "Cancel", cx, |this, _| this.repeat_confirm = false));
            } else {
                bar = bar.child(button("repeat", "Repeat", cx, |this, _| this.repeat_confirm = true));
            }
        }
        bar
    }
    fn reminders(&mut self, cx: &mut Context<Self>) -> Div {
        let mut panel = column();
        for (index, r) in self.task.reminders.iter().enumerate() {
            let reminder = r.clone();
            let id = r.id.clone();
            panel = panel.child(
                row()
                    .child(format!(
                        "{} {} {}",
                        r.related_to.as_deref().unwrap_or("At"),
                        r.offset.as_ref().or(r.absolute_time.as_ref()).cloned().unwrap_or_default(),
                        r.description.as_deref().unwrap_or_default()
                    ))
                    .child(button(format!("edit-{index}"), "Edit", cx, move |this, _| {
                        this.start_reminder(reminder.clone())
                    }))
                    .child(button(format!("remove-{index}"), "Remove", cx, move |this, _| {
                        this.task.reminders.retain(|v| v.id != id);
                        this.reminder = None;
                        this.undo = None;
                    })),
            );
        }
        let Some(r) = self.reminder.clone() else {
            return panel.child(button("add-reminder", "Add reminder", cx, |this, _| {
                let mut n = this.task.reminders.len();
                while this.task.reminders.iter().any(|r| r.id == format!("alarm-{n}")) {
                    n += 1;
                }
                let related_to = if this.task.due.is_some() {
                    Some("due".into())
                } else if this.task.scheduled.is_some() {
                    Some("scheduled".into())
                } else {
                    None
                };
                this.start_reminder(Reminder { id: format!("alarm-{n}"), related_to, ..Default::default() });
            }));
        };
        let mut anchors = row();
        for (label, anchor) in [("Absolute", None), ("Due", Some("due")), ("Scheduled", Some("scheduled"))] {
            if anchor.is_some_and(|k| value(&self.task, k).is_empty()) {
                continue;
            }
            anchors = anchors.child(
                button(label, label, cx, move |this, _| {
                    if let Some(v) = &mut this.reminder {
                        v.related_to = anchor.map(str::to_owned);
                    }
                })
                .when(anchor == r.related_to.as_deref(), |b| b.text_color(theme(cx).accent_text)),
            );
        }
        panel = panel.child(anchors);
        if r.related_to.is_some() {
            let mut offsets = row().child("ISO offset").child(self.input(
                "offset",
                r.offset.unwrap_or_else(|| "-PT15M".into()),
                true,
                cx,
            ));
            for (label, offset) in [("5 min", "-PT5M"), ("15 min", "-PT15M"), ("1 hour", "-PT1H"), ("1 day", "-P1D")] {
                offsets = offsets.child(button(label, label, cx, move |this, cx| {
                    if let Some(e) = this.editors.get("\0offset") {
                        e.update(cx, |e, cx| e.set_text(offset.into(), cx));
                    }
                }));
            }
            panel = panel.child(offsets);
        } else {
            panel = panel.child(row().child("Date and time").child(self.input(
                "absoluteTime",
                r.absolute_time.unwrap_or_default(),
                true,
                cx,
            )));
        }
        panel
            .child(row().child("Description").child(self.input(
                "description",
                r.description.unwrap_or_default(),
                true,
                cx,
            )))
            .child(
                row()
                    .child(button("update-reminder", "Update", cx, |this, cx| {
                        let Some(mut r) = this.reminder.clone() else { return };
                        r.description = optional(this.text("description", cx));
                        if r.related_to.is_some() {
                            r.kind = "relative".into();
                            r.offset = optional(this.text("offset", cx));
                            r.absolute_time = None;
                        } else {
                            r.kind = "absolute".into();
                            r.offset = None;
                            r.absolute_time = optional(this.text("absoluteTime", cx));
                        }
                        if time::due(&r, &this.task, chrono_tz::UTC).is_none() {
                            this.error = "Invalid reminder time or offset".into();
                            return;
                        }
                        time::upsert(&mut this.task, r);
                        this.reminder = None;
                        this.undo = None;
                    }))
                    .child(button("cancel-reminder", "Cancel", cx, |this, _| this.reminder = None)),
            )
    }
    fn start_reminder(&mut self, reminder: Reminder) {
        for key in ["description", "offset", "absoluteTime"] {
            self.editors.remove(&format!("\0{key}"));
        }
        self.reminder = Some(reminder);
    }
    fn open_link(&self, link: &str, id: String, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let path = self.resolved.get(link)?.clone();
        Some(button(id, path.stem().to_owned(), cx, move |_, cx| {
            cx.emit(TaskEvent::Open { path: path.clone(), line: None, new_tab: true });
        }))
    }
    fn dependencies(&mut self, cx: &mut Context<Self>) -> Div {
        let mut panel = column();
        for (i, d) in self.task.blocked_by.iter().enumerate() {
            panel = panel.child(
                row()
                    .children(self.open_link(&d.uid, format!("dependency-{i}"), cx))
                    .child(format!("{} · {} {}", d.uid, d.reltype, d.gap.as_deref().unwrap_or_default()))
                    .child(button(format!("unblock-{i}"), "Remove", cx, move |this, _| {
                        if i < this.task.blocked_by.len() {
                            this.task.blocked_by.remove(i);
                            this.undo = None;
                        }
                    })),
            );
        }
        panel.child(
            row()
                .child("Link")
                .child(self.input("uid", String::new(), true, cx))
                .child("Gap (ISO)")
                .child(self.input("gap", String::new(), true, cx))
                .child(button("block", "Add", cx, |this, cx| {
                    let dep = Dependency {
                        uid: this.text("uid", cx).into(),
                        reltype: "FINISHTOSTART".into(),
                        gap: optional(this.text("gap", cx)),
                    };
                    if let Some(gap) = &dep.gap {
                        let test = Reminder {
                            kind: "relative".into(),
                            related_to: Some("due".into()),
                            offset: Some(gap.clone()),
                            ..Default::default()
                        };
                        if time::due(
                            &test,
                            &TaskNote { due: Some(this.today.to_string()), ..Default::default() },
                            chrono_tz::UTC,
                        )
                        .is_none()
                        {
                            this.error = "Invalid ISO gap".into();
                            return;
                        }
                    }
                    let own = this.path.as_ref().map(|p| notes::link(p, false)).unwrap_or_default();
                    if this.path.as_ref().is_some_and(|p| p.as_str() == dep.uid)
                        || !notes::block(&mut this.task, &own, dep)
                    {
                        this.error = "Use another task, not a duplicate or self link".into();
                        return;
                    }
                    this.editors.remove("\0uid");
                    this.editors.remove("\0gap");
                    this.undo = None;
                })),
        )
    }
    fn attachments(&mut self, cx: &mut Context<Self>) -> Div {
        let mut panel = column();
        if let Some(items) = self.task.extra.get("attachments").and_then(|v| v.as_array()) {
            for (i, item) in items.iter().enumerate() {
                let Some(path) = item.as_str().and_then(VaultPath::new) else { continue };
                panel = panel.child(
                    row()
                        .child(button(format!("open-{i}"), path.as_str().to_owned(), cx, move |_, cx| {
                            cx.emit(TaskEvent::Open { path: path.clone(), line: None, new_tab: true })
                        }))
                        .when(i > 0, |r| {
                            r.child(button(format!("up-{i}"), "Move up", cx, move |this, _| {
                                if let Some(items) =
                                    this.task.extra.get_mut("attachments").and_then(|v| v.as_array_mut())
                                    && i < items.len()
                                {
                                    items.swap(i, i - 1);
                                    this.undo = None;
                                }
                            }))
                        })
                        .child(button(format!("unlink-{i}"), "Unlink", cx, move |this, _| {
                            if let Some(items) = this.task.extra.get_mut("attachments").and_then(|v| v.as_array_mut())
                                && i < items.len()
                            {
                                items.remove(i);
                                this.undo = None;
                            }
                        })),
                );
            }
        }
        let field = self.input("path", String::new(), true, cx);
        let needle = self.text("path", cx);
        panel = panel.child(
            row()
                .child(field)
                .child(button("attach", "Attach vault file", cx, |this, cx| this.attach(this.text("path", cx)))),
        );
        if let Some(items) = self.choices.get("attachments")
            && !needle.is_empty()
        {
            for (i, item) in capture::suggest(items, needle).iter().enumerate() {
                let path = item.value.clone();
                panel =
                    panel.child(button(format!("file-{i}"), item.label.clone(), cx, move |this, _| this.attach(&path)));
            }
        }
        panel
    }
    fn attach(&mut self, raw: &str) {
        if VaultPath::new(raw).is_some_and(|p| {
            notes::attach(
                &mut self.task,
                &p,
                &["png", "jpg", "jpeg", "gif", "webp", "svg", "pdf", "mp3", "mp4", "wav", "md", "txt"],
            )
        }) {
            self.editors.remove("\0path");
            self.undo = None;
        } else {
            self.error = "Unsupported, invalid or duplicate attachment".into();
        }
    }
    fn title(&self, cx: &Context<Self>) -> Div {
        let t = theme(cx);
        let mut view = column().flex_1().child(
            div()
                .h(px(if self.path.is_none() { 72. } else { 30. }))
                .debug_selector(|| "input-title".into())
                .bg(t.background)
                .rounded(RADIUS_S)
                .child(self.raw.clone()),
        );
        if !self.parsed.spans.is_empty() {
            let line = self.raw.read(cx).text().lines().next().unwrap_or_default().to_owned();
            let styled = StyledText::new(line).with_highlights(self.parsed.spans.iter().map(|(r, _)| {
                (
                    r.clone(),
                    HighlightStyle {
                        color: Some(t.accent_text),
                        background_color: Some(t.selection),
                        ..Default::default()
                    },
                )
            }));
            view = view.child(div().child(styled));
        }
        if !self.suggestions.is_empty() {
            let mut list = div()
                .id("suggestions")
                .track_scroll(&self.suggestions_scroll)
                .max_h(px(126.))
                .overflow_y_scroll()
                .flex()
                .flex_col();
            for (i, item) in self.suggestions.iter().enumerate() {
                list = list.child(
                    button(format!("choice-{i}"), item.label.clone(), cx, move |this, cx| this.choose(i, cx))
                        .flex_none()
                        .when(i == self.selected, |b| b.bg(t.selection)),
                );
            }
            view = view.relative().child(list).child(scrollbar(
                "suggestions-bar",
                Axis::Vertical,
                &self.suggestions_scroll,
            ));
        }
        view
    }
    fn field(&mut self, key: &str, cx: &mut Context<Self>) -> Div {
        let label = format!("{}{}", self.map.key(key), if self.form.required.contains(key) { " *" } else { "" });
        let left = div().w(px(120.)).flex_none().overflow_hidden().text_color(theme(cx).text_muted).child(label);
        let content = match key {
            "title" => self.title(cx),
            "archived" => row().child(button(
                "archived",
                if self.task.archived { "Archived" } else { "Not archived" },
                cx,
                |this, _| {
                    this.task.archived = !this.task.archived;
                    this.undo = None;
                },
            )),
            "reminders" => self.reminders(cx),
            "attachments" => self.attachments(cx),
            "blockedBy" => self.dependencies(cx),
            "timeEntries" => column().children(
                self.task
                    .time_entries
                    .iter()
                    .map(|e| div().child(format!("{} – {}", e.start, e.end.as_deref().unwrap_or("Running")))),
            ),
            _ => {
                let mut field = column().child(row().child(self.input(key, value(&self.task, key), false, cx)));
                match key {
                    "due" | "scheduled" => field = field.child(self.date_controls(key, cx)),
                    "completedDate" => field = field.child(self.completion(cx)),
                    "projects" => {
                        field = field.child(
                            row().children(
                                self.task
                                    .projects
                                    .iter()
                                    .enumerate()
                                    .filter_map(|(i, link)| self.open_link(link, format!("project-{i}"), cx)),
                            ),
                        )
                    }
                    "recurrence" => {
                        let mut presets = row();
                        for freq in ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"] {
                            presets = presets.child(button(freq, freq, cx, move |this, cx| {
                                this.manual.insert("recurrence".into());
                                this.set("recurrence", format!("FREQ={freq}"), cx);
                                this.undo = None;
                            }));
                        }
                        field = field.child(presets);
                        if let Ok(rule) = Rule::from_task(&self.task) {
                            field = field.child(format!(
                                "Next: {}",
                                rule.next(&self.task).unwrap_or_else(|| "Series ended".into())
                            ));
                        }
                    }
                    _ => {}
                }
                field
            }
        };
        div().flex().flex_none().child(left).child(content.flex_1().min_w_0())
    }
}
impl Render for TaskNoteDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = row();
        for (i, (name, _)) in self.form.groups.iter().enumerate() {
            tabs = tabs.child(
                button(format!("page-{name}"), name.clone(), cx, move |this, _| {
                    this.page = i;
                    this.fields_scroll.set_offset(Point::default());
                    this.suggestions.clear();
                })
                .when(i == self.page, |b| b.text_color(theme(cx).accent_text)),
            );
        }
        let mut fields = div()
            .id(("note-fields", self.page))
            .track_scroll(&self.fields_scroll)
            .flex()
            .flex_col()
            .gap(px(8.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        if let Some((key, month)) = &self.calendar {
            fields = fields.child(self.calendar(key, *month, cx));
        } else if let Some((_, keys)) = self.form.groups.get(self.page).cloned() {
            for key in keys {
                if !self.form.hidden.contains(&key) {
                    fields = fields.child(self.field(&key, cx));
                }
            }
        }
        let t = theme(cx);
        div().size_full().flex().justify_center().items_center().p(px(32.)).bg(t.scrim).occlude().child(
            div()
                .relative()
                .w(px(560.))
                .h(px(600.))
                .max_w_full()
                .max_h_full()
                .flex()
                .flex_col()
                .gap(px(12.))
                .p(px(12.))
                .rounded(RADIUS_M)
                .border_1()
                .border_color(t.border)
                .shadow_lg()
                .bg(t.surface)
                .text_color(t.text)
                .text_size(FONT_UI_SMALL)
                .child(if self.path.is_some() {
                    "Edit task note"
                } else {
                    "New task note · first line for capture, details below"
                })
                .when(self.calendar.is_none(), |view| view.child(tabs))
                .child(fields)
                .child(scrollbar("note-fields-bar", Axis::Vertical, &self.fields_scroll))
                .when(self.calendar.is_none(), |view| {
                    view.child(
                        row()
                            .child(div().flex_1().text_color(t.error).child(self.error.clone()))
                            .child(button("cancel", "Cancel", cx, |_, cx| cx.emit(DismissEvent)))
                            .child(button("save", "Save", cx, Self::save).bg(t.accent).text_color(t.on_accent)),
                    )
                }),
        )
    }
}
