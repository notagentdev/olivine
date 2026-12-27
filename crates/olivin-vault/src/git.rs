//! The `git` program of the system, run in the folder of a vault.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

mod askpass;
mod branch;
mod clone;
mod history;
mod stage;
mod submodule;

#[cfg(test)]
#[path = "git/more_tests.rs"]
mod more_tests;

pub use askpass::{ASKPASS, Ask, AskKind, AskServer, Credential, askpass_client, askpass_env};
pub use branch::Branch;
pub use clone::{CloneProgress, clone};
pub use history::{Blame, BlameCommit, Commit, FileCommit, NOT_COMMITTED};
pub use stage::{Staging, patch};
pub use submodule::{Submodule, SubmoduleState};

/// The line `init` puts in a new `.gitignore`.
const IGNORE: &str = ".olivin/workspace.json\n.olivin/cache/\n";

/// The `git` program, run in the folder of a vault.
pub struct Git {
    root: PathBuf,
    /// Variables every run gets besides the fixed ones: the password helper.
    env: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// No `git` program could be started.
    Missing,
    /// The vault folder is in no repository.
    NoRepository,
    /// `git` ended with an error: its message, trimmed.
    Failed(String),
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("git was not found"),
            Self::NoRepository => f.write_str("the vault folder is in no repository"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for GitError {}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitStatus {
    /// The branch; `None` on a detached head.
    pub branch: Option<String>,
    /// Whether the branch has an upstream branch.
    pub upstream: bool,
    pub ahead: u32,
    pub behind: u32,
    /// Changed files, paths relative to the vault folder, in the order Git prints them.
    pub changes: Vec<GitChange>,
    /// A merge waits for its commit.
    pub merging: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChange {
    pub path: String,
    pub kind: ChangeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Conflict,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Synced {
    pub committed: bool,
    pub pulled: bool,
    pub pushed: bool,
    /// Files left with conflict markers by the pull, relative to the vault folder.
    pub conflicts: Vec<String>,
}

impl Git {
    pub fn new(vault_root: &Path) -> Self {
        Self { root: vault_root.to_path_buf(), env: Vec::new() }
    }

    /// The same folder, with these variables in the environment of every run (`askpass_env`).
    pub fn with_env(mut self, env: Vec<(String, String)>) -> Self {
        self.env = env;
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn status(&self) -> Result<GitStatus, GitError> {
        // One run for both: the vault folder inside its repository, and whether a merge waits.
        let probe = self.checked(&["rev-parse", "--show-prefix", "--git-path", "MERGE_HEAD"])?;
        let mut lines = probe.lines();
        let prefix = lines.next().unwrap_or_default();
        let merging = lines.next().is_some_and(|path| self.root.join(path).exists());

        // Every untracked file on its own row: a folder row is no file a view can open.
        let listing = self.checked(&["status", "--porcelain=v2", "--branch", "--untracked-files=all", "-z"])?;
        let mut status = GitStatus { merging, ..GitStatus::default() };
        let mut entries = listing.split('\0').filter(|entry| !entry.is_empty());
        while let Some(entry) = entries.next() {
            if let Some(header) = entry.strip_prefix("# ") {
                header_line(&mut status, header);
                continue;
            }
            // The field counts are those of the "Porcelain Format Version 2" of `git status`: the
            // path comes last and may hold spaces.
            let (kind, fields) = match entry.chars().next() {
                Some('1') => (kind_of(second(entry)), 9),
                Some('2') => (ChangeKind::Renamed, 10),
                Some('u') => (ChangeKind::Conflict, 11),
                Some('?') => (ChangeKind::Added, 2),
                _ => continue,
            };
            if fields == 10 {
                // A rename prints the original path as the next entry.
                entries.next();
            }
            if let Some(path) = path_of(entry, fields).and_then(|path| under(prefix, path)) {
                status.changes.push(GitChange { path: path.to_string(), kind });
            }
        }
        Ok(status)
    }

    pub fn init(&self) -> Result<(), GitError> {
        self.checked(&["init"])?;
        let ignore = self.root.join(".gitignore");
        if !ignore.exists() {
            std::fs::write(&ignore, IGNORE).map_err(|error| GitError::Failed(error.to_string()))?;
        }
        Ok(())
    }

    /// The address of the remote `origin`, or `None`.
    pub fn remote(&self) -> Result<Option<String>, GitError> {
        let output = self.run(&["remote", "get-url", "origin"])?;
        if output.status.success() {
            return Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_string()));
        }
        match error(&output) {
            GitError::NoRepository => Err(GitError::NoRepository),
            _ => Ok(None),
        }
    }

    /// Adds `origin` or changes its address; an empty address removes it.
    pub fn set_remote(&self, url: &str) -> Result<(), GitError> {
        let url = url.trim();
        let args: &[&str] = match (url.is_empty(), self.remote()?.is_some()) {
            (true, true) => &["remote", "remove", "origin"],
            (false, true) => &["remote", "set-url", "origin", url],
            (false, false) => &["remote", "add", "origin", url],
            (true, false) => return Ok(()),
        };
        self.checked(args).map(|_| ())
    }

    /// Stages every change of the vault folder and commits it; `false` when there was nothing to commit.
    pub fn commit_all(&self, message: &str) -> Result<bool, GitError> {
        // A merge the user has resolved only when no conflict file holds the markers any more.
        let status = self.status()?;
        if status.merging {
            let unmerged = status.changes.iter().filter(|change| change.kind == ChangeKind::Conflict);
            let mut files: Vec<String> = unmerged.map(|change| change.path.clone()).collect();
            files.extend(self.resolved()?);
            refuse_markers(&files, |path| std::fs::read(self.root.join(path)).unwrap_or_default())?;
        }
        self.checked(&["add", "-A", "--", "."])?;
        let staged = self.run(&["diff", "--cached", "--quiet"])?;
        match staged.status.code() {
            Some(0) if !status.merging => return Ok(false),
            // Even an unchanged tree needs a commit to finish a merge.
            Some(0 | 1) => {}
            _ => return Err(error(&staged)),
        }
        self.checked(&["commit", "-m", message]).map(|_| true)
    }

    /// The files of the vault folder that had a conflict in this merge and are staged now.
    fn resolved(&self) -> Result<Vec<String>, GitError> {
        let listing = self.checked(&["ls-files", "-z", "--resolve-undo"])?;
        let mut files: Vec<String> =
            listing.split('\0').filter_map(|entry| entry.split_once('\t')).map(|(_, path)| path.to_owned()).collect();
        files.dedup();
        Ok(files)
    }

    /// Pulls with a merge; the files with conflicts.
    pub fn pull(&self) -> Result<Vec<String>, GitError> {
        if self.remote()?.is_none() {
            return Ok(Vec::new());
        }
        let status = self.status()?;
        let args = match (&status.branch, status.upstream) {
            (Some(branch), false) => {
                // A branch `origin` has not got yet has nothing to pull.
                if !self.branch_on_origin(branch)? {
                    return Ok(Vec::new());
                }
                vec!["pull", "--no-rebase", "--no-edit", "origin", branch.as_str()]
            }
            _ => vec!["pull", "--no-rebase", "--no-edit"],
        };
        let output = self.run(&args)?;
        if output.status.success() {
            return Ok(Vec::new());
        }
        let conflicts: Vec<String> = self
            .status()?
            .changes
            .into_iter()
            .filter(|change| change.kind == ChangeKind::Conflict)
            .map(|change| change.path)
            .collect();
        if !conflicts.is_empty() {
            return Ok(conflicts);
        }
        Err(error(&output))
    }

    pub fn push(&self) -> Result<(), GitError> {
        if self.remote()?.is_none() {
            return Ok(());
        }
        let args = if self.status()?.upstream { vec!["push"] } else { vec!["push", "-u", "origin", "HEAD"] };
        self.checked(&args).map(|_| ())
    }

    /// Commit all, then pull, then push.
    pub fn sync(&self, message: &str) -> Result<Synced, GitError> {
        let committed = self.commit_all(message)?;
        if self.remote()?.is_none() {
            return Ok(Synced { committed, ..Synced::default() });
        }
        let conflicts = self.pull()?;
        let pushed = if conflicts.is_empty() {
            self.push()?;
            true
        } else {
            false
        };
        Ok(Synced { committed, pulled: true, pushed, conflicts })
    }

    /// Whether `origin` holds a branch named `branch`. The exit code is read, not the message:
    /// `git ls-remote --exit-code` ends with 2 for no matching reference, whatever the locale.
    fn branch_on_origin(&self, branch: &str) -> Result<bool, GitError> {
        let output = self.run(&["ls-remote", "--exit-code", "--heads", "origin", branch])?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(2) => Ok(false),
            _ => Err(error(&output)),
        }
    }

    /// `git -C <folder> <args>` with the environment of every run; paths are taken as they are, never as patterns.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("git");
        command
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .env("LC_ALL", "C")
            .env("LANGUAGE", "C")
            .envs(self.env.iter().map(|(key, value)| (key, value)));
        command
    }

    fn run(&self, args: &[&str]) -> Result<Output, GitError> {
        self.command(args).output().map_err(|_| GitError::Missing)
    }

    /// A run that reads `input` on its standard input: a patch, a credential.
    fn run_input(&self, args: &[&str], input: &[u8]) -> Result<Output, GitError> {
        let mut child = self.command(args).stdin(Stdio::piped()).spawn().map_err(|_| GitError::Missing)?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input).map_err(|error| GitError::Failed(error.to_string()))?;
        }
        child.wait_with_output().map_err(|error| GitError::Failed(error.to_string()))
    }

    fn checked(&self, args: &[&str]) -> Result<String, GitError> {
        self.checked_bytes(args).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    fn checked_bytes(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        let output = self.run(args)?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        Err(error(&output))
    }

    /// Whether the branch has a first commit.
    fn has_head(&self) -> Result<bool, GitError> {
        let output = self.run(&["rev-parse", "--verify", "-q", "HEAD"])?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(error(&output)),
        }
    }
}

