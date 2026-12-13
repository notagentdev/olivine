//! Kanban settings. The board and the global page edit the same keys against different defaults.

use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, Stateful, Window, div,
    prelude::*, px,
};
use olivin_editor::{Editor, EditorEvent};
use olivin_kanban::settings::{self, Map, Settings};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_M, RADIUS_S, icon_button, theme};
use serde_json::{Value, json};

use crate::{KanbanEvent, KanbanView};

pub fn open(view: &mut KanbanView, window: &mut Window, cx: &mut Context<KanbanView>) {
    let form = cx.new(|cx| PreferencesForm {
        global: Some(view.global.clone()),
        ..PreferencesForm::new(view.board.settings.clone(), cx)
    });
    cx.subscribe_in(&form, window, |view, form, event, window, cx| {
        if view.preferences.as_ref() != Some(form) {
            return;
        }
        match event {
            PreferencesEvent::Changed { key, values } => {
                // The board may have changed on disk while the dialog was open.
                replace(&mut view.board.settings, key, values.get(*key).cloned());
                view.settings = settings::resolve(&view.global, &view.board.settings);
                cx.emit(KanbanEvent::SettingsChanged(view.board.settings.clone()));
            }
            PreferencesEvent::Close => {
                view.preferences = None;
                window.focus(&view.focus);
            }
        }
        cx.notify();
    })
    .detach();
    window.focus(&form.read(cx).focus);
    view.preferences = Some(form);
    cx.notify();
}

impl KanbanView {
    /// Supply template paths from the vault after opening board settings.
    pub fn set_preference_templates(&self, paths: Vec<String>, cx: &mut Context<Self>) {
        if let Some(form) = &self.preferences {
            form.update(cx, |form, cx| form.set_templates(paths, cx));
        }
    }
}

