//! Line authorship: the column at the left of a note with the author and the date of each line, coloured by age.

use gpui::{Context, Entity, Task, Window};
use olivin_editor::{Editor, LineNote};
use olivin_vault::{Blame, Git, NOT_COMMITTED, format, moment_at};

use super::super::{Tab, TabKind};
use super::Workspace;

#[derive(Default)]
pub(in super::super) struct Authorship {
    on: bool,
    task: Option<Task<()>>,
    /// The editor that shows the column, and the blame of its text.
    shown: Option<(Entity<Editor>, Blame)>,
}

fn date(time: i64, pattern: &str) -> String {
    format(&moment_at(u64::try_from(time).unwrap_or_default()), pattern)
}

/// The notes of the column: one per run of lines of the same commit.
pub(super) fn notes(blame: &Blame) -> Vec<LineNote> {
    let committed = || blame.commits.iter().filter(|commit| commit.hash != NOT_COMMITTED).map(|commit| commit.time);
    let (oldest, newest) = (committed().min().unwrap_or_default(), committed().max().unwrap_or_default());
    let mut out: Vec<LineNote> = Vec::new();
    let mut previous = None;
    for (line, index) in blame.lines.iter().enumerate() {
        if previous == Some(*index) {
            if let Some(last) = out.last_mut() {
                last.lines.end = line + 1;
            }
            continue;
        }
        previous = Some(*index);
        let Some(commit) = blame.commits.get(*index) else { continue };
        let (label, detail, fresh) = if commit.hash == NOT_COMMITTED {
            ("Not committed yet".to_owned(), "Not committed yet".to_owned(), 1.)
        } else {
            let short = commit.hash.get(..8).unwrap_or(&commit.hash);
            let fresh = if newest > oldest { (commit.time - oldest) as f32 / (newest - oldest) as f32 } else { 1. };
            (
                format!("{} · {}", commit.author, date(commit.time, "YYYY-MM-DD")),
                format!("{short} · {} · {}\n{}", commit.author, date(commit.time, "YYYY-MM-DD HH:mm"), commit.summary),
                fresh,
            )
        };
        out.push(LineNote { lines: line..line + 1, label, detail, fresh });
    }
    out
}

impl Workspace {
    pub(super) fn toggle_line_authorship(&mut self, cx: &mut Context<Self>) {
        if !self.require_git(cx) {
            return;
        }
        if self.git.authorship.on {
            self.stop_authorship(cx);
        } else {
            self.git.authorship.on = true;
            self.refresh_authorship(cx);
        }
    }

    pub(in super::super) fn stop_authorship(&mut self, cx: &mut Context<Self>) {
        self.git.authorship.on = false;
        self.git.authorship.task = None;
        if let Some((editor, _)) = self.git.authorship.shown.take() {
            editor.update(cx, |editor, cx| editor.set_line_notes(Vec::new(), cx));
        }
    }

    /// Reads who wrote the lines of the active note again, as the editor holds its text.
    pub(in super::super) fn refresh_authorship(&mut self, cx: &mut Context<Self>) {
        if !self.git.authorship.on || !self.git_enabled() {
            return;
        }
        let Some(Tab { kind: TabKind::Note(editor), target, .. }) = self.active.and_then(|index| self.tabs.get(index))
        else {
            return;
        };
        let Some(path) = target.path().map(|path| path.as_str().to_owned()) else { return };
        if let Some((shown, _)) = self.git.authorship.shown.take().filter(|(shown, _)| shown != editor) {
            shown.update(cx, |shown, cx| shown.set_line_notes(Vec::new(), cx));
        }
        let (editor, text) = (editor.clone(), editor.read(cx).text().to_owned());
        let git = Git::new(self.vault_root());
        self.git.authorship.task = Some(cx.spawn(async move |this, cx| {
            let blame = cx.background_executor().spawn(async move { git.blame(&path, &text) }).await;
            this.update(cx, |this, cx| match blame {
                Ok(blame) if this.git.authorship.on => {
                    editor.update(cx, |editor, cx| editor.set_line_notes(notes(&blame), cx));
                    this.git.authorship.shown = Some((editor, blame));
                }
                Ok(_) => {}
                Err(error) => this.report(format!("Git: {error}"), cx),
            })
            .ok();
        }));
    }

    /// A click on the column: the commit of the line opens in the history.
    pub(in super::super) fn line_note_clicked(
        &mut self,
        view: &Entity<Editor>,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((editor, blame)) = &self.git.authorship.shown else { return };
        if editor != view {
            return;
        }
        match blame.line(line) {
            Some(commit) if commit.hash != NOT_COMMITTED => {
                let hash = commit.hash.clone();
                self.show_git_commit(&hash, window, cx);
            }
            _ => self.report("Not committed yet", cx),
        }
    }

    #[cfg(test)]
    pub(in super::super) fn authorship_on_for_test(&self) -> bool {
        self.git.authorship.on
    }
}
