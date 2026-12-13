//! Task preferences are kept separately from the contents of a vault.
use super::{Item, SettingsView};
use crate::settings::{Feature, Features};
use gpui::{Context, Entity, Focusable, Window, div, prelude::*, px};
use olivin_editor::Editor;

struct Field {
    feature: Feature,
    key: &'static str,
    title: &'static str,
    editor: Entity<Editor>,
}
pub(super) struct Page(Vec<Field>);

impl Page {
    pub(super) fn new(features: &Features, window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let fields = [
            (Feature::Tasks, "filter", "Global filter", "Required text or tag"),
            (Feature::Tasks, "query", "Global query", "Query applied to every search"),
            (Feature::TaskNotes, "folder", "New task folder", "Vault root"),
            (Feature::TaskNotes, "tag", "Task tag", "task"),
            (Feature::TaskNotes, "property", "Identify by property instead", "Property name"),
            (Feature::TaskNotes, "value", "Required property value", "Value"),
            (Feature::TaskNotes, "timezone", "Time zone", "Device time zone"),
        ];
        Self(
            fields
                .into_iter()
                .map(|(feature, key, title, placeholder)| {
                    let text = features.get(feature).get(key).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
                    let editor = cx.new(|cx| Editor::single_line(text, placeholder, cx));
                    let field = editor.clone();
                    cx.on_blur(&editor.focus_handle(cx), window, move |this, _, cx| {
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
    fn task_fields(&self, feature: Feature) -> Vec<Item> {
        self.tasks_page
            .0
            .iter()
            .filter(|f| f.feature == feature)
            .map(|f| {
                Item::row(
                    f.key,
                    f.title,
                    "",
                    crate::named(div(), format!("tasks-{}", f.key)).w(px(250.)).child(f.editor.clone()),
                )
            })
            .collect()
    }
    pub(super) fn tasks_items(&self, _: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let mut items = self.task_fields(Feature::Tasks);
        for (key, title, default) in [
            ("dataview", "Use Dataview fields", false),
            ("count_at_top", "Show count at top", false),
            ("stamp_created", "Record creation date", false),
            ("stamp_done", "Record completion date", true),
            ("stamp_cancelled", "Record cancellation date", true),
            ("successor_below", "Insert next occurrence below", false),
            ("remove_scheduled", "Remove scheduled date on completion", false),
            ("fuzzy", "Fuzzy quick search", true),
        ] {
            let on = self.feature(Feature::Tasks).get(key).and_then(|v| v.as_bool()).unwrap_or(default);
            items.push(Item::row(
                key,
                title,
                "",
                self.switch(
                    &format!("tasks-{key}"),
                    on,
                    move |this, _, cx| this.set_feature(Feature::Tasks, key, (!on).into(), cx),
                    cx,
                ),
            ));
        }
        items
    }
    pub(super) fn task_notes_items(&self, _: &Window, _: &mut Context<Self>) -> Vec<Item> {
        self.task_fields(Feature::TaskNotes)
    }
}