pub enum PreferencesEvent {
    Changed { key: &'static str, values: Map },
    Close,
}

impl EventEmitter<PreferencesEvent> for PreferencesForm {}

pub struct PreferencesForm {
    global: Option<Map>,
    values: Map,
    focus: FocusHandle,
    edit: Option<Edit>,
    settings_scroll: gpui::ScrollHandle,
    editor_scroll: gpui::ScrollHandle,
    templates: Vec<String>,
}

struct Edit {
    key: &'static str,
    title: &'static str,
    index: Option<usize>,
    fields: Vec<(&'static str, Entity<Editor>)>,
    options: Map,
    error: Option<&'static str>,
}

fn replace(values: &mut Map, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        values.insert(key.into(), value);
    } else {
        values.remove(key);
    }
}

const SORT: &str = "tag-sort";
const TAGS: &str = "tag-colors";
const DATES: &str = "date-colors";
const META: &str = "metadata-keys";
const TEMPLATE: &str = "new-note-template";
const WEEK: &str = "date-picker-week-start";

struct Row {
    key: &'static str,
    name: &'static str,
    hint: &'static str,
    value: Value,
}

fn rows(s: &Settings) -> Vec<Row> {
    macro_rules! row {
        ($key:expr, $name:literal, $hint:literal, $value:expr) => {
            Row { key: $key, name: $name, hint: $hint, value: json!($value) }
        };
    }
    vec![
        row!("show-checkboxes", "Card checkboxes", "Show a completion box on each card", s.show_checkboxes),
        row!("olivin-completed-date", "Completion date", "Stamp completed cards with today's date", s.completed_date),
        row!("olivin-card-colors", "Card colours", "Show a colour bar by tag or priority", s.card_colors),
        row!("olivin-lane-wrap", "Wrap lanes", "Start another row when lanes do not fit", s.lane_wrap),
        row!("olivin-swimlanes", "Swimlanes", "Group cards into rows", s.swimlanes),
        row!("new-line-trigger", "New line", "The other shortcut submits the card", s.new_line_trigger),
        row!(
            "new-card-insertion-method",
            "New cards",
            "Compact adds a button in the list header",
            s.new_card_insertion_method
        ),
        row!("hide-card-count", "Hide counts", "Hide the card total beside each list title", s.hide_card_count),
        row!("lane-width", "List width", "Width in pixels", s.lane_width),
        row!("full-list-lane-width", "Expand lists", "Fill the available width in list view", s.full_list_lane_width),
        row!("list-collapse", "Collapsed lists", "One true or false per list, in order", s.list_collapse),
        row!("table-sizing", "Table widths", "Column names and widths in pixels", s.table_sizing),
        row!("max-archive-size", "Archive limit", "Keep the newest cards; −1 or 0 keeps all", s.max_archive_size),
        row!(
            "archive-with-date",
            "Stamp archived cards",
            "Include the date and time of archiving",
            s.archive_with_date
        ),
        row!("append-archive-date", "Append stamp", "Put the stamp after the title", s.append_archive_date),
        row!("archive-date-separator", "Stamp separator", "Text between the stamp and title", s.archive_date_separator),
        row!("archive-date-format", "Stamp format", "Date and time format for archived cards", s.archive_date_format),
        row!("new-note-folder", "Note folder", "Leave blank for the vault default", s.new_note_folder),
        row!(TEMPLATE, "Note template", "Template for notes created from cards", s.new_note_template),
        row!("move-tags", "Move tags", "Show tags in the card footer", s.move_tags),
        row!("tag-action", "Tag search", "Where to search when clicking a tag", s.tag_action),
        row!(SORT, "Tag order", "Higher tags sort first", s.tag_sort),
        row!(TAGS, "Tag colours", "Text and background by tag", s.tag_colors),
        row!("date-trigger", "Date trigger", "Starts a date in card text", s.date_trigger),
        row!("time-trigger", "Time trigger", "Starts a time in card text", s.time_trigger),
        row!("date-format", "Date format", "Storage format for dates", s.date_format),
        row!("time-format", "Time format", "Storage format for times", s.time_format),
        row!("date-display-format", "Date display", "Date format shown on cards", s.date_display_format),
        row!("move-dates", "Move dates", "Show dates and times in the card footer", s.move_dates),
        row!("show-relative-date", "Relative dates", "Also show time relative to today", s.show_relative_date),
        row!("link-date-to-daily-note", "Link dates", "Insert a link to the daily note", s.link_date_to_daily_note),
        row!(WEEK, "Week starts on", "First day of the date picker", s.date_picker_week_start),
        row!(DATES, "Date colours", "First matching rule wins", s.date_colors),
        row!("inline-metadata-position", "Inline fields", "Where to show metadata", s.inline_metadata_position),
        row!("move-task-metadata", "Move task data", "Show task metadata in the card footer", s.move_task_metadata),
        row!(META, "Linked metadata", "Global keys come first; duplicates are ignored", s.metadata_keys),
        row!("show-add-list", "Add list", "Show in the board header", s.show_add_list),
        row!("show-archive-all", "Archive completed", "Show in the board header", s.show_archive_all),
        row!("show-view-as-markdown", "Open as Markdown", "Show in the board header", s.show_view_as_markdown),
        row!("show-board-settings", "Board settings", "Show in the board header", s.show_board_settings),
        row!("show-search", "Search", "Show in the board header", s.show_search),
        row!("show-set-view", "Layout switch", "Show in the board header", s.show_set_view),
    ]
}

fn button(id: impl Into<String>, label: impl Into<String>, cx: &App) -> Stateful<Div> {
    let id = id.into();
    let hover = theme(cx).surface_hover;
    div()
        .id(gpui::SharedString::from(id.clone()))
        .debug_selector(|| id)
        .px(px(6.))
        .py(px(4.))
        .rounded(RADIUS_S)
        .cursor_pointer()
        .hover(move |d| d.bg(hover))
        .child(label.into())
}

fn line(cx: &App) -> Div {
    div().flex().items_center().min_h(px(44.)).gap(px(4.)).px(px(12.)).border_b_1().border_color(theme(cx).border)
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        _ => value.to_string(),
    }
}

impl PreferencesForm {
    /// The app's global page. Subscribe to `PreferencesEvent::Changed` to persist its values.
    pub fn new(values: Map, cx: &mut Context<Self>) -> Self {
        Self {
            global: None,
            values,
            focus: cx.focus_handle(),
            edit: None,
            settings_scroll: gpui::ScrollHandle::new(),
            editor_scroll: gpui::ScrollHandle::new(),
            templates: Vec::new(),
        }
    }

