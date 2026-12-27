//! The commands of the rest of Git, in the file of their feature as `pdf_tab.rs` keeps its own.

use gpui::{Context, Div, prelude::*};

use super::super::Workspace;
use super::Run;
use crate::commands::Command;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Operation {
    Amend,
    OpenDiff,
    History,
    FileHistory,
    LineAuthorship,
    Branches,
    NewBranch,
    Clone,
    SubmoduleInit,
    SubmoduleUpdate,
}

#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = olivin, no_json)]
struct GitCommand(Operation);

macro_rules! git_command {
    ($id:literal, $title:literal, $op:ident) => {
        Command { id: concat!("git:", $id), title: $title, key: None, action: || Box::new(GitCommand(Operation::$op)) }
    };
}

pub(crate) static COMMANDS: &[Command] = &[
    git_command!("amend", "Git: Amend last commit", Amend),
    git_command!("open-diff", "Git: Open diff", OpenDiff),
    git_command!("history", "Git history", History),
    git_command!("file-history", "Git: Show file history", FileHistory),
    git_command!("toggle-line-authorship", "Git: Toggle line authorship", LineAuthorship),
    git_command!("branches", "Git: Branches", Branches),
    git_command!("new-branch", "Git: Create new branch", NewBranch),
    git_command!("clone", "Clone a repository", Clone),
    git_command!("submodules-init", "Git: Initialize submodules", SubmoduleInit),
    git_command!("submodules-update", "Git: Update submodules", SubmoduleUpdate),
];

impl Workspace {
    pub(in super::super) fn git_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, action: &GitCommand, window, cx| match action.0 {
            Operation::Amend => this.run_git(Run::Amend, cx),
            Operation::OpenDiff => this.open_git_diff(window, cx),
            Operation::History => this.show_git_history(window, cx),
            Operation::FileHistory => this.show_git_file_history(window, cx),
            Operation::LineAuthorship => this.toggle_line_authorship(cx),
            Operation::Branches => this.open_branches(window, cx),
            Operation::NewBranch => {
                if this.require_git(cx) {
                    this.ask_new_branch(window, cx);
                }
            }
            Operation::Clone => this.open_clone(window, cx),
            Operation::SubmoduleInit => this.run_git(Run::SubmoduleInit, cx),
            Operation::SubmoduleUpdate => this.run_git(Run::SubmoduleUpdate, cx),
        }))
    }
}
