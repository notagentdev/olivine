//! The preview of the TaskNotes metadata upgrade (X02): the version the vault carries, the custom Bases and the
//! files a user chose to keep, the copies that would be made, and why nothing would be done. Behaviour:
//! `docs/features/tasks.md`, X02.
//!
//! The preview reads and writes nothing. It takes the text of `mdbase.yaml` that the workspace read, the custom
//! Bases the workspace found in the vault's own file list, the paths the user chose to keep, and the clock's stamp;
//! it asks [`mdbase::upgrade`] what an upgrade would do, then
//! [`crate::workspace::task_tab::commands::task_mdbase_backup`] which of those steps may be performed at all.
//! Only the paths the plan names are looked at, through the `probe` the caller passes, so the preview never lists the
//! vault on its own.
//!
//! What the dialog says is what the model says. A vault without `mdbase.yaml` has no version to read, so the
//! preview says that instead of showing steps; a version this app does not upgrade, a Base or a file that is a
//! symlink, a copy that would land on a file already there, all of them stop the preview with the reason the model
//! gives, and the dialog always adds that nothing has been written. No custom Base is ever named from a guess: the
//! Bases are the `.base` files of the vault as the scan found them, and when there are none the preview says so.

use std::path::Path;

use chrono::Utc;
use gpui::{
    App, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Render, Window, div, prelude::*, px,
};
use olivin_core::VaultPath;
use olivin_task_view::TaskEvent;
use olivin_tasks::mdbase;

use crate::workspace::Workspace;

use super::{task_backup_restore, task_backup_selection, task_mdbase_backup};

/// What the caller found at one path the plan names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Looked {
    /// What is there, as the upgrade cares about it.
    pub(crate) kind: task_mdbase_backup::Kind,
    /// The path of the first folder or file on the way that is a symlink, when there is one.
    pub(crate) link: Option<VaultPath>,
}

/// What one preview found, and what an upgrade would and would not do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Preflight {
    /// The version `mdbase.yaml` carries, as [`mdbase::version`] reads it.
    found: Option<String>,
    /// The custom Bases of the vault, in vault order.
    bases: Vec<VaultPath>,
    /// The notes, templates and settings the user chose to keep, in the caller's order.
    kept: Vec<VaultPath>,
    /// What an upgrade would do, or why it would do nothing.
    outcome: Outcome,
}

/// The answer of one preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The vault has no `mdbase.yaml`, so there is no version to upgrade.
    Absent,
    /// The steps an upgrade would perform, every copy before every rewrite.
    Ready(task_mdbase_backup::Prepared),
    /// Why an upgrade would write nothing.
    Stopped(String),
}

impl Preflight {
    /// Every line of the dialog, in the order it shows them: the version, the Bases, the chosen files, then what an
    /// upgrade would do or why it would do nothing.
    pub(crate) fn lines(&self) -> Vec<String> {
        let mut lines = vec![self.version_line()];
        lines.extend(header(
            &self.bases,
            "custom Bases: no .base file in this vault, so none is copied aside",
            "custom Bases: the .base files of this vault, copied aside before anything is rewritten:",
        ));
        lines.extend(header(
            &self.kept,
            "chosen to keep: nothing, so no note, template or setting is backed up",
            "chosen to keep: copied aside before anything is rewritten:",
        ));
        lines.extend(self.outcome_lines());
        lines
    }

    /// What `mdbase.yaml` says about the version, in the words of the model.
    fn version_line(&self) -> String {
        if self.outcome == Outcome::Absent {
            return format!("{}: not in this vault, so there is no version to read", mdbase::CONFIG);
        }
        match self.found.as_deref() {
            None => format!("{}: no version field this app reads, so nothing is rewritten", mdbase::CONFIG),
            Some(mdbase::CURRENT) => {
                format!("{}: version {}, already current, so nothing is rewritten", mdbase::CONFIG, mdbase::CURRENT)
            }
            Some(mdbase::PREVIOUS) => {
                format!("{}: version {} → {}", mdbase::CONFIG, mdbase::PREVIOUS, mdbase::CURRENT)
            }
            Some(other) => format!(
                "{}: version {other}, this app upgrades {} to {} and nothing else",
                mdbase::CONFIG,
                mdbase::PREVIOUS,
                mdbase::CURRENT
            ),
        }
    }