    pub fn set_templates(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        self.templates = paths;
        cx.notify();
    }

    fn effective(&self) -> Settings {
        settings::resolve(self.global.as_ref().unwrap_or(&Map::new()), &self.values)
    }

    fn change(&mut self, key: &'static str, value: Option<Value>, cx: &mut Context<Self>) {
        // Normalize only this edit; unrelated keys (including unknown extensions) round-trip unchanged.
        replace(&mut self.values, key, value);
        let mut diff = settings::overrides(&self.effective(), self.global.as_ref().unwrap_or(&Map::new()));
        replace(&mut self.values, key, diff.remove(key));
        cx.emit(PreferencesEvent::Changed { key, values: self.values.clone() });
        cx.notify();
    }

    fn rules(&self, key: &str) -> Vec<Value> {
        let mut s = self.effective();
        let list = match key {
            SORT => json!(s.tag_sort),
            TAGS => json!(s.tag_colors),
            DATES => json!(s.date_colors),
            _ => {
                if let Some(global) = &self.global {
                    let n = settings::resolve(global, &Map::new()).metadata_keys.len();
                    s.metadata_keys = s.metadata_keys.into_iter().skip(n).collect();
                }
                json!(s.metadata_keys)
            }
        };
        list.as_array().cloned().unwrap_or_default()
    }

    fn begin(
        &mut self,
        key: &'static str,
        title: &'static str,
        index: Option<usize>,
        value: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut options = value.as_object().cloned().unwrap_or_default();
        let names: &[&str] = match key {
            SORT => &["tag"],
            TAGS => &["tagKey", "color", "backgroundColor"],
            META => &["metadataKey", "label"],
            DATES => {
                let kind = ["isToday", "isBefore", "isAfter"]
                    .into_iter()
                    .find(|k| value.get(k) == Some(&Value::Bool(true)))
                    .unwrap_or(if value.get("distance").is_some() { "range" } else { "isToday" });
                options.insert("kind".into(), kind.into());
                options.entry("unit").or_insert("days".into());
                options.entry("direction").or_insert("before".into());
                &["distance", "color", "backgroundColor"]
            }
            _ => &[""],
        };
        let mut fields = Vec::new();
        for &name in names {
            let initial = if name.is_empty() { text(value) } else { value.get(name).map(text).unwrap_or_default() };
            let field = cx.new(|cx| {
                let mut field = Editor::single_line(initial, "", cx);
                field.move_to_end(cx);
                field
            });
            if key == TEMPLATE {
                cx.subscribe(&field, |_, _, _: &EditorEvent, cx| cx.notify()).detach();
            }
            fields.push((name, field));
        }
        if let Some((_, field)) = fields.first() {
            window.focus(&field.read(cx).focus_handle(cx));
        }
        self.edit = Some(Edit { key, title, index, fields, options, error: None });
        cx.notify();
    }

