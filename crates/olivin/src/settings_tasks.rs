//! Task preferences are kept separately from the contents of a vault.
use super::{Item, SettingsEvent, SettingsView};
use crate::settings::{Feature, Features};
use crate::workspace::task_tab::actions;
use gpui::{Context, Entity, Window, div, prelude::*, px};
use olivin_editor::{Editor, EditorEvent};

struct Field {
    feature: Feature,
    key: &'static str,
    title: &'static str,
    editor: Entity<Editor>,
}
pub(super) struct Page(Vec<Field>);

impl Page {
    pub(super) fn new(features: &Features, _: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let fields = [
            (Feature::Tasks, "filter", "Global filter", "Required text or tag"),
            (Feature::Tasks, "query", "Global query", "Query applied to every search"),
            (Feature::Tasks, "archive_target", "Move done tasks to", "Note path, or ## Heading in the same note"),
            (Feature::Tasks, "date_format", "Write dates as", "YYYY-MM-DD, or [[YYYY-MM-DD]]"),
            (Feature::TaskNotes, "folder", "New task folder", "Vault root"),
            (Feature::TaskNotes, "tag", "Task tag", "task"),
            (Feature::TaskNotes, "property", "Identify by property instead", "Property name"),
            (Feature::TaskNotes, "value", "Required property value", "Value"),
            (Feature::TaskNotes, "timezone", "Time zone", "Device time zone"),
            (Feature::TaskNotes, "week_start", "First day of the week", "monday"),
            (Feature::TaskNotes, "custom_days", "Days of the custom calendar view", "3"),
            (Feature::TaskNotes, "hour_height", "Height of an hour in the calendar", "48"),
            (Feature::TaskNotes, "column_width", "Width of a column of the task board", "280"),
            (Feature::TaskNotes, "lane_height", "Height of a lane of the task board", "600"),
            (Feature::TaskNotes, "color_by", "Colour cards by", "none, project or context"),
            (Feature::TaskNotes, "caldav_url", "CalDAV calendar URL", "HTTPS collection URL"),
            (Feature::TaskNotes, "caldav_user", "CalDAV user", "Username"),
            (Feature::TaskNotes, "caldav_minutes", "Sync CalDAV every (minutes)", "Manual only"),
            (Feature::TaskNotes, "http_port", "Port of the task API", "8080"),
            (Feature::TaskNotes, "http_origins", "Other origins the task API answers", "https://example.com"),
            (Feature::TaskNotes, "subscriptions", "ICS URLs or vault files", "Separate with semicolons"),
            (Feature::TaskNotes, "meeting_folder", "Meeting folder", "Vault root"),
            (Feature::TaskNotes, "meeting_name", "Meeting filename", "{{icsEventTitle}}"),
            (Feature::TaskNotes, "meeting_template", "Meeting template", "Template note path"),
            (Feature::TaskNotes, "export_path", "Export calendar to", "Tasks.ics"),
            (Feature::TaskNotes, "export_minutes", "Export every (minutes)", "Manual only"),
            (
                Feature::TaskNotes,
                "export_exclude",
                "Exclude from export",
                "archived, completed, missing due, missing scheduled",
            ),
        ];
        Self(
            fields
                .into_iter()
                .map(|(feature, key, title, placeholder)| {
                    let text = features.get(feature).get(key).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
                    let editor = cx.new(|cx| Editor::single_line(text, placeholder, cx));
                    cx.subscribe(&editor, move |this, field, event, cx| {
                        if !matches!(event, EditorEvent::Changed) {
                            return;
                        }
                        let value = field.read(cx).text().trim();
                        if this.feature(feature).get(key).and_then(|v| v.as_str()).unwrap_or_default() != value {
                            this.set_feature(feature, key, value.into(), cx);
                        }
                    })
                    .detach();
                    Field { feature, key, title, editor }
                })
                .collect(),
        )
    }
}
impl SettingsView {
    fn task_fields(&self, feature: Feature, cx: &gpui::App) -> Vec<Item> {
        let theme = olivin_ui::theme(cx);
        self.tasks_page
            .0
            .iter()
            .filter(|f| f.feature == feature)
            .map(|f| {
                Item::row(
                    f.key,
                    f.title,
                    "",
                    crate::named(div(), format!("tasks-{}", f.key))
                        .flex()
                        .items_center()
                        .w(px(250.))
                        .h(px(28.))
                        .px(px(8.))
                        .rounded(olivin_ui::RADIUS_S)
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .child(f.editor.clone()),
                )
            })
            .collect()
    }
    pub(super) fn tasks_items(&self, _: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let mut items = self.task_fields(Feature::Tasks, cx);
        for (key, title, default) in [
            ("dataview", "Use Dataview fields", false),
            ("count_at_top", "Show count at top", false),
            ("stamp_created", "Record creation date", false),
            ("stamp_done", "Record completion date", true),
            ("stamp_time", "Include time in task date stamps", false),
            ("stamp_cancelled", "Record cancellation date", true),
            ("successor_below", "Insert next occurrence below", false),
            ("remove_scheduled", "Remove scheduled date on completion", false),
            ("fuzzy", "Fuzzy quick search", true),
        ] {
            items.push(self.task_switch(Feature::Tasks, key, title, default, cx));
        }
        items
    }
    pub(super) fn task_notes_items(&self, _: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let mut items = self.task_fields(Feature::TaskNotes, cx);
        for (key, title, default) in [
            ("timeblocks", "Time blocks in daily notes", false),
            ("timeblocks_shown", "Show time blocks when a calendar opens", true),
            ("http_api", "Local task API (TaskNotes compatible)", false),
            ("generate_mdbase_types", "Offer mdbase type preview (creation requires confirmation)", false),
        ] {
            items.push(self.task_switch(Feature::TaskNotes, key, title, default, cx));
        }
        if self.feature(Feature::TaskNotes).get("generate_mdbase_types").and_then(|v| v.as_bool()).unwrap_or(false) {
            items.push(Item::row(
                "review-tasknotes-files",
                "Review missing TaskNotes files",
                "Preview before creating any files",
                self.button(
                    "tasks-review-tasknotes-files",
                    "Review…",
                    false,
                    |_, _, cx| cx.emit(SettingsEvent::ReviewTaskNotesFiles),
                    cx,
                ),
            ));
        }
        items.push(self.task_dialog(
            "copy-token",
            "Token of the task API on this device",
            "Copy",
            &actions::CopyApiToken,
            cx,
        ));
        items.push(self.task_dialog(
            "new-token",
            "New token; the old one stops working",
            "Renew",
            &actions::NewApiToken,
            cx,
        ));
        items.push(self.task_dialog(
            "calendars",
            "Google and Microsoft calendars",
            "Accounts…",
            &actions::ShowCalendarAccounts,
            cx,
        ));
        items.push(self.task_dialog("webhooks", "Webhooks", "Edit…", &actions::ShowWebhooks, cx));
        items
    }

    /// A row whose button leaves the settings and runs `action` in the window.
    fn task_dialog(
        &self,
        key: &'static str,
        title: &'static str,
        label: &'static str,
        action: &dyn gpui::Action,
        cx: &mut Context<Self>,
    ) -> Item {
        let action = action.boxed_clone();
        Item::row(
            key,
            title,
            "",
            self.button(
                &format!("tasks-{key}"),
                label,
                false,
                move |_, window, cx| {
                    cx.emit(SettingsEvent::Close);
                    window.dispatch_action(action.boxed_clone(), cx);
                },
                cx,
            ),
        )
    }

    fn task_switch(
        &self,
        feature: Feature,
        key: &'static str,
        title: &'static str,
        default: bool,
        cx: &mut Context<Self>,
    ) -> Item {
        let on = self.feature(feature).get(key).and_then(|v| v.as_bool()).unwrap_or(default);
        Item::row(
            key,
            title,
            "",
            self.switch(
                &format!("tasks-{key}"),
                on,
                move |this, _, cx| this.set_feature(feature, key, (!on).into(), cx),
                cx,
            ),
        )
    }
}
