//! Git commands and views for an open vault. The vault runner owns the Git protocol. Contract: `docs/contracts.md`,
//! "Stage 9, second set: Git in the app" and "Stage 26", "Git: the rest".

use std::ops::Range;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use gpui::{App, Context, Div, Entity, Stateful, Task, WeakEntity, div, prelude::*, px, uniform_list};
use olivin_core::VaultPath;
use olivin_editor::Editor;
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon_button, theme};
use olivin_vault::{
    Branch, ChangeKind, Git, GitChange, GitError, GitStatus, GitSync, Snapshots, Staging, Submodule, SubmoduleState,
    fill, now,
};

use super::Workspace;
use crate::named;

#[path = "git/askpass.rs"]
mod askpass;
#[path = "git/authorship.rs"]
mod authorship;
#[path = "git/branches.rs"]
mod branches;
#[path = "git/clone.rs"]
pub(crate) mod clone;
#[path = "git/commands.rs"]
pub(crate) mod commands;
#[path = "git/dialog.rs"]
pub(crate) mod dialog;
#[path = "git/history.rs"]
pub(super) mod history;
#[path = "git/tab.rs"]
pub(super) mod tab;

use dialog::{DialogEvent, GitDialog};

struct Snapshot {
    status: Result<Arc<GitStatus>, GitError>,
    origin: String,
    /// The lists of the tab, or why they could not be read.
    files: Result<Arc<Staging>, GitError>,
    submodules: Arc<Vec<Submodule>>,
}

impl Snapshot {
    fn read(git: &Git, cancelled: &AtomicBool) -> Self {
        let status = git.status();
        let go_on = status.is_ok() && !cancelled.load(Ordering::Relaxed);
        let origin = if go_on { git.remote().ok().flatten().unwrap_or_default() } else { String::new() };
        let files = if go_on { git.files() } else { Ok(Staging::default()) };
        let submodules = if go_on { git.submodules().unwrap_or_default() } else { Vec::new() };
        Self { status: status.map(Arc::new), origin, files: files.map(Arc::new), submodules: Arc::new(submodules) }
    }
}

/// What a dialog does after "yes".
type After = Box<dyn FnOnce(&mut Workspace, &mut gpui::Window, &mut Context<Workspace>)>;

/// What the open dialog is for.
enum Purpose {
    /// A text is lost for good by what comes after.
    Lose(After),
    Discard {
        paths: Vec<String>,
        staged: bool,
    },
    Ask(olivin_vault::Ask),
    Branches(Vec<Branch>),
    NewBranch,
    RenameBranch(String),
    DeleteBranch(String),
}

pub(super) struct State {
    scroll: gpui::ScrollHandle,
    changes_scroll: gpui::UniformListScrollHandle,
    snapshot: Option<Snapshot>,
    busy: bool,
    probe: Option<Task<()>>,
    refresh: bool,
    timer: Option<Task<()>>,
    last_run: Instant,
    cancelled: Arc<AtomicBool>,
    /// The field above the lists that takes the commit message.
    message: Entity<Editor>,
    dialog: Option<(Entity<GitDialog>, Purpose)>,
    asks: askpass::Asks,
    pub(super) history: history::History,
    authorship: authorship::Authorship,
    clone_dialog: Option<Entity<clone::CloneDialog>>,
    /// More environment for the runs of a test, such as Git's permission for local submodules.
    #[cfg(test)]
    pub(super) env_for_test: Vec<(String, String)>,
}

impl State {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        Self {
            scroll: gpui::ScrollHandle::new(),
            changes_scroll: gpui::UniformListScrollHandle::new(),
            snapshot: None,
            busy: false,
            probe: None,
            refresh: false,
            timer: None,
            last_run: cx.background_executor().now(),
            cancelled: Arc::default(),
            message: cx.new(|cx| Editor::single_line(String::new(), "Commit message", cx)),
            dialog: None,
            asks: askpass::Asks::default(),
            history: history::History::default(),
            authorship: authorship::Authorship::default(),
            clone_dialog: None,
            #[cfg(test)]
            env_for_test: Vec::new(),
        }
    }

    pub(super) fn branch(&self) -> Option<Result<String, GitError>> {
        self.snapshot
            .as_ref()
            .map(|snapshot| snapshot.status.as_deref().map(branch).map(str::to_owned).map_err(Clone::clone))
    }

    pub(super) fn origin(&self) -> &str {
        self.snapshot.as_ref().map(|snapshot| snapshot.origin.as_str()).unwrap_or_default()
    }

    fn files(&self) -> Option<&Arc<Staging>> {
        self.snapshot.as_ref().and_then(|snapshot| snapshot.files.as_ref().ok())
    }

    pub(super) fn status_label(&self) -> Option<String> {
        if self.busy {
            return Some("Syncing…".into());
        }
        let status = self.snapshot.as_ref()?.status.as_ref().ok()?;
        Some(match status.changes.len() {
            0 => branch(status).into(),
            1 => format!("{} · 1 change", branch(status)),
            count => format!("{} · {count} changes", branch(status)),
        })
    }

    /// The dialog of Git, when one is open.
    pub(super) fn dialog(&self) -> Option<&Entity<GitDialog>> {
        self.dialog.as_ref().map(|(dialog, _)| dialog)
    }

    /// The open dialog of Git or of a clone, drawn over the workspace.
    pub(super) fn modal(&self) -> Option<gpui::AnyElement> {
        self.dialog()
            .map(|dialog| dialog.clone().into_any_element())
            .or_else(|| self.clone_dialog.clone().map(IntoElement::into_any_element))
    }

    /// Whether a dialog of Git takes the keys.
    pub(super) fn modal_open(&self) -> bool {
        self.dialog.is_some() || self.clone_dialog.is_some()
    }
}