/// The failure of a run: `NoRepository` when `git` says the folder is in no work tree.
fn error(output: &Output) -> GitError {
    let text = message(output);
    if text.contains("not a git repository") || text.contains("work tree") {
        GitError::NoRepository
    } else {
        GitError::Failed(text)
    }
}

/// What `git` printed on its error stream, trimmed; its status when it printed nothing.
fn message(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr);
    let text = text.trim();
    if text.is_empty() { format!("git ended with {}", output.status) } else { text.to_string() }
}

/// A `# key value` line of `git status --branch`.
fn header_line(status: &mut GitStatus, header: &str) {
    let (key, value) = header.split_once(' ').unwrap_or((header, ""));
    match key {
        "branch.head" => status.branch = (value != "(detached)").then(|| value.to_string()),
        "branch.upstream" => status.upstream = true,
        "branch.ab" => {
            let mut counts = value.split(' ');
            let count = |count: Option<&str>| count.and_then(|count| count.get(1..)).and_then(|n| n.parse().ok());
            status.ahead = count(counts.next()).unwrap_or_default();
            status.behind = count(counts.next()).unwrap_or_default();
        }
        _ => {}
    }
}

/// The first field after the entry's letter: the `XY` code of a `1` entry.
fn second(entry: &str) -> Option<&str> {
    entry.split(' ').nth(1)
}

