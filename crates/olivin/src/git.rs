//! Git commands and views for an open vault. The vault runner owns the Git protocol.

use std::ops::Range;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use gpui::{Context, Div, Stateful, Task, WeakEntity, div, prelude::*, px, uniform_list};
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_SMALL, RADIUS_S, Theme, theme};
use olivin_vault::{ChangeKind, Git, GitChange, GitError, GitStatus, GitSync, fill, now};

use super::Workspace;
use crate::named;

struct Snapshot {
    status: Result<Arc<GitStatus>, GitError>,
    origin: String,
}

impl Snapshot {
    fn read(git: &Git, cancelled: &AtomicBool) -> Self {
        let status = git.status();
        let origin = if status.is_ok() && !cancelled.load(Ordering::Relaxed) {
            git.remote().ok().flatten().unwrap_or_default()
        } else {
            String::new()
        };
        Self { status: status.map(Arc::new), origin }
    }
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
}

impl State {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            scroll: gpui::ScrollHandle::new(),
            changes_scroll: gpui::UniformListScrollHandle::new(),
            snapshot: None,
            busy: false,
            probe: None,
            refresh: false,
            timer: None,
            last_run: now,
            cancelled: Arc::default(),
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
}

pub(super) enum Run {
    Init,
    Sync,
    Commit,
    Pull,
    Push,
    Remote(String),
}

impl Run {
    fn execute(self, git: &Git, message: &str) -> Result<(), GitError> {
        match self {
            Self::Init => git.init(),
            Self::Sync => git.sync(message).map(|_| ()),
            Self::Commit => git.commit_all(message).map(|_| ()),
            Self::Pull => git.pull().map(|_| ()),
            Self::Push => git.push(),
            Self::Remote(url) => git.set_remote(&url),
        }
    }
}

fn branch(status: &GitStatus) -> &str {
    status.branch.as_deref().unwrap_or("Detached HEAD")
}

fn git_change_row(change: &GitChange, workspace: &WeakEntity<Workspace>, colors: &Theme) -> Stateful<Div> {
    let kind = match change.kind {
        ChangeKind::Added => "A",
        ChangeKind::Modified => "M",
        ChangeKind::Deleted => "D",
        ChangeKind::Renamed => "R",
        ChangeKind::Conflict => "C",
    };
    let color = if change.kind == ChangeKind::Conflict { colors.accent } else { colors.text_muted };
    named(div(), format!("git-change-{}", change.path))
        .flex()
        .items_center()
        .h(px(24.))
        .gap_2()
        .px_1()
        .rounded(RADIUS_S)
        .child(
            named(div(), format!("git-kind-{kind}-{}", change.path))
                .w(px(12.))
                .flex_shrink_0()
                .text_color(color)
                .child(kind),
        )
        .child(div().truncate().child(change.path.clone()))
        .when_some(VaultPath::new(&change.path), |row, path| {
            let workspace = workspace.clone();
            let hover = colors.control;
            row.cursor_pointer().hover(move |row| row.bg(hover)).on_click(move |_, window, cx| {
                workspace.update(cx, |ws, cx| ws.open_path(&path, window, cx)).ok();
            })
        })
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
            this.update(cx, |this, cx| this.run_git(Run::Sync, cx)).ok();
        }));
    }

    pub(super) fn refresh_git(&mut self, cx: &mut Context<Self>) {
        if !self.git_enabled() {
            return;
        }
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
        let config = self.session.config();
        let template =
            if config.git.message.is_empty() { GitSync::default().message } else { config.git.message.clone() };
        let message = fill(&template, "", &now(), &config.templates);
        let git = Git::new(self.vault_root());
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
            let result = cx
                .background_executor()
                .spawn(async move { (!gate.load(Ordering::Relaxed)).then(|| run.execute(&git, &message)) })
                .await;
            this.update(cx, |this, cx| {
                this.git.busy = false;
                this.git.last_run = cx.background_executor().now();
                this.schedule_git(cx);
                // A pull may have brought other bookmarks, and the watcher does not look into `.olivin`.
                this.bookmarks.update(cx, |panel, cx| panel.reload(cx));
                this.sync_bookmarks(cx);
                if let Some(Err(error)) = result
                    && !cancelled.load(Ordering::Relaxed)
                {
                    this.report(format!("Git: {error}"), cx);
                }
                this.refresh_git(cx);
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
        Some(
            named(div(), "status-git")
                .flex_none()
                .cursor_pointer()
                .text_color(colors.text_muted)
                .hover(|style| style.text_color(colors.text))
                .child(label)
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
        let count = status.changes.len();
        let panel = panel
            .child(div().flex_none().child(format!(
                "{} · {} ahead · {} behind",
                branch(status),
                status.ahead,
                status.behind
            )))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .my_2()
                    .child(self.git_button("git-commit", "Commit", || Run::Commit, cx))
                    .child(self.git_button("git-pull", "Pull", || Run::Pull, cx))
                    .child(self.git_button("git-push", "Push", || Run::Push, cx))
                    .child(self.git_button("git-sync", "Commit and sync", || Run::Sync, cx)),
            );
        if count == 0 {
            return panel.child(named(div(), "git-no-changes").child("No changes."));
        }
        let status = status.clone();
        panel.child(
            div()
                .relative()
                .flex_1()
                .min_h(px(24.))
                .overflow_hidden()
                .child(
                    uniform_list("git-changes", count, move |range: Range<usize>, _, _| {
                        status
                            .changes
                            .get(range)
                            .into_iter()
                            .flatten()
                            .map(|change| git_change_row(change, &workspace, &colors))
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
        named(div(), id).px_2().py_1().rounded(RADIUS_S).bg(colors.control).child(label).when(
            !self.git.busy,
            |button| {
                button
                    .cursor_pointer()
                    .hover(|button| button.text_color(colors.accent_text))
                    .on_click(cx.listener(move |this, _, _, cx| this.run_git(run(), cx)))
            },
        )
    }
}
