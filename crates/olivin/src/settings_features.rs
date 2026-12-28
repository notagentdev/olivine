//! The settings page "Features".

use gpui::{Context, Window, div, prelude::*};
use olivin_terminal::SessionProgram;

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

    pub(super) fn git_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let on = Item::row(
            "git-on",
            "Use Git",
            "Commit, pull and push this vault with Git.",
            self.switch(
                "settings-git-on",
                self.config.git.on,
                |this, _, cx| this.write(|config| config.git.on = !config.git.on, cx),
                cx,
            ),
        );
        if !self.config.git.on {
            return vec![on];
        }
        let branch = match &self.git_branch {
            Some(Ok(branch)) => branch.as_str(),
            Some(Err(olivin_vault::GitError::NoRepository)) => "No repository",
            Some(Err(olivin_vault::GitError::Missing)) => "Git was not found.",
            Some(Err(olivin_vault::GitError::Failed(message))) => message.as_str(),
            None => "Reading Git status…",
        };
        let repository = div().flex().items_center().gap_2().child(branch.to_owned()).when(
            matches!(self.git_branch, Some(Err(olivin_vault::GitError::NoRepository))),
            |row| {
                row.child(self.button(
                    "settings-git-init",
                    "Initialize",
                    false,
                    |_, _, cx| cx.emit(SettingsEvent::GitInit),
                    cx,
                ))
            },
        );
        vec![
            on,
            Item::row("git-repository", "Repository", "", repository),
            Item::row("git-remote", "Remote", "", self.field(FieldId::GitRemote, window, cx)),
            Item::row(
                "git-auto-minutes",
                "Auto commit and sync",
                "Minutes between two automatic commits and syncs. 0 turns it off.",
                self.field(FieldId::GitAutoMinutes, window, cx),
            ),
            Item::row(
                "git-pull-on-open",
                "Pull when the vault opens",
                "",
                self.switch(
                    "settings-git-pull-on-open",
                    self.config.git.pull_on_open,
                    |this, _, cx| this.write(|config| config.git.pull_on_open = !config.git.pull_on_open, cx),
                    cx,
                ),
            ),
            Item::row(
                "git-submodules",
                "Submodules",
                "Init, update, and commit and sync go through the submodules too.",
                self.switch(
                    "settings-git-submodules",
                    self.config.git.submodules,
                    |this, _, cx| this.write(|config| config.git.submodules = !config.git.submodules, cx),
                    cx,
                ),
            ),
            Item::row(
                "git-message",
                "Commit message",
                "{{date}} and {{time}} take the formats of the page Templates.",
                self.field(FieldId::GitMessage, window, cx),
            ),
        ]
    }

    pub(super) fn terminal_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let sessions = div().flex().gap_1().children(SessionProgram::choices().into_iter().map(|(name, label)| {
            self.button(
                &format!("settings-terminal-sessions-{name}"),
                label,
                self.terminal_sessions == name,
                move |this, _, cx| {
                    name.clone_into(&mut this.terminal_sessions);
                    cx.emit(SettingsEvent::TerminalSessions(name.to_owned()));
                    cx.notify();
                },
                cx,
            )
        }));
        vec![
            Item::row(
                "terminal-shell",
                "Shell",
                "The shell executable. Leave blank to use your default shell.",
                self.field(FieldId::TerminalShell, window, cx),
            ),
            Item::row(
                "terminal-restore",
                "Restore terminals",
                "Terminal tabs and their output come back after a restart.",
                self.switch(
                    "settings-terminal-restore",
                    self.terminal_restore,
                    |this, _, cx| {
                        this.terminal_restore = !this.terminal_restore;
                        cx.emit(SettingsEvent::TerminalRestore(this.terminal_restore));
                        cx.notify();
                    },
                    cx,
                ),
            ),
            Item::row(
                "terminal-restore-lines",
                "Lines to restore",
                "Any number. Leave blank for all lines of the scrollback.",
                self.field(FieldId::TerminalRestoreLines, window, cx),
            ),
            Item::row(
                "terminal-sessions",
                "Keep sessions running",
                if cfg!(windows) {
                    "Not on Windows: none of dtach, tmux and screen exists there."
                } else {
                    "The shell lives on when the app ends. Needs dtach, tmux or screen."
                },
                sessions,
            ),
            Item::row(
                "terminal-font-size",
                "Font size",
                "The terminal uses the monospace font from Appearance.",
                self.field(FieldId::TerminalFontSize, window, cx),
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