/// The last of `fields` fields: the path, spaces and all.
fn path_of(entry: &str, fields: usize) -> Option<&str> {
    entry.splitn(fields, ' ').last()
}

/// The `XY` code of a `1` entry as one kind.
fn kind_of(xy: Option<&str>) -> ChangeKind {
    let mut codes = xy.unwrap_or_default().chars();
    let (index, work_tree) = (codes.next(), codes.next());
    if index == Some('D') || work_tree == Some('D') {
        ChangeKind::Deleted
    } else if index == Some('A') || work_tree == Some('A') {
        ChangeKind::Added
    } else {
        ChangeKind::Modified
    }
}

/// Refuses when one of these files, as `read` gives it, still holds the marker lines of the merge.
fn refuse_markers(files: &[String], read: impl Fn(&str) -> Vec<u8>) -> Result<(), GitError> {
    match files.iter().find(|path| marked(&String::from_utf8_lossy(&read(path)))) {
        Some(path) => Err(GitError::Failed(format!("Conflict markers left in {path}"))),
        None => Ok(()),
    }
}

/// Whether a file still holds the marker lines of a merge that waits for its resolution.
fn marked(text: &str) -> bool {
    text.lines().any(|line| line.starts_with("<<<<<<< ") || line.starts_with(">>>>>>> "))
}

/// The path below the vault folder, or `None` for a change outside it.
fn under<'a>(prefix: &str, path: &'a str) -> Option<&'a str> {
    path.strip_prefix(prefix).filter(|rest| !rest.is_empty())
}
