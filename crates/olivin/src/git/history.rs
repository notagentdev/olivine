//! "Git history", a tab of the right panel: the commits of every branch read in pages while it scrolls, a commit open
//! to its files, a file to its difference; or the commits of one note through its renames.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    App, Context, Div, Stateful, Task, UniformListScrollHandle, WeakEntity, Window, div, prelude::*, px, relative,
    uniform_list,
};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_S, Theme, icon_button, theme};
use olivin_vault::{Commit, Git, GitChange, format, moment_at};

use super::super::{PanelKind, Target};
use super::tab::GitTarget;
use super::{Workspace, kind_letter};
use crate::named;

/// Commits read at a time.
const PAGE: usize = 100;
/// Rows before the end at which the next page is read.
const AHEAD: usize = 20;

/// The path a file had in a commit, and the one before when the commit renamed it.
type Names = (String, Option<String>);

/// The files of a commit, each with the name it had before.
type Files = Vec<(GitChange, Option<String>)>;

#[derive(Default)]
pub(in super::super) struct History {
    /// The commits read so far; with the file's names in each when the history is that of one file.
    commits: Vec<(Commit, Option<Names>)>,
    file: Option<String>,
    done: bool,
    loading: Option<Task<()>>,
    /// The commit open to its files.
    open: Option<(Commit, Files)>,
    error: Option<String>,
    scroll: UniformListScrollHandle,
}

#[derive(Clone)]
enum Row {
    Commit(Commit, Option<Names>),
    File(Commit, GitChange, Option<String>),
}

impl History {
    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let open = self.open.as_ref();
        let files = |commit: &Commit, rows: &mut Vec<Row>| {
            if let Some((opened, files)) = open.filter(|(opened, _)| opened.hash == commit.hash) {
                rows.extend(files.iter().map(|(change, from)| Row::File(opened.clone(), change.clone(), from.clone())));
            }
        };
        // A commit opened from elsewhere that the pages read so far do not hold stands first.
        if let Some((commit, _)) =
            open.filter(|(commit, _)| !self.commits.iter().any(|(read, _)| read.hash == commit.hash))
        {
            rows.push(Row::Commit(commit.clone(), None));
            files(commit, &mut rows);
        }
        for (commit, path) in &self.commits {
            rows.push(Row::Commit(commit.clone(), path.clone()));
            files(commit, &mut rows);
        }
        rows
    }
}

fn when(time: i64) -> String {
    format(&moment_at(u64::try_from(time).unwrap_or_default()), "YYYY-MM-DD HH:mm")
}

fn row(row: &Row, workspace: &WeakEntity<Workspace>, colors: &Theme) -> Stateful<Div> {
    let hover = colors.surface_hover;
    let workspace = workspace.clone();
    match row {
        Row::Commit(commit, path) => {
            let (clicked, path) = (commit.clone(), path.clone());
            named(div(), format!("git-commit-{}", commit.hash))
                .w_full()
                .flex()
                .flex_col()
                .justify_center()
                .h(px(40.))
                .px_1()
                .rounded(RADIUS_S)
                .cursor_pointer()
                .hover(move |row| row.bg(hover))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().truncate().child(commit.subject.clone()))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .max_w(relative(0.6))
                                .gap_1()
                                .text_size(FONT_UI_SMALLER)
                                .text_color(colors.text_faint)
                                .children(commit.refs.iter().map(|name| {
                                    named(div(), format!("git-ref-{name}"))
                                        .min_w_0()
                                        .truncate()
                                        .px_1()
                                        .rounded(RADIUS_S)
                                        .bg(colors.control)
                                        .child(name.clone())
                                        .tooltip(olivin_ui::tooltip(name.clone()))
                                })),
                        ),
                )
                .child(div().truncate().text_size(FONT_UI_SMALLER).text_color(colors.text_faint).child(format!(
                    "{} · {}",
                    commit.author,
                    when(commit.time)
                )))
                .on_click(move |_, window, cx| {
                    workspace.update(cx, |ws, cx| ws.commit_clicked(&clicked, path.clone(), window, cx)).ok();
                })
        }
        Row::File(commit, change, from) => {
            let target = GitTarget::Commit {
                hash: commit.hash.clone(),
                parent: commit.parents.first().cloned(),
                path: change.path.clone(),
                from: from.clone(),
            };
            named(div(), format!("git-commit-file-{}-{}", commit.hash, change.path))
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .h(px(24.))
                .pl_4()
                .rounded(RADIUS_S)
                .cursor_pointer()
                .hover(move |row| row.bg(hover))
                .child(div().w(px(12.)).text_color(colors.text_muted).child(kind_letter(change.kind)))
                .child(div().truncate().child(change.path.clone()))
                .on_click(move |_, window, cx| {
                    workspace.update(cx, |ws, cx| ws.open_git_target(target.clone(), window, cx)).ok();
                })
        }
    }
}