    /// The steps of an upgrade, or one line saying that nothing is planned.
    fn outcome_lines(&self) -> Vec<String> {
        match &self.outcome {
            Outcome::Absent => {
                vec!["nothing is planned: no file is copied and no metadata is rewritten".to_owned()]
            }
            Outcome::Stopped(reason) => {
                vec![reason.clone(), "nothing is planned, so no file is copied and no metadata is rewritten".to_owned()]
            }
            Outcome::Ready(prepared) => {
                let mut lines = vec![prepared.summary()];
                lines.extend(prepared.tasks().iter().map(|task| match task {
                    task_mdbase_backup::Task::Copy { from, to } => format!("copy {from} → {to}"),
                    task_mdbase_backup::Task::Rewrite { to, .. } => format!("rewrite {to}"),
                }));
                lines
            }
        }
    }
}

/// One header for a list of paths, then each path indented, or the one line that says the list is empty.
fn header(paths: &[VaultPath], empty: &str, title: &str) -> Vec<String> {
    if paths.is_empty() {
        return vec![empty.to_owned()];
    }
    let mut lines = vec![title.to_owned()];
    lines.extend(paths.iter().map(|path| format!("  {path}")));
    lines
}

/// What an upgrade of this vault would do, read-only.
///
/// `config` is the text of `mdbase.yaml`, or `None` when the vault has no such file; `bases` are the custom Bases
/// the vault holds; `kept` are the notes, templates and settings the user chose to keep; `stamp` is the folder of
/// this upgrade from the caller's clock. `probe` is called once for every path the plan names, and for no other
/// path, and answers `None` only when the path cannot be looked at.
pub(crate) fn preflight(
    config: Option<&str>,
    bases: &[VaultPath],
    kept: &[VaultPath],
    stamp: &str,
    probe: &mut dyn FnMut(&VaultPath) -> Option<Looked>,
) -> Preflight {
    let mut preview = Preflight { found: None, bases: bases.to_vec(), kept: kept.to_vec(), outcome: Outcome::Absent };
    let keys = mdbase::Keys::default();
    let Some(config) = config else { return preview };
    let Some(path) = VaultPath::new(mdbase::CONFIG) else { return preview };
    preview.found = mdbase::version(config, &keys);
    let documents = [mdbase::Document { path, text: config.to_owned() }];
    let upgrade = mdbase::Upgrade {
        documents: documents.to_vec(),
        bases: bases.to_vec(),
        backups: kept.to_vec(),
        stamp: stamp.to_owned(),
        changes: Vec::new(),
    };
    let plan = match mdbase::upgrade(&upgrade, &keys) {
        Ok(plan) => plan,
        Err(refusal) => {
            preview.outcome = Outcome::Stopped(refusal_reason(&refusal));
            return preview;
        }
    };
    let mut seen = Vec::new();
    let mut links = Vec::new();
    for named in planned(&plan) {
        let Some(looked) = probe(&named) else {
            preview.outcome = Outcome::Stopped(format!("TaskNotes: cannot look at {named}"));
            return preview;
        };
        if let Some(link) = &looked.link {
            links.push(link.clone());
        }
        seen.push(task_mdbase_backup::Seen { path: named, kind: looked.kind });
    }
    let request = task_mdbase_backup::Request {
        plan: &plan,
        documents: &documents,
        bases,
        backups: kept,
        stamp,
        seen: &seen,
        links: &links,
    };
    preview.outcome = match task_mdbase_backup::prepare(&request) {
        Ok(prepared) => Outcome::Ready(prepared),
        Err(problem) => Outcome::Stopped(problem.reason()),
    };
    preview
}

/// Why the model refused to plan an upgrade, in one line. [`mdbase::Refusal`] carries no wording of its own, so the
/// preview words it here and nowhere else.
pub(crate) fn refusal_reason(refusal: &mdbase::Refusal) -> String {
    match refusal {
        mdbase::Refusal::NotYaml { path } => {
            format!("TaskNotes: {path} is not one YAML mapping, so it is never written back")
        }
        mdbase::Refusal::MissingVersion { path } => format!("TaskNotes: {path} has no version field"),
        mdbase::Refusal::UnknownVersion { path, version } => format!(
            "TaskNotes: {path} is version {version}, this app upgrades {} to {} and nothing else",
            mdbase::PREVIOUS,
            mdbase::CURRENT
        ),
        mdbase::Refusal::InvalidStamp { stamp } => {
            format!("TaskNotes: {stamp} cannot name a folder of the copies")
        }
    }
}