pub(super) enum Run {
    Init,
    /// Commit and sync, with the message of the field.
    Sync,
    /// The timer's commit and sync: the template, never a message the user is still typing.
    AutoSync,
    /// What is staged, or everything when nothing is.
    Commit,
    CommitAll,
    Amend,
    Pull,
    Push,
    Remote(String),
    Stage(Vec<String>),
    Unstage(Vec<String>),
    Discard(Vec<String>),
    DiscardStaged(Vec<String>),
    Apply {
        patch: String,
        cached: bool,
        reverse: bool,
    },
    CreateBranch(String),
    Switch(Branch),
    RenameBranch(String, String),
    DeleteBranch(String),
    Merge(String),
    Publish(String),
    SubmoduleInit,
    SubmoduleUpdate,
}

impl Run {
    /// Whether the run may reach a remote, which can ask for a password.
    fn network(&self) -> bool {
        matches!(
            self,
            Self::Sync
                | Self::AutoSync
                | Self::Pull
                | Self::Push
                | Self::Publish(_)
                | Self::SubmoduleInit
                | Self::SubmoduleUpdate
        )
    }

    /// Whether the run takes the message of the field.
    fn uses_message(&self) -> bool {
        matches!(self, Self::Sync | Self::Commit | Self::CommitAll | Self::Amend)
    }

    /// Does the run: what the status bar says about it when it ended without an error, and whether it committed.
    fn execute(self, git: &Git, message: &str, submodules: bool) -> Result<(Option<String>, bool), GitError> {
        let done = |result: Result<(), GitError>| result.map(|()| (None, false));
        let conflicted = |what: &str, files: &[String]| {
            (!files.is_empty()).then(|| format!("Git: the {what} left conflicts in {}", files.join(", ")))
        };
        match self {
            Self::Init => done(git.init()),
            Self::Sync | Self::AutoSync => {
                let synced = if submodules { git.sync_with_submodules(message)? } else { git.sync(message)? };
                Ok((conflicted("pull", &synced.conflicts), synced.committed))
            }
            Self::Commit => git.commit(message).map(|committed| (None, committed)),
            Self::CommitAll => git.commit_all(message).map(|committed| (None, committed)),
            Self::Amend => git.amend((!message.is_empty()).then_some(message)).map(|()| (None, true)),
            Self::Pull => {
                let conflicts = git.pull()?;
                if conflicts.is_empty() && submodules {
                    git.submodule_update()?;
                }
                Ok((conflicted("pull", &conflicts), false))
            }
            Self::Push => done(git.push()),
            Self::Remote(url) => done(git.set_remote(&url)),
            Self::Stage(paths) => done(git.stage(&paths)),
            Self::Unstage(paths) => done(git.unstage(&paths)),
            Self::Discard(paths) => done(git.discard(&paths)),
            Self::DiscardStaged(paths) => done(git.discard_staged(&paths)),
            Self::Apply { patch, cached, reverse } => done(git.apply(&patch, cached, reverse)),
            Self::CreateBranch(name) => done(git.create_branch(&name)),
            Self::Switch(branch) => {
                let blocking = git.switch_branch(&branch)?;
                let note = (!blocking.is_empty())
                    .then(|| format!("Git: {} cannot be switched to; changes in {}", branch.name, blocking.join(", ")));
                Ok((note, false))
            }
            Self::RenameBranch(from, to) => done(git.rename_branch(&from, &to)),
            Self::DeleteBranch(name) => done(git.delete_branch(&name)),
            Self::Merge(name) => Ok((conflicted("merge", &git.merge(&name)?), false)),
            Self::Publish(name) => done(git.publish(&name)),
            Self::SubmoduleInit => done(git.submodule_init()),
            Self::SubmoduleUpdate => done(git.submodule_update()),
        }
    }
}

