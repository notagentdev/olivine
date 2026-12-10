//! The settings page "Features".

use gpui::{Context, Window, div, prelude::*};

use super::{FieldId, Item, SettingsEvent, SettingsView};

impl SettingsView {
    pub(super) fn daily_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        vec![
            Item::row(
                "daily-format",
                "Date format",
                "How the name of a daily note is written.",
                self.field_with_preview(FieldId::DailyFormat, window, cx),
            ),
            Item::row(
                "daily-folder",
                "New file location",
                "The folder daily notes are made in.",
                self.field_with_preview(FieldId::DailyFolder, window, cx),
            ),
            Item::row(
                "daily-template",
                "Template file location",
                "The note a new daily note starts from.",
                self.field_with_preview(FieldId::DailyTemplate, window, cx),
            ),
            Item::row(
                "daily-open",
                "Open daily note on startup",
                "Open today's note when the vault opens.",
                self.switch(
                    "settings-daily-open",
                    self.config.daily.open_at_start,
                    |this, _, cx| this.write(|config| config.daily.open_at_start = !config.daily.open_at_start, cx),
                    cx,
                ),
            ),
        ]
    }

    pub(super) fn templates_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        vec![
            Item::row(
                "templates-folder",
                "Template folder location",
                "The folder the templates are in.",
                self.field_with_preview(FieldId::TemplateFolder, window, cx),
            ),
            Item::row(
                "templates-date",
                "Date format",
                "How a template writes the date.",
                self.field_with_preview(FieldId::TemplateDate, window, cx),
            ),
            Item::row(
                "templates-time",
                "Time format",
                "How a template writes the time.",
                self.field_with_preview(FieldId::TemplateTime, window, cx),
            ),
        ]
    }

    pub(super) fn unique_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        vec![
            Item::row(
                "unique-format",
                "Format",
                "How the name of a unique note is written.",
                self.field_with_preview(FieldId::UniqueFormat, window, cx),
            ),
            Item::row(
                "unique-folder",
                "Folder",
                "The folder unique notes are made in. Empty: where new notes go.",
                self.field_with_preview(FieldId::UniqueFolder, window, cx),
            ),
            Item::row(
                "unique-template",
                "Template",
                "The note a new unique note starts from.",
                self.field_with_preview(FieldId::UniqueTemplate, window, cx),
            ),
        ]
    }

    pub(super) fn recovery_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        vec![
            Item::row(
                "recovery-on",
                "Snapshots",
                "Keep copies of notes while you work.",
                self.switch(
                    "settings-recovery-on",
                    self.config.recovery.on,
                    |this, _, cx| this.write(|config| config.recovery.on = !config.recovery.on, cx),
                    cx,
                ),
            ),
            Item::row(
                "recovery-every",
                "Snapshot interval",
                "Minutes between two snapshots of a note.",
                self.field_with_preview(FieldId::RecoveryEvery, window, cx),
            ),
            Item::row(
                "recovery-keep",
                "History length",
                "Days a snapshot is kept.",
                self.field_with_preview(FieldId::RecoveryKeep, window, cx),
            ),
            Item::row(
                "recovery-history",
                "Snapshot history",
                "View or clear this vault’s snapshots.",
                div()
                    .flex()
                    .gap_2()
                    .child(self.button(
                        "settings-recovery-view",
                        "View",
                        false,
                        |this, window, cx| {
                            this.commit_focused(window, cx);
                            cx.emit(SettingsEvent::ViewRecovery);
                        },
                        cx,
                    ))
                    .child(self.button(
                        if self.confirm_clear { "settings-recovery-confirm" } else { "settings-recovery-clear" },
                        if self.confirm_clear { "Clear all snapshots?" } else { "Clear" },
                        self.confirm_clear,
                        |this, _, cx| {
                            if this.confirm_clear {
                                cx.emit(SettingsEvent::ClearRecovery);
                            }
                            this.confirm_clear = !this.confirm_clear;
                            cx.notify();
                        },
                        cx,
                    )),
            ),
        ]
    }
}