    fn finish(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut edit) = self.edit.take() else {
            if !save && self.global.is_some() {
                cx.emit(PreferencesEvent::Close);
            }
            return;
        };
        if save {
            let mut value = match edit.value(cx) {
                Ok(v) => v,
                Err(error) => {
                    edit.error = Some(error);
                    self.edit = Some(edit);
                    cx.notify();
                    return;
                }
            };
            if let Some(i) = edit.index {
                let mut list = self.rules(edit.key);
                if let Some(entry) = list.get_mut(i) {
                    *entry = value;
                } else {
                    list.push(value);
                }
                value = Value::Array(list);
            }
            self.change(edit.key, Some(value), cx);
        }
        window.focus(&self.focus);
        cx.notify();
    }

    fn row(&self, row: Row, cx: &Context<Self>) -> Div {
        let Row { key, name, hint, value } = row;
        let colors = theme(cx);
        let mut header = line(cx).child(
            div()
                .flex_1()
                .min_w_0()
                .child(name)
                .child(div().text_size(FONT_UI_SMALLER).text_color(colors.text_muted).child(hint)),
        );
        let choices: &[(&str, &str)] = match key {
            "new-line-trigger" => &[("shift-enter", "Shift+Enter"), ("enter", "Enter")],
            "new-card-insertion-method" => &[("append", "End"), ("prepend", "Start"), ("prepend-compact", "Compact")],
            "olivin-swimlanes" => &[("none", "None"), ("tag", "Tag"), ("priority", "Priority")],
            "tag-action" => &[("obsidian", "Vault"), ("kanban", "Board")],
            "inline-metadata-position" => &[("body", "Body"), ("footer", "Footer"), ("metadata-table", "Table")],
            WEEK => &[
                ("default", "Auto"),
                ("0", "Su"),
                ("1", "Mo"),
                ("2", "Tu"),
                ("3", "We"),
                ("4", "Th"),
                ("5", "Fr"),
                ("6", "Sa"),
            ],
            _ => &[],
        };
        let mut entries = div();
        if let Some(enabled) = value.as_bool() {
            header = header.child(
                button(key, if enabled { "On" } else { "Off" }, cx)
                    .bg(if enabled { colors.accent } else { colors.control })
                    .when(enabled, |b| b.text_color(colors.on_accent))
                    .on_click(cx.listener(move |this, _, _, cx| this.change(key, Some((!enabled).into()), cx))),
            );
        } else if !choices.is_empty() {
            for &(id, label) in choices {
                let selected = if value.is_null() { id == "default" } else { text(&value) == id };
                header = header.child(
                    button(format!("{key}-{id}"), label, cx)
                        .when(selected, |b| b.bg(colors.control).text_color(colors.accent_text))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let v = id.parse::<u8>().map(Value::from).unwrap_or_else(|_| id.into());
                            this.change(key, Some(v), cx);
                        })),
                );
            }
        } else if matches!(key, SORT | TAGS | DATES | META) {
            let list = self.rules(key);
            let count = list.len();
            header = header.child(button(key, "Add", cx).on_click(cx.listener(move |this, _, w, cx| {
                this.begin(key, name, Some(count), &Value::Null, w, cx);
            })));
            if key == META
                && let Some(global) = &self.global
            {
                for item in settings::resolve(global, &Map::new()).metadata_keys {
                    entries = entries
                        .child(line(cx).text_color(colors.text_muted).child(format!("{} · Global", item.metadata_key)));
                }
            }
            for (i, item) in list.into_iter().enumerate() {
                let mut entry = line(cx).child(div().flex_1().truncate().child(summary(&item)));
                for k in ["color", "backgroundColor"] {
                    if let Some(color) = item.get(k).and_then(Value::as_str).and_then(|s| gpui::Rgba::try_from(s).ok())
                    {
                        entry = entry.child(div().size(px(16.)).rounded(RADIUS_S).bg(color));
                    }
                }
                entry = entry.child(button(format!("{key}-edit-{i}"), "Edit", cx).on_click(cx.listener(
                    move |this, _, w, cx| {
                        this.begin(key, name, Some(i), &item, w, cx);
                    },
                )));
                for (action, to) in
                    [("Up", i.checked_sub(1)), ("Down", (i + 1 < count).then_some(i + 1)), ("Remove", None)]
                {
                    if to.is_none() && action != "Remove" {
                        continue;
                    }
                    entry = entry.child(button(format!("{key}-{action}-{i}"), action, cx).on_click(cx.listener(
                        move |this, _, _, cx| {
                            let mut list = this.rules(key);
                            if i >= list.len() {
                                return;
                            }
                            let item = list.remove(i);
                            if let Some(to) = to {
                                list.insert(to.min(list.len()), item);
                            }
                            this.change(key, Some(list.into()), cx);
                        },
                    )));
                }
                entries = entries.child(entry);
            }
        } else {
            let label = text(&value);
            header = header.child(
                button(key, if label.is_empty() { "Edit…".into() } else { label }, cx)
                    .w(px(220.))
                    .truncate()
                    .bg(colors.control)
                    .on_click(cx.listener(move |this, _, w, cx| this.begin(key, name, None, &value, w, cx))),
            );
        }
        if self.values.contains_key(key) {
            header = header.child(
                button(format!("{key}-reset"), if self.global.is_some() { "Inherit" } else { "Reset" }, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.change(key, None, cx))),
            );
        }
        div().child(header).child(entries)
    }
}