/// Every path the plan names, each once: the source and the destination of every copy, and the file of every write.
fn planned(plan: &mdbase::Plan) -> Vec<VaultPath> {
    let mut paths: Vec<VaultPath> = Vec::new();
    for step in &plan.steps {
        let mut add = |path: &VaultPath| {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        };
        match step {
            mdbase::Step::Copy { from, to } => {
                add(from);
                add(to);
            }
            mdbase::Step::Write { to, .. } => add(to),
        }
    }
    paths
}

/// What is at `path` in the vault at `root`, with the first symlink on the way, when there is one. `None` when the
/// path cannot be looked at at all, e.g. because a folder on the way may not be read.
pub(crate) fn probe(root: &Path, path: &VaultPath) -> Option<Looked> {
    let chain = parts(path);
    for part in &chain {
        let metadata = match std::fs::symlink_metadata(part.to_fs(root)) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Some(Looked { kind: task_mdbase_backup::Kind::Missing, link: None });
            }
            Err(_) => return None,
        };
        if metadata.file_type().is_symlink() {
            return Some(Looked { kind: task_mdbase_backup::Kind::Missing, link: Some(part.clone()) });
        }
        if chain.last() == Some(part) {
            let kind = if metadata.is_dir() {
                task_mdbase_backup::Kind::Folder
            } else if metadata.is_file() {
                task_mdbase_backup::Kind::File
            } else {
                return None;
            };
            return Some(Looked { kind, link: None });
        }
    }
    None
}

/// `a/b/c.md` as `a`, `a/b`, `a/b/c.md`: every path the walk to a file passes, so a symlink anywhere on the way is
/// found.
fn parts(path: &VaultPath) -> Vec<VaultPath> {
    let mut parts: Vec<_> = std::iter::successors(Some(path.clone()), VaultPath::parent).collect();
    parts.reverse();
    parts
}

enum Pending {
    Generate(super::task_type_plan::Generation),
    Upgrade(task_mdbase_backup::Prepared, super::task_backup_apply::Snapshot),
    Restore(task_backup_restore::Restore),
}

/// A file list must be previewed again after any edit, including pasted text.
struct ExtraCopies {
    files: gpui::Entity<olivin_editor::Editor>,
    reviewed: String,
    config: String,
    bases: Vec<VaultPath>,
}

impl ExtraCopies {
    fn changed(&self, cx: &App) -> bool {
        self.files.read(cx).text() != self.reviewed
    }
}

/// The plan is consumed when the user confirms. An unsuccessful attempt requires a fresh preview.
pub(super) struct BackupPreviewDialog {
    lines: Vec<String>,
    root: std::path::PathBuf,
    pending: Option<Pending>,
    extra: Option<ExtraCopies>,
    title: &'static str,
    status: String,
    busy: bool,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for BackupPreviewDialog {}
impl EventEmitter<TaskEvent> for BackupPreviewDialog {}

impl Focusable for BackupPreviewDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BackupPreviewDialog {
    fn new(preview: Preflight, config: Option<String>, root: std::path::PathBuf, cx: &mut Context<Self>) -> Self {
        let lines = preview.lines();
        let (pending, status) = match preview.outcome {
            Outcome::Ready(plan) => match super::task_backup_apply::Snapshot::capture(&root, &plan) {
                Ok(snapshot) => (Some(Pending::Upgrade(plan, snapshot)), String::new()),
                Err(error) => (None, error),
            },
            _ => (None, String::new()),
        };
        let extra = config.filter(|_| pending.is_some()).map(|config| {
            let files = cx.new(|cx| olivin_editor::Editor::new(String::new(), cx));
            cx.observe(&files, |_, _, cx| cx.notify()).detach();
            ExtraCopies { files, reviewed: String::new(), config, bases: preview.bases }
        });
        Self {
            extra,
            title: "TaskNotes metadata upgrade",
            lines,
            root,
            pending,
            status,
            busy: false,
            focus: cx.focus_handle(),
        }
    }

