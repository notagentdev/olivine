//! The list of branches: create, switch, rename, delete, merge and publish. The branch in the status bar opens it.

use gpui::{AppContext, Context, Window};
use olivin_vault::{Branch, Git};

use super::dialog::{GitDialog, Row};
use super::{Purpose, Run, Workspace};

/// The buttons of a branch in the list.
fn buttons(branch: &Branch) -> Vec<&'static str> {
    let mut buttons = Vec::new();
    if !branch.current {
        buttons.extend(["Switch", "Merge"]);
    }
    if !branch.remote {
        buttons.push("Rename");
        if !branch.current {
            buttons.push("Delete");
        }
        if branch.upstream.is_none() {
            buttons.push("Publish");
        }
    }
    buttons
}

impl Workspace {
    pub(in super::super) fn open_branches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.require_git(cx) {
            return;
        }
        let git = Git::new(self.vault_root());
        cx.spawn_in(window, async move |this, cx| {
            let branches = cx.background_executor().spawn(async move { git.branches() }).await;
            this.update_in(cx, |this, window, cx| match branches {
                Ok(branches) => this.show_branches(branches, window, cx),
                Err(error) => this.report(format!("Git: {error}"), cx),
            })
            .ok();
        })
        .detach();
    }

    fn show_branches(&mut self, branches: Vec<Branch>, window: &mut Window, cx: &mut Context<Self>) {
        let rows = branches
            .iter()
            .map(|branch| Row {
                label: if branch.current { format!("{} (current)", branch.name) } else { branch.name.clone() },
                detail: branch.upstream.as_ref().map(|upstream| format!("follows {upstream}")).unwrap_or_default(),
                buttons: buttons(branch),
            })
            .collect();
        let dialog = cx.new(|cx| GitDialog::new("Branches", vec!["Close", "New branch"], cx).rows(rows));
        self.show_git_dialog(dialog, Purpose::Branches(branches), window, cx);
    }

    pub(super) fn ask_new_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog =
            cx.new(|cx| GitDialog::new("New branch", vec!["Cancel", "Create"], cx).field(String::new(), false, cx));
        self.show_git_dialog(dialog, Purpose::NewBranch, window, cx);
    }

    pub(super) fn branch_action(
        &mut self,
        branches: &[Branch],
        row: usize,
        button: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(branch) = branches.get(row) else { return };
        let name = branch.name.clone();
        match buttons(branch).get(button).copied() {
            Some("Switch") => self.run_git(Run::Switch(branch.clone()), cx),
            Some("Merge") => self.run_git(Run::Merge(name), cx),
            Some("Publish") => self.run_git(Run::Publish(name), cx),
            Some("Rename") => {
                let dialog = cx.new(|cx| {
                    GitDialog::new(format!("Rename {name}"), vec!["Cancel", "Rename"], cx).field(
                        name.clone(),
                        false,
                        cx,
                    )
                });
                self.show_git_dialog(dialog, Purpose::RenameBranch(name), window, cx);
            }
            Some("Delete") => {
                let dialog = cx.new(|cx| {
                    GitDialog::new(format!("Delete {name}?"), vec!["Cancel", "Delete"], cx)
                        .detail("Git keeps a branch whose commits are not merged.")
                });
                self.show_git_dialog(dialog, Purpose::DeleteBranch(name), window, cx);
            }
            _ => {}
        }
    }
}