fn summary(item: &Value) -> String {
    for key in ["tag", "tagKey", "metadataKey"] {
        if let Some(name) = item.get(key).and_then(Value::as_str) {
            return name.to_owned();
        }
    }
    for (flag, label) in [("isToday", "Today"), ("isBefore", "Before today"), ("isAfter", "After today")] {
        if item.get(flag) == Some(&Value::Bool(true)) {
            return label.into();
        }
    }
    ["distance", "unit", "direction"].into_iter().filter_map(|k| item.get(k).map(text)).collect::<Vec<_>>().join(" ")
}

impl Edit {
    fn value(&self, cx: &App) -> Result<Value, &'static str> {
        let mut values = self.options.clone();
        let kind = values.remove("kind");
        if self.key == DATES {
            for flag in ["isToday", "isBefore", "isAfter"] {
                values.remove(flag);
            }
            if let Some(flag) = kind.as_ref().and_then(Value::as_str).filter(|k| *k != "range") {
                for k in ["distance", "unit", "direction"] {
                    values.remove(k);
                }
                values.insert(flag.into(), true.into());
            }
        }
        for (name, field) in &self.fields {
            let input = field.read(cx).text();
            match *name {
                "" => return scalar(self.key, input),
                "distance" => {
                    if kind.as_ref().and_then(Value::as_str) == Some("range") {
                        values.insert(
                            (*name).into(),
                            input.parse::<u32>().map_err(|_| "Enter a whole number of units")?.into(),
                        );
                    }
                }
                "tag" | "tagKey" | "metadataKey" if input.trim().is_empty() => return Err("A tag or key is required"),
                "color" | "backgroundColor" if self.key == DATES && input.is_empty() => {
                    values.remove(*name);
                }
                _ => {
                    values.insert((*name).into(), input.into());
                }
            }
        }
        Ok(Value::Object(values))
    }

    fn choices(
        &self,
        key: &'static str,
        options: &[(&'static str, &'static str)],
        cx: &Context<PreferencesForm>,
    ) -> Div {
        let mut row = line(cx);
        for &(value, label) in options {
            let checked = self.options.get(key).is_some_and(|v| v == value || v == true);
            row = row.child(
                button(format!("{key}-{value}"), label, cx)
                    .when(checked, |b| b.bg(theme(cx).control).text_color(theme(cx).accent_text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(edit) = &mut this.edit {
                            edit.options
                                .insert(key.into(), if value == "toggle" { (!checked).into() } else { value.into() });
                            cx.notify();
                        }
                    })),
            );
        }
        row
    }

    fn render(&self, templates: &[String], cx: &Context<PreferencesForm>) -> Div {
        let mut page = div().child(div().font_weight(FontWeight::SEMIBOLD).child(self.title));
        if self.key == DATES {
            page = page.child(self.choices(
                "kind",
                &[("isToday", "Today"), ("isBefore", "Before"), ("isAfter", "After"), ("range", "Within")],
                cx,
            ));
            if self.options.get("kind").and_then(Value::as_str) == Some("range") {
                page = page
                    .child(self.choices(
                        "unit",
                        &[("hours", "Hours"), ("days", "Days"), ("weeks", "Weeks"), ("months", "Months")],
                        cx,
                    ))
                    .child(self.choices("direction", &[("before", "Before"), ("after", "After")], cx));
            }
        }
        for (name, field) in &self.fields {
            let label = match *name {
                "tag" | "tagKey" => "Tag",
                "metadataKey" => "Key",
                "label" => "Label",
                "color" => "Text",
                "backgroundColor" => "Background",
                "distance" => "Distance (Within only)",
                _ => "Value",
            };
            let mut row = line(cx).child(div().w(px(140.)).child(label)).child(
                div()
                    .h(px(32.))
                    .w(px(220.))
                    .bg(theme(cx).background)
                    .rounded(RADIUS_S)
                    .debug_selector(|| format!("field-{name}"))
                    .child(field.clone()),
            );
            if matches!(*name, "color" | "backgroundColor") {
                for (i, color) in theme(cx).palette.into_iter().enumerate() {
                    let field = field.clone();
                    let hex = format!("#{:06x}", u32::from(gpui::Rgba::from(color)) >> 8);
                    row = row.child(button(format!("{name}-{i}"), "", cx).size(px(18.)).bg(color).on_click(
                        cx.listener(move |_, _, _, cx| field.update(cx, |f, cx| f.set_text(hex.clone(), cx))),
                    ));
                }
            }
            page = page.child(row);
            if self.key == TEMPLATE {
                let query = field.read(cx).text().to_lowercase();
                for (i, path) in templates.iter().filter(|p| p.to_lowercase().contains(&query)).take(5).enumerate() {
                    let path = path.clone();
                    let field = field.clone();
                    page = page.child(button(format!("template-{i}"), path.clone(), cx).on_click(
                        cx.listener(move |_, _, _, cx| field.update(cx, |f, cx| f.set_text(path.clone(), cx))),
                    ));
                }
            }
        }
        if self.key == META {
            page = page.child(self.choices("shouldHideLabel", &[("toggle", "Hide label")], cx)).child(self.choices(
                "containsMarkdown",
                &[("toggle", "Render Markdown")],
                cx,
            ));
        }
        page.children(self.error.map(|msg| div().text_color(theme(cx).error).child(msg))).child(
            line(cx)
                .justify_end()
                .child(button("cancel", "Cancel", cx).on_click(cx.listener(|this, _, w, cx| this.finish(false, w, cx))))
                .child(
                    button("save", "Save", cx)
                        .bg(theme(cx).accent)
                        .text_color(theme(cx).on_accent)
                        .on_click(cx.listener(|this, _, w, cx| this.finish(true, w, cx))),
                ),
        )
    }
}