impl Workspace {
    /// Shows the history of every branch.
    pub(in super::super) fn show_git_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_git_history(None);
        self.show_history_panel(window, cx);
    }

    /// Shows the commits of the active note.
    pub(in super::super) fn show_git_file_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active_path_string() else { return self.report("Git: no file is open", cx) };
        self.reset_git_history(Some(path));
        self.show_history_panel(window, cx);
    }

    /// Shows one commit open to its files.
    pub(super) fn show_git_commit(&mut self, hash: &str, window: &mut Window, cx: &mut Context<Self>) {
        let git = Git::new(self.vault_root());
        let hash = hash.to_owned();
        self.show_history_panel(window, cx);
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(
                    async move { git.find_commit(&hash).and_then(|commit| Ok((git.commit_files(&commit)?, commit))) },
                )
                .await;
            this.update(cx, |this, cx| match found {
                Ok((files, commit)) => {
                    this.git.history.open = Some((commit, files));
                    this.git.history.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                    cx.notify();
                }
                Err(error) => this.report(format!("Git: {error}"), cx),
            })
            .ok();
        })
        .detach();
    }

    fn show_history_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.require_git(cx) {
            return;
        }
        self.show_panel(PanelKind::GitHistory, window, cx);
        self.load_git_history(cx);
    }

    fn reset_git_history(&mut self, file: Option<String>) {
        let history = &mut self.git.history;
        history.commits.clear();
        history.file = file;
        history.done = false;
        history.loading = None;
        history.open = None;
        history.error = None;
    }

    /// A run changed the commits: the history is read again from its start.
    pub(super) fn git_history_changed(&mut self, cx: &mut Context<Self>) {
        let file = self.git.history.file.take();
        self.reset_git_history(file);
        if self.panel_shown(PanelKind::GitHistory) {
            self.load_git_history(cx);
        }
    }

    /// Reads the next page, unless one is being read or there is none.
    pub(in super::super) fn load_git_history(&mut self, cx: &mut Context<Self>) {
        let history = &self.git.history;
        if history.loading.is_some() || history.done || !self.git_enabled() {
            return;
        }
        let (git, skip, file) = (Git::new(self.vault_root()), history.commits.len(), history.file.clone());
        self.git.history.loading = Some(cx.spawn(async move |this, cx| {
            let same = file.clone();
            let page = cx
                .background_executor()
                .spawn(async move {
                    match &file {
                        Some(path) => git.file_log(path, skip, PAGE).map(|commits| {
                            commits
                                .into_iter()
                                .map(|file| (file.commit, Some((file.path, file.from))))
                                .collect::<Vec<_>>()
                        }),
                        None => git
                            .log(skip, PAGE)
                            .map(|commits| commits.into_iter().map(|commit| (commit, None)).collect()),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                let history = &mut this.git.history;
                if history.file != same || history.commits.len() != skip {
                    return;
                }
                history.loading = None;
                match page {
                    Ok(page) => {
                        history.done = page.len() < PAGE;
                        history.commits.extend(page);
                    }
                    Err(error) => {
                        history.done = true;
                        history.error = Some(error.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn commit_clicked(&mut self, commit: &Commit, names: Option<Names>, window: &mut Window, cx: &mut Context<Self>) {
        // In the history of one file a commit opens the difference of that file.
        if let Some((path, from)) = names {
            let target =
                GitTarget::Commit { hash: commit.hash.clone(), parent: commit.parents.first().cloned(), path, from };
            return self.open_git_target(target, window, cx);
        }
        if self.git.history.open.as_ref().is_some_and(|(open, _)| open.hash == commit.hash) {
            self.git.history.open = None;
            return cx.notify();
        }
        let (git, commit) = (Git::new(self.vault_root()), commit.clone());
        cx.spawn(async move |this, cx| {
            let wanted = commit.clone();
            let files = cx.background_executor().spawn(async move { git.commit_files(&wanted) }).await;
            this.update(cx, |this, cx| match files {
                Ok(files) => {
                    this.git.history.open = Some((commit, files));
                    cx.notify();
                }
                Err(error) => this.report(format!("Git: {error}"), cx),
            })
            .ok();
        })
        .detach();
    }

    pub(in super::super) fn git_history_panel(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme(cx).clone();
        let history = &self.git.history;
        let workspace = cx.entity().downgrade();
        let rows = Arc::new(history.rows());
        let count = rows.len();
        let done = history.done;
        let more = workspace.clone();
        let header = history.file.clone().map(|file| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .p_1()
                .child(named(div().flex_1().truncate(), "git-history-file").child(format!("History of {file}")))
                .child(
                    icon_button("git-history-all", IconName::Close, cx)
                        .debug_selector(|| "git-history-all".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_git_history(window, cx);
                        })),
                )
        });
        let empty = match (&history.error, count, history.loading.is_some()) {
            (Some(error), _, _) => Some(error.clone()),
            (None, 0, false) => Some("No commits.".to_owned()),
            (None, 0, true) => Some("Reading the history…".to_owned()),
            _ => None,
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(FONT_UI_SMALL)
            .children(header)
            .children(empty.map(|text| named(div().p_3(), "git-history-empty").child(text)))
            .child(
                named(div().relative().flex_1().px_2(), "git-history")
                    .child(
                        uniform_list("git-history-rows", count, move |range: Range<usize>, _, cx: &mut App| {
                            if !done && range.end + AHEAD >= count {
                                let more = more.clone();
                                cx.defer(move |cx| {
                                    more.update(cx, |ws, cx| ws.load_git_history(cx)).ok();
                                });
                            }
                            rows.get(range).into_iter().flatten().map(|item| row(item, &workspace, &colors)).collect()
                        })
                        .track_scroll(history.scroll.clone())
                        .size_full(),
                    )
                    .child(olivin_ui::scrollbar("git-history-bar", gpui::Axis::Vertical, &history.scroll)),
            )
    }

    /// The path of the active file, relative to the vault folder.
    pub(super) fn active_path_string(&self) -> Option<String> {
        let tab = self.tabs.get(self.active?)?;
        match &tab.target {
            Target::Git(target) => Some(target.path().to_owned()),
            target => target.path().map(|path| path.as_str().to_owned()),
        }
    }

    #[cfg(test)]
    pub(in super::super) fn git_history_for_test(&self) -> (usize, bool, Option<String>) {
        let history = &self.git.history;
        (history.commits.len(), history.done, history.open.as_ref().map(|(commit, _)| commit.hash.clone()))
    }
}