fn branch(status: &GitStatus) -> &str {
    status.branch.as_deref().unwrap_or("Detached HEAD")
}

fn kind_letter(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "A",
        ChangeKind::Modified => "M",
        ChangeKind::Deleted => "D",
        ChangeKind::Renamed => "R",
        ChangeKind::Conflict => "C",
    }
}

/// One row of the list of the Git tab.
#[derive(Clone)]
enum PanelRow {
    Header { staged: bool, count: usize },
    File { change: GitChange, staged: bool },
    Submodules,
    Submodule(Submodule),
}

fn panel_rows(files: &Staging, submodules: &[Submodule]) -> Vec<PanelRow> {
    let mut rows = Vec::new();
    for (staged, list) in [(true, &files.staged), (false, &files.changes)] {
        if staged && list.is_empty() {
            continue;
        }
        rows.push(PanelRow::Header { staged, count: list.len() });
        rows.extend(list.iter().map(|change| PanelRow::File { change: change.clone(), staged }));
    }
    if !submodules.is_empty() {
        rows.push(PanelRow::Submodules);
        rows.extend(submodules.iter().cloned().map(PanelRow::Submodule));
    }
    rows
}

fn small_button(
    id: String,
    icon: IconName,
    workspace: &WeakEntity<Workspace>,
    cx: &App,
    action: impl Fn(&mut Workspace, &mut gpui::Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div> {
    let workspace = workspace.clone();
    icon_button(gpui::SharedString::from(id.clone()), icon, cx).debug_selector(move || id.clone()).on_click(
        move |_, window, cx| {
            cx.stop_propagation();
            workspace.update(cx, |ws, cx| action(ws, window, cx)).ok();
        },
    )
}

fn panel_row(row: &PanelRow, workspace: &WeakEntity<Workspace>, colors: &Theme, cx: &App) -> Stateful<Div> {
    match row {
        PanelRow::Header { staged, count } => {
            let (title, id) =
                if *staged { ("Staged changes", "git-staged-title") } else { ("Changes", "git-changes-title") };
            let staged = *staged;
            let all = move |ws: &Workspace| {
                ws.git.files().map_or_else(Vec::new, |files| {
                    let list = if staged { &files.staged } else { &files.changes };
                    list.iter().map(|change| change.path.clone()).collect()
                })
            };
            named(div(), id)
                .w_full()
                .flex()
                .items_center()
                .h(px(24.))
                .gap_1()
                .text_color(colors.text_muted)
                .child(div().flex_1().child(format!("{title} ({count})")))
                .child(small_button(
                    format!("{id}-{}", if staged { "unstage" } else { "stage" }),
                    if staged { IconName::Remove } else { IconName::Add },
                    workspace,
                    cx,
                    move |ws, _, cx| {
                        let paths = all(ws);
                        ws.run_git(if staged { Run::Unstage(paths) } else { Run::Stage(paths) }, cx);
                    },
                ))
                .child(small_button(
                    format!("{id}-discard"),
                    IconName::Discard,
                    workspace,
                    cx,
                    move |ws, window, cx| {
                        let paths = all(ws);
                        ws.ask_discard(paths, staged, window, cx);
                    },
                ))
        }
        PanelRow::File { change, staged } => {
            let staged = *staged;
            let kind = kind_letter(change.kind);
            let color = if change.kind == ChangeKind::Conflict { colors.accent } else { colors.text_muted };
            let (row_id, kind_id) = if staged {
                (format!("git-staged-{}", change.path), format!("git-staged-kind-{kind}-{}", change.path))
            } else {
                (format!("git-change-{}", change.path), format!("git-kind-{kind}-{}", change.path))
            };
            let path = change.path.clone();
            let open = workspace.clone();
            let hover = colors.control;
            let paths = vec![path.clone()];
            let (stage_paths, discard_paths) = (paths.clone(), paths.clone());
            named(div(), row_id)
                .w_full()
                .flex()
                .items_center()
                .h(px(24.))
                .gap_2()
                .px_1()
                .rounded(RADIUS_S)
                .cursor_pointer()
                .hover(move |row| row.bg(hover))
                .child(named(div(), kind_id).w(px(12.)).flex_shrink_0().text_color(color).child(kind))
                .child(div().flex_1().truncate().child(change.path.clone()))
                .when_some(VaultPath::new(&change.path).filter(|_| change.kind != ChangeKind::Deleted), |row, file| {
                    row.child(small_button(
                        format!("git-open-{}", change.path),
                        IconName::GoToFile,
                        workspace,
                        cx,
                        move |ws, window, cx| ws.open_path(&file, window, cx),
                    ))
                })
                .child(small_button(
                    format!("git-{}-{}", if staged { "unstage" } else { "stage" }, change.path),
                    if staged { IconName::Remove } else { IconName::Add },
                    workspace,
                    cx,
                    move |ws, _, cx| {
                        let paths = stage_paths.clone();
                        ws.run_git(if staged { Run::Unstage(paths) } else { Run::Stage(paths) }, cx);
                    },
                ))
                .child(small_button(
                    format!("git-discard-{}", change.path),
                    IconName::Discard,
                    workspace,
                    cx,
                    move |ws, window, cx| ws.ask_discard(discard_paths.clone(), staged, window, cx),
                ))
                .on_click(move |_, window, cx| {
                    open.update(cx, |ws, cx| ws.open_git_change(&path, staged, window, cx)).ok();
                })
        }
        PanelRow::Submodules => named(div(), "git-submodules-title")
            .w_full()
            .flex()
            .items_center()
            .h(px(24.))
            .gap_1()
            .text_color(colors.text_muted)
            .child(div().flex_1().child("Submodules"))
            .child(small_button("git-submodules-init".into(), IconName::Add, workspace, cx, |ws, _, cx| {
                ws.run_git(Run::SubmoduleInit, cx)
            }))
            .child(small_button("git-submodules-update".into(), IconName::Refresh, workspace, cx, |ws, _, cx| {
                ws.run_git(Run::SubmoduleUpdate, cx)
            })),
        PanelRow::Submodule(submodule) => {
            let state = match submodule.state {
                SubmoduleState::NotInitialized => "not initialized",
                SubmoduleState::Clean => "clean",
                SubmoduleState::NewCommits => "new commits",
                SubmoduleState::Modified => "modified",
                SubmoduleState::Untracked => "untracked files",
            };
            named(div(), format!("git-submodule-{}", submodule.path))
                .w_full()
                .flex()
                .items_center()
                .h(px(24.))
                .gap_2()
                .px_1()
                .child(div().flex_1().truncate().child(submodule.path.clone()))
                .child(div().text_color(colors.text_faint).child(state))
        }
    }
}

impl Workspace {
    pub(super) fn git_enabled(&self) -> bool {
        self.session.config().git.on
    }

    pub(super) fn require_git(&mut self, cx: &mut Context<Self>) -> bool {
        if self.git_enabled() {
            return true;
        }
        self.report("Git is off.", cx);
        false
    }

    pub(super) fn git_enabled_changed(&mut self, cx: &mut Context<Self>) {
        if self.git_enabled() {
            self.git.last_run = cx.background_executor().now();
        } else {
            // Cancel queued work, but let a runner call that has already started finish.
            std::mem::take(&mut self.git.cancelled).store(true, Ordering::Relaxed);
            self.git.snapshot = None;
            self.git.refresh = false;
            self.stop_authorship(cx);
        }
    }

    pub(super) fn start_git(&mut self, cx: &mut Context<Self>) {
        if !self.git_enabled() {
            return;
        }
        if self.session.config().git.pull_on_open {
            self.run_git(Run::Pull, cx);
        } else {
            self.schedule_git(cx);
        }
        if !self.git.busy {
            self.refresh_git(cx);
        }
    }

    pub(super) fn schedule_git(&mut self, cx: &mut Context<Self>) {
        self.git.timer = None;
        let minutes = self.session.config().git.auto_minutes;
        if !self.git_enabled() || minutes == 0 || self.git.busy {
            return;
        }
        let elapsed = cx.background_executor().now().saturating_duration_since(self.git.last_run);
        let wait = Duration::from_secs(u64::from(minutes) * 60).saturating_sub(elapsed);
        self.git.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| this.run_git(Run::AutoSync, cx)).ok();
        }));
    }

    pub(super) fn refresh_git(&mut self, cx: &mut Context<Self>) {
        if !self.git_enabled() {
            return;
        }
        self.refresh_authorship(cx);
        if self.git.busy || self.git.probe.is_some() {
            self.git.refresh = true;
            return;
        }
        self.git.refresh = false;
        let git = Git::new(self.vault_root());
        let cancelled = self.git.cancelled.clone();
        self.git.probe = Some(cx.spawn(async move |this, cx| {
            let gate = cancelled.clone();
            let snapshot = cx
                .background_executor()
                .spawn(async move { (!gate.load(Ordering::Relaxed)).then(|| Snapshot::read(&git, &gate)) })
                .await;
            this.update(cx, |this, cx| {
                // A run has taken this task to wait for it; it will request its own snapshot.
                if !this.git.busy {
                    this.git.probe = None;
                    if let Some(snapshot) = snapshot.filter(|_| !cancelled.load(Ordering::Relaxed)) {
                        this.show_git_snapshot(snapshot, cx);
                    }
                    if this.git.refresh {
                        this.refresh_git(cx);
                    }
                }
            })
            .ok();
        }));
    }

    /// The message of a commit: the field, or the template when it is empty or the run does not take it.
    fn commit_message(&self, run: &Run, cx: &App) -> String {
        let typed = self.git.message.read(cx).text().trim().to_owned();
        // An amend without a message keeps the message of the last commit.
        if matches!(run, Run::Amend) || (run.uses_message() && !typed.is_empty()) {
            return typed;
        }
        let config = self.session.config();
        let template =
            if config.git.message.is_empty() { GitSync::default().message } else { config.git.message.clone() };
        fill(&template, "", &now(), &config.templates)
    }

    pub(super) fn run_git(&mut self, run: Run, cx: &mut Context<Self>) {
        if !self.require_git(cx) || matches!(&run, Run::Remote(url) if url == self.git.origin()) {
            return;
        }
        if self.git.busy {
            if let Run::Remote(url) = run {
                self.report("Git: remote not changed while another operation is running.", cx);
                if let Some(view) = &self.settings_view {
                    view.update(cx, |view, cx| view.reject_busy_git_remote(&url, cx));
                }
            } else if !matches!(run, Run::AutoSync) {
                self.report("Git: not done while another operation is running.", cx);
            }
            return;
        }
        if !self.save_before_leaving(cx) || self.tabs.iter().any(|tab| tab.save.dirty) {
            self.git.last_run = cx.background_executor().now();
            self.schedule_git(cx);
            return;
        }
        self.git.busy = true;
        self.git.timer = None;
        self.git.refresh = false;
        let message = self.commit_message(&run, cx);
        // The field empties after a commit, unless words were typed during the run.
        let typed = run.uses_message().then(|| self.git.message.read(cx).text().to_owned());
        let submodules = self.session.config().git.submodules;
        let env = if run.network() { self.start_git_asks(cx) } else { Vec::new() };
        #[cfg(test)]
        let env = [env, self.git.env_for_test.clone()].concat();
        let git = Git::new(self.vault_root()).with_env(env);
        let probe = self.git.probe.take();
        let cancelled = self.git.cancelled.clone();
        let window = self.window;
        cx.notify();
        cx.spawn(async move |this, cx| {
            // `git status` may refresh the index. Don't start a mutation while a probe is still running.
            if let Some(probe) = probe {
                probe.await;
            }
            let gate = cancelled.clone();
            let root = git.root().to_path_buf();
            let result = cx
                .background_executor()
                .spawn(async move { (!gate.load(Ordering::Relaxed)).then(|| run.execute(&git, &message, submodules)) })
                .await;
            this.update(cx, |this, cx| {
                this.git.busy = false;
                this.git.last_run = cx.background_executor().now();
                this.schedule_git(cx);
                this.end_git_asks(&root, matches!(result, Some(Ok(_))), cx);
                // A pull may have brought other bookmarks, and the watcher does not look into `.olivin`.
                this.bookmarks.update(cx, |panel, cx| panel.reload(cx));
                this.sync_bookmarks(cx);
                match result {
                    Some(Err(error)) if !cancelled.load(Ordering::Relaxed) => this.report(format!("Git: {error}"), cx),
                    Some(Ok((note, committed))) => {
                        if committed && typed.as_deref() == Some(this.git.message.read(cx).text()) {
                            this.git.message.update(cx, |field, cx| field.set_text(String::new(), cx));
                        }
                        if let Some(note) = note {
                            this.report(note, cx);
                        }
                    }
                    _ => {}
                }
                this.refresh_git(cx);
                this.git_history_changed(cx);
                this.reload_git_tabs(cx);
                cx.notify();
            })
            .ok();
            window
                .update(cx, |_, window, cx| this.update(cx, |this, cx| this.reload_vault_config(window, cx)).ok())
                .ok();
        })
        .detach();
    }

    #[cfg(test)]
    pub(super) fn set_git_busy_for_test(&mut self, busy: bool) {
        self.git.busy = busy;
    }

    fn show_git_snapshot(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.git.snapshot = Some(snapshot);
        if let Some(view) = &self.settings_view {
            view.update(cx, |view, cx| view.update_git(self.git.branch(), self.git.origin(), cx));
        }
        cx.notify();
    }

    pub(super) fn git_status_label(&self) -> Option<String> {
        self.git_enabled().then(|| self.git.status_label()).flatten()
    }

    pub(super) fn git_status_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let label = self.git_status_label()?;
        let colors = theme(cx).clone();
        let branch = self.git.branch().and_then(Result::ok).filter(|_| !self.git.busy);
        let rest = match &branch {
            Some(branch) => label.strip_prefix(branch.as_str()).unwrap_or_default().to_owned(),
            None => label,
        };
        Some(
            named(div(), "status-git")
                .flex_none()
                .flex()
                .cursor_pointer()
                .text_color(colors.text_muted)
                .hover(|style| style.text_color(colors.text))
                .children(branch.map(|branch| {
                    // The branch opens the list of branches; the rest of the entry runs "Commit and sync".
                    named(div(), "status-git-branch").child(branch).on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_branches(window, cx);
                    }))
                }))
                .child(rest)
                .on_click(cx.listener(|this, _, _, cx| this.run_git(Run::Sync, cx))),
        )
    }

    pub(super) fn git_panel(&self, cx: &mut Context<Self>) -> Div {
        div().relative().size_full().child(self.git_content(cx)).child(olivin_ui::scrollbar(
            "git-bar",
            gpui::Axis::Vertical,
            &self.git.scroll,
        ))
    }

    fn git_content(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme(cx).clone();
        let panel = named(div(), "git-panel")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.git.scroll)
            .p_3()
            .text_size(FONT_UI_SMALL);
        let Some(snapshot) = &self.git.snapshot else { return panel.child("Reading Git status…") };
        let status = match &snapshot.status {
            Ok(status) => status,
            Err(GitError::NoRepository) => {
                return panel
                    .child(named(div(), "git-no-repository").child("This vault is no Git repository."))
                    .child(div().mt_2().child(self.git_button("git-init", "Initialize", || Run::Init, cx)));
            }
            Err(GitError::Missing) => return panel.child("Git was not found."),
            Err(error) => return panel.child(error.to_string()),
        };
        let workspace = cx.entity().downgrade();
        let panel = panel
            .child(div().flex_none().child(format!(
                "{} · {} ahead · {} behind",
                branch(status),
                status.ahead,
                status.behind
            )))
            .child(
                named(div(), "git-message")
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .mt_2()
                    .px_2()
                    .rounded(RADIUS_S)
                    .border_1()
                    .border_color(colors.border)
                    .child(self.git.message.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .my_2()
                    .child(self.git_button("git-commit", "Commit", || Run::Commit, cx))
                    .child(self.git_button("git-commit-all", "Commit all", || Run::CommitAll, cx))
                    .child(self.git_button("git-pull", "Pull", || Run::Pull, cx))
                    .child(self.git_button("git-push", "Push", || Run::Push, cx))
                    .child(self.git_button("git-sync", "Commit and sync", || Run::Sync, cx)),
            );
        let unread = Staging::default();
        let files = snapshot.files.as_deref().unwrap_or(&unread);
        let rows = Arc::new(panel_rows(files, &snapshot.submodules));
        let panel = match &snapshot.files {
            Err(error) => panel.child(
                named(div(), "git-list-error")
                    .text_color(colors.error)
                    .child(format!("The changes cannot be listed: {error}")),
            ),
            Ok(files) if files.staged.is_empty() && files.changes.is_empty() => {
                panel.child(named(div(), "git-no-changes").child("No changes."))
            }
            Ok(_) => panel,
        };
        let count = rows.len();
        panel.child(
            div()
                .relative()
                .flex_1()
                .min_h(px(24.))
                .overflow_hidden()
                .child(
                    uniform_list("git-changes", count, move |range: Range<usize>, _, cx| {
                        rows.get(range)
                            .into_iter()
                            .flatten()
                            .map(|row| panel_row(row, &workspace, &colors, cx))
                            .collect()
                    })
                    .track_scroll(self.git.changes_scroll.clone())
                    .h_full(),
                )
                .child(olivin_ui::scrollbar("git-changes-bar", gpui::Axis::Vertical, &self.git.changes_scroll)),
        )
    }

    fn git_button(&self, id: &str, label: &'static str, run: fn() -> Run, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme(cx).clone();
        // A click while a run is busy is answered too: `run_git` says that it was not done.
        named(div(), id)
            .px_2()
            .py_1()
            .rounded(RADIUS_S)
            .bg(colors.control)
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| this.run_git(run(), cx)))
            .when(!self.git.busy, |button| {
                button.cursor_pointer().hover(|button| button.text_color(colors.accent_text))
            })
    }

    /// Asks before a discard; the texts go to file recovery first.
    pub(super) fn ask_discard(
        &mut self,
        paths: Vec<String>,
        staged: bool,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || !self.require_git(cx) {
            return;
        }
        let lost: Vec<&String> = paths.iter().filter(|path| !self.git_can_keep_discard(path, staged)).collect();
        let detail = match (paths.as_slice(), lost.as_slice()) {
            ([one], []) => format!("The changes of {one} are lost; the text goes to file recovery first."),
            ([one], _) => self.lost_for_good(one),
            (many, []) => format!("The changes of {} files are lost; the texts go to file recovery first.", many.len()),
            (many, lost) => format!(
                "The changes of {} files are lost, {} of them for good: {}.",
                many.len(),
                lost.len(),
                self.why_lost(lost)
            ),
        };
        let dialog = cx.new(|cx| GitDialog::new("Discard changes?", vec!["Cancel", "Discard"], cx).detail(detail));
        self.show_git_dialog(dialog, Purpose::Discard { paths, staged }, window, cx);
    }

    /// Whether file recovery takes what stands in this file now: it is on and keeps such a text, or there is no file.
    fn git_can_keep(&self, path: &str) -> bool {
        let file = self.vault_root().join(path);
        !file.exists() || std::fs::read(file).is_ok_and(|bytes| self.recovery_keeps(path, &bytes))
    }

    /// The same question as file recovery asks.
    fn recovery_keeps(&self, path: &str, bytes: &[u8]) -> bool {
        self.session.config().recovery.on
            && std::str::from_utf8(bytes)
                .is_ok_and(|text| VaultPath::new(path).is_some_and(|path| Snapshots::keeps(&path, text)))
    }

    /// The staged text of `path`, when the file does not hold the same.
    fn staged_only(&self, path: &str) -> Option<Vec<u8>> {
        let staged = Git::new(self.vault_root()).show("", path).ok()?;
        (std::fs::read(self.vault_root().join(path)).ok().as_ref() != Some(&staged)).then_some(staged)
    }

    /// The files a discard of `path` overwrites: a staged rename has two names.
    fn discarded_with(&self, path: &str, staged: bool) -> Vec<String> {
        let origin = self.git.files().filter(|_| staged).and_then(|files| files.origin(path));
        std::iter::once(path).chain(origin).map(str::to_owned).collect()
    }

    fn git_can_keep_discard(&self, path: &str, staged: bool) -> bool {
        self.discarded_with(path, staged).iter().all(|path| {
            self.git_can_keep(path)
                && (!staged || self.staged_only(path).is_none_or(|bytes| self.recovery_keeps(path, &bytes)))
        })
    }

    fn why_lost(&self, lost: &[&String]) -> &'static str {
        let text = |path: &&String| std::fs::read_to_string(self.vault_root().join(path)).is_ok();
        if !self.session.config().recovery.on {
            "file recovery is off"
        } else if lost.iter().any(text) {
            "file recovery does not keep files of this kind"
        } else {
            "file recovery keeps only texts"
        }
    }

    fn lost_for_good(&self, path: &String) -> String {
        format!("The changes of {path} are lost for good: {}.", self.why_lost(&[path]))
    }

    /// Does `after`, which overwrites the text of `path`: at once when file recovery has the text, else after a question.
    pub(super) fn protected(
        &mut self,
        path: &str,
        title: &'static str,
        button: &'static str,
        after: After,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if self.git_can_keep(path) {
            if self.protect_for_git(&[path.to_owned()], false, cx) {
                after(self, window, cx);
            }
            return;
        }
        let detail = self.lost_for_good(&path.to_owned());
        let dialog = cx.new(|cx| GitDialog::new(title, vec!["Cancel", button], cx).detail(detail));
        self.show_git_dialog(dialog, Purpose::Lose(after), window, cx);
    }

    /// Keeps in file recovery what a discard of these files overwrites: the file and, for a staged discard, the staged
    /// text. What file recovery does not keep was asked about before. `false` when a text could not be kept.
    pub(super) fn protect_for_git(&mut self, paths: &[String], staged: bool, cx: &mut Context<Self>) -> bool {
        if !self.session.config().recovery.on {
            return true;
        }
        if !self.save_before_leaving(cx) {
            return false;
        }
        for path in paths.iter().flat_map(|path| self.discarded_with(path, staged)).collect::<Vec<_>>() {
            let Some(vault_path) = VaultPath::new(&path) else { continue };
            // The file's text is kept last, as the newest version.
            let staged = staged.then(|| self.staged_only(&path)).flatten();
            let disk = std::fs::read(self.vault_root().join(&path)).ok();
            for bytes in staged.into_iter().chain(disk) {
                if !self.recovery_keeps(&path, &bytes) {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes);
                if let Err(error) = self.recovery.protect_outside_version(&vault_path, &text, cx) {
                    self.report(format!("Git: {path} not discarded: {error}"), cx);
                    return false;
                }
            }
        }
        true
    }

    fn show_git_dialog(
        &mut self,
        dialog: Entity<GitDialog>,
        purpose: Purpose,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.close_git_dialog(window, cx);
        cx.subscribe_in(&dialog, window, |this, source, event: &DialogEvent, window, cx| {
            if this.git.dialog().is_some_and(|dialog| dialog == source) {
                this.git_dialog_event(event, window, cx);
            }
        })
        .detach();
        window.focus(&dialog.read(cx).focus);
        self.git.dialog = Some((dialog, purpose));
        cx.notify();
    }

    /// Closes the dialog; a question of Git that is still open gets no answer.
    pub(super) fn close_git_dialog(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if let Some((_, purpose)) = self.git.dialog.take() {
            if let Purpose::Ask(ask) = purpose {
                ask.answer(None);
            }
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    fn git_dialog_event(&mut self, event: &DialogEvent, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some((_, purpose)) = self.git.dialog.take() else { return };
        let (button, text, remember) = match event {
            DialogEvent::Button { index, text, remember } => (Some(*index), text.trim().to_owned(), *remember),
            DialogEvent::Row { row, button } => {
                self.focus_active(window, cx);
                if let Purpose::Branches(branches) = purpose {
                    self.branch_action(&branches, *row, *button, window, cx);
                }
                return cx.notify();
            }
            DialogEvent::Cancel => (None, String::new(), false),
        };
        self.focus_active(window, cx);
        cx.notify();
        // The last button of each dialog does it; the first is "Cancel".
        let chosen = button.is_some_and(|index| index > 0);
        match purpose {
            Purpose::Ask(ask) => {
                let answer = match event {
                    DialogEvent::Button { text, .. } if chosen => Some(text.clone()),
                    _ => None,
                };
                self.answer_git_ask(ask, answer, remember);
            }
            Purpose::Lose(after) if chosen => after(self, window, cx),
            Purpose::Discard { paths, staged } if chosen => {
                let kept = self.protect_for_git(&paths, staged, cx);
                if kept {
                    self.run_git(if staged { Run::DiscardStaged(paths) } else { Run::Discard(paths) }, cx);
                }
            }
            Purpose::NewBranch if chosen && !text.is_empty() => self.run_git(Run::CreateBranch(text), cx),
            Purpose::RenameBranch(from) if chosen && !text.is_empty() => {
                self.run_git(Run::RenameBranch(from, text), cx)
            }
            Purpose::DeleteBranch(name) if chosen => self.run_git(Run::DeleteBranch(name), cx),
            Purpose::Branches(_) if chosen => self.ask_new_branch(window, cx),
            _ => {}
        }
    }

    /// "Clone a repository" from the palette: the cloned vault opens in a new window.
    pub(super) fn open_clone(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let dialog = cx.new(clone::CloneDialog::new);
        cx.subscribe_in(&dialog, window, |this, _, event: &clone::CloneEvent, window, cx| {
            this.git.clone_dialog = None;
            this.focus_active(window, cx);
            if let clone::CloneEvent::Done(path) = event {
                // The new window looks at every open workspace, this one too: it opens after this update.
                let launch = crate::root::Launch { vault: Some(path.clone()), ..Default::default() };
                cx.defer(move |cx| {
                    crate::root::open_window(launch, cx);
                });
            }
            cx.notify();
        })
        .detach();
        window.focus(&dialog.read(cx).focus);
        self.git.clone_dialog = Some(dialog);
        cx.notify();
    }

    /// Shows the tab as after a failed read of its lists, which a real repository gives no way to cause.
    #[cfg(test)]
    pub(super) fn fail_git_list_for_test(&mut self, cx: &mut Context<Self>) {
        if let Some(snapshot) = &mut self.git.snapshot {
            snapshot.files = Err(GitError::Failed("unreadable".to_owned()));
        }
        cx.notify();
    }

    #[cfg(test)]
    pub(super) fn clone_dialog_for_test(&self) -> Option<Entity<clone::CloneDialog>> {
        self.git.clone_dialog.clone()
    }

    /// The error of the clone dialog, while it is open.
    #[cfg(test)]
    pub(super) fn clone_error_for_test(&self, cx: &App) -> Option<String> {
        self.git.clone_dialog.as_ref().and_then(|dialog| dialog.read(cx).error().map(str::to_owned))
    }

    #[cfg(test)]
    pub(super) fn git_message_for_test(&self) -> &Entity<Editor> {
        &self.git.message
    }
}