fn scalar(key: &str, input: &str) -> Result<Value, &'static str> {
    match key {
        "lane-width" => input
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n > 0.)
            .map(Value::from)
            .ok_or("Enter a positive width"),
        "max-archive-size" => input
            .parse::<i64>()
            .ok()
            .filter(|n| *n >= -1)
            .map(Value::from)
            .ok_or("Enter −1 or a non-negative whole number"),
        "list-collapse" => {
            serde_json::from_str::<Vec<bool>>(input).map(Value::from).map_err(|_| "Enter a list such as [true, false]")
        }
        "table-sizing" => serde_json::from_str::<std::collections::BTreeMap<String, f64>>(input)
            .ok()
            .filter(|m| m.values().all(|n| *n > 0.))
            .map(|m| json!(m))
            .ok_or("Enter column widths such as {\"Title\": 180}"),
        _ => Ok(input.into()),
    }
}

impl Render for PreferencesForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx);
        let modal = self.global.is_some();
        let mut page = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.surface)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if (key == "escape" && (this.edit.is_some() || this.global.is_some()))
                    || (key == "enter" && this.edit.is_some())
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.finish(key == "enter", window, cx);
                }
            }));
        if modal {
            page = page
                .w(px(640.))
                .h(px(600.))
                .max_w_full()
                .max_h_full()
                .border_1()
                .border_color(colors.border)
                .rounded(RADIUS_M)
                .shadow_lg()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(44.))
                        .flex_none()
                        .pl(px(24.))
                        .pr(px(12.))
                        .text_size(FONT_UI_MEDIUM)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Board settings")
                        .child(
                            icon_button("close", IconName::Close, cx)
                                .debug_selector(|| "close".into())
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(PreferencesEvent::Close))),
                        ),
                );
        }
        let content = if let Some(edit) = &self.edit {
            edit.render(&self.templates, cx)
        } else {
            div()
                .bg(colors.background)
                .border_1()
                .border_color(colors.border)
                .rounded(RADIUS_M)
                .children(rows(&self.effective()).into_iter().map(|row| self.row(row, cx)))
        };
        let scroll = if self.edit.is_some() { &self.editor_scroll } else { &self.settings_scroll };
        page = page
            .child(
                div()
                    .id(if self.edit.is_some() { "rule-editor" } else { "settings-list" })
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .p(px(24.))
                    .child(content),
            )
            .child(olivin_ui::scrollbar("preferences-bar", gpui::Axis::Vertical, scroll));
        if modal {
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(colors.scrim)
                .p(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .child(page)
        } else {
            div().size_full().child(page)
        }
    }
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod preferences_tests;