    fn restore(root: std::path::PathBuf, cx: &mut Context<Self>) -> Self {
        let folder = root.clone();
        let work = cx.background_spawn(async move {
            let vault = olivin_vault::Vault::open(&folder).map_err(|error| error.to_string())?;
            if vault.root() != folder {
                return Err("The vault moved. Preview the recovery again.".to_owned());
            }
            task_backup_restore::preview(&vault)
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(plan) => {
                        this.lines = vec![
                            format!("Backup file  {}", plan.source()),
                            format!("Version to restore  {}", plan.version()),
                            "Only mdbase.yaml will change. Notes, custom Bases and backup files will be kept."
                                .to_owned(),
                        ];
                        this.status = plan.summary();
                        this.pending = Some(Pending::Restore(plan));
                    }
                    Err(reason) => this.status = reason,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self {
            extra: None,
            title: "Restore TaskNotes metadata",
            lines: Vec::new(),
            root,
            pending: None,
            status: "Looking for the latest compatible metadata backup…".into(),
            busy: false,
            focus: cx.focus_handle(),
        }
    }

    fn review(&mut self, cx: &mut Context<Self>) {
        let Some(extra) = &mut self.extra else { return };
        let text = extra.files.read(cx).text().to_owned();
        self.pending = None;
        self.lines.clear();
        let kept = match task_backup_selection::selected(&text, &extra.bases) {
            Ok(paths) => paths,
            Err(reason) => {
                self.status = reason;
                return cx.notify();
            }
        };
        let stamp = Utc::now().format("%Y-%m-%dT%H%M%S").to_string();
        let preview = preflight(Some(&extra.config), &extra.bases, &kept, &stamp, &mut |path| probe(&self.root, path));
        self.lines = preview.lines();
        self.status.clear();
        if let Outcome::Ready(plan) = preview.outcome {
            match super::task_backup_apply::Snapshot::capture(&self.root, &plan) {
                Ok(snapshot) => {
                    extra.reviewed = text;
                    self.pending = Some(Pending::Upgrade(plan, snapshot));
                }
                Err(error) => self.status = error,
            }
        }
        cx.notify();
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.extra.as_ref().is_some_and(|extra| extra.changed(cx)) {
            return self.review(cx);
        }
        let Some(plan) = self.pending.take() else { return };
        self.extra = None;
        let root = self.root.clone();
        self.busy = true;
        let (progress, success, failure) = match &plan {
            Pending::Generate(_) => ("Creating the task type…", "The TaskNotes type is ready.", "Creation stopped."),
            Pending::Restore(_) => (
                "Restoring metadata from the selected backup…",
                "Metadata restored. The backup has been kept.",
                "Recovery stopped.",
            ),
            Pending::Upgrade(..) => (
                "Creating backups before upgrading the metadata…",
                "Metadata upgraded. The original files are in the backup locations shown above.",
                "Upgrade stopped.",
            ),
        };
        self.status = progress.into();
        cx.notify();
        let work = cx.background_spawn(async move {
            let vault = olivin_vault::Vault::open(&root).map_err(|error| error.to_string())?;
            if vault.root() != root {
                return Err("The vault moved. Open the preview again.".to_owned());
            }
            match plan {
                Pending::Generate(generation) => generation.apply(&vault),
                Pending::Upgrade(upgrade, snapshot) => {
                    snapshot.check(vault.root())?;
                    super::task_backup_apply::apply(&vault, &upgrade)
                }
                Pending::Restore(recovery) => recovery.apply(&vault),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.status = match result {
                    Ok(()) => success.into(),
                    Err(error) => format!("{failure} {error}"),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for BackupPreviewDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = olivin_ui::theme(cx);
        let generating = matches!(self.pending, Some(Pending::Generate(_)));
        let (button, label) = if generating {
            ("confirm-task-type", "Create missing files")
        } else if matches!(self.pending, Some(Pending::Restore(_))) {
            ("confirm-task-restore", "Restore mdbase.yaml from backup")
        } else {
            ("confirm-task-upgrade", "Create backups and upgrade metadata")
        };
        let changed = self.extra.as_ref().is_some_and(|extra| extra.changed(cx));
        let show_review = self.extra.is_some() && (changed || self.pending.is_none());
        let rows =
            self.lines.iter().filter(|_| !changed || self.pending.is_none()).enumerate().map(|(index, line)| {
                div().id(index).pb_1().text_xs().text_color(colors.text_muted).child(line.clone())
            });
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .pt(px(80.))
            .track_focus(&self.focus)
            .occlude()
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key.as_str() == "escape" {
                    if !this.busy {
                        cx.emit(DismissEvent);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("backup-preflight")
                    .debug_selector(|| "backup-preflight".to_owned())
                    .w(px(560.))
                    .max_h_full()
                    .overflow_y_scroll()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .bg(colors.background)
                    .text_color(colors.text)
                    .p_3()
                    .rounded_lg()
                    .child(div().pb_1().child(self.title))
                    .child(div().pb_2().text_xs().text_color(colors.text_faint).child(if self.status.is_empty() {
                        "Review the files below. No changes have been made.".to_owned()
                    } else {
                        self.status.clone()
                    }))
                    .when_some(self.extra.as_ref(), |panel, extra| {
                        panel
                            .child(
                                div()
                                    .text_xs()
                                    .pb_1()
                                    .child("Optional backups · one vault path per line, e.g. Templates/Task.md"),
                            )
                            .child(
                                crate::workspace::base_menus::field("task-backup-files", &extra.files, colors)
                                    .flex_none()
                                    .h(px(64.)),
                            )
                            .when(show_review, |panel| {
                                panel.child(
                                    crate::named(
                                        div().cursor_pointer().my_1().p_2().rounded_md().bg(colors.surface_hover),
                                        "review-task-files",
                                    )
                                    .child("Review files to back up")
                                    .on_click(cx.listener(|this, _, _, cx| this.review(cx))),
                                )
                            })
                    })
                    .map(|panel| {
                        if generating {
                            panel.child(
                                div()
                                    .id("task-type-source")
                                    .max_h(px(190.))
                                    .flex_shrink_0()
                                    .overflow_y_scroll()
                                    .children(rows),
                            )
                        } else {
                            panel.children(rows)
                        }
                    })
                    .when(self.pending.is_some() && !changed, |panel| {
                        panel.child(
                            div()
                                .id(button)
                                .debug_selector(move || button.into())
                                .cursor_pointer()
                                .mt_2()
                                .rounded_md()
                                .p_2()
                                .bg(colors.surface_hover)
                                .child(label)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm(cx))),
                        )
                    })
                    .child(div().pt_2().text_xs().text_color(colors.text_faint).child(if self.busy {
                        "Please wait for the file operation to finish."
                    } else {
                        "Esc closes this dialog"
                    })),
            )
    }
}

impl Workspace {
    pub(in crate::workspace) fn preview_task_type(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vault = self.session.vault();
        let root = vault.root().to_path_buf();
        let (lines, pending) = match super::task_type_plan::Generation::prepare(vault, self.task_type_fields()) {
            Ok((lines, plan)) => (lines, plan.map(Pending::Generate)),
            Err(reason) => (vec![reason], None),
        };
        let view = cx.new(|cx| BackupPreviewDialog {
            lines,
            pending,
            root,
            extra: None,
            title: "Generate TaskNotes type",
            status: String::new(),
            busy: false,
            focus: cx.focus_handle(),
        });
        self.show_task_dialog(view, window, cx);
    }

    pub(in crate::workspace) fn preview_task_mdbase_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.session.vault().root().to_path_buf();
        let view = cx.new(|cx| BackupPreviewDialog::restore(root, cx));
        self.show_task_dialog(view, window, cx);
    }

    /// Show what an upgrade of the generated metadata would do in this vault, read-only (X02): the version of
    /// `mdbase.yaml`, the custom Bases the vault holds, and the copies and rewrites of the plan, or why there is
    /// none. Nothing is copied and nothing is rewritten.
    pub(in crate::workspace) fn preview_task_mdbase_upgrade(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vault = self.session.vault();
        let config = VaultPath::new(mdbase::CONFIG).and_then(|path| {
            let looked = probe(vault.root(), &path)?;
            if looked.link.is_some() || looked.kind != task_mdbase_backup::Kind::File {
                return None;
            }
            vault.read(&path).ok()
        });
        let bases: Vec<VaultPath> = self
            .session
            .file_paths()
            .iter()
            .filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("base")))
            .cloned()
            .collect();
        let kept: Vec<VaultPath> = Vec::new();
        let stamp = Utc::now().format("%Y-%m-%dT%H%M%S").to_string();
        let root = self.session.vault().root().to_path_buf();
        let preview = preflight(config.as_deref(), &bases, &kept, &stamp, &mut |path| probe(&root, path));
        let view = cx.new(|cx| BackupPreviewDialog::new(preview, config, root, cx));
        self.show_task_dialog(view, window, cx);
    }
}

#[cfg(test)]
#[path = "task_backup_preview_tests.rs"]
mod task_backup_preview_tests;
