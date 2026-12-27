//! The index and the working tree apart: stage, unstage, discard, hunks, commits.

use super::{ChangeKind, Git, GitChange, GitError, error, path_of, refuse_markers, second, under};

/// The changes of the vault folder, split as `git status` sees them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Staging {
    /// What the next commit takes: the index against the last commit.
    pub staged: Vec<GitChange>,
    /// The working tree against the index, files Git does not know yet, and conflicts.
    pub changes: Vec<GitChange>,
    /// `(new path, path in the last commit)` of each staged rename.
    pub renamed_from: Vec<(String, String)>,
}

impl Staging {
    /// The path a staged rename had in the last commit.
    pub fn origin(&self, path: &str) -> Option<&str> {
        self.renamed_from.iter().find(|(new, _)| new == path).map(|(_, old)| old.as_str())
    }
}

/// The kind of one letter of an `XY` code; `None` for `.`, unchanged.
fn letter(code: Option<char>) -> Option<ChangeKind> {
    match code? {
        '.' => None,
        'A' | 'C' => Some(ChangeKind::Added),
        'D' => Some(ChangeKind::Deleted),
        'R' => Some(ChangeKind::Renamed),
        _ => Some(ChangeKind::Modified),
    }
}

impl Git {
    /// The vault folder inside its repository, `""` or `notes/`.
    pub(super) fn prefix(&self) -> Result<String, GitError> {
        let out = self.checked(&["rev-parse", "--show-prefix"])?;
        Ok(out.lines().next().unwrap_or_default().to_owned())
    }

    /// The staged changes and the changes of the working tree, each file once per list.
    pub fn files(&self) -> Result<Staging, GitError> {
        let prefix = self.prefix()?;
        let listing = self.checked(&["status", "--porcelain=v2", "--untracked-files=all", "-z"])?;
        let mut staging = Staging::default();
        let mut entries = listing.split('\0').filter(|entry| !entry.is_empty());
        while let Some(entry) = entries.next() {
            let fields = match entry.chars().next() {
                Some('1') => 9,
                Some('2') => 10,
                Some('u') => 11,
                Some('?') => 2,
                _ => continue,
            };
            let origin = if fields == 10 { entries.next() } else { None };
            let Some(path) = path_of(entry, fields).and_then(|path| under(&prefix, path)) else { continue };
            let change = |kind| GitChange { path: path.to_owned(), kind };
            match fields {
                11 => staging.changes.push(change(ChangeKind::Conflict)),
                2 => staging.changes.push(change(ChangeKind::Added)),
                _ => {
                    let mut xy = second(entry).unwrap_or_default().chars();
                    if let Some(kind) = letter(xy.next()) {
                        staging.staged.push(change(kind));
                    }
                    if let Some(kind) = letter(xy.next()) {
                        staging.changes.push(change(kind));
                    }
                    if let Some(origin) = origin.and_then(|origin| under(&prefix, origin)) {
                        staging.renamed_from.push((path.to_owned(), origin.to_owned()));
                    }
                }
            }
        }
        Ok(staging)
    }

    /// Stages these files of the vault folder, also when they were deleted.
    pub fn stage(&self, paths: &[String]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        self.checked(&with_paths(&["add", "-A", "--"], paths)).map(|_| ())
    }

    /// Takes these files out of the index: the index gets their version of the last commit again.
    pub fn unstage(&self, paths: &[String]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let args: &[&str] =
            if self.has_head()? { &["restore", "--staged", "--"] } else { &["rm", "--cached", "-r", "-q", "--"] };
        self.checked(&with_paths(args, &self.both_names(paths)?)).map(|_| ())
    }

    /// These paths, and for each staged rename among them the path it had before.
    fn both_names(&self, paths: &[String]) -> Result<Vec<String>, GitError> {
        let files = self.files()?;
        let renamed =
            files.staged.iter().filter(|change| change.kind == ChangeKind::Renamed && paths.contains(&change.path));
        let old = renamed.filter_map(|change| files.origin(&change.path)).map(str::to_owned);
        Ok(paths.iter().cloned().chain(old).collect())
    }

    /// Gives these files of the working tree the version of the index back; a file Git does not know is deleted.
    pub fn discard(&self, paths: &[String]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let unknown = self.checked(&with_paths(&["ls-files", "-z", "--others", "--exclude-standard", "--"], paths))?;
        let unknown: Vec<&str> = unknown.split('\0').filter(|path| !path.is_empty()).collect();
        let known: Vec<String> = paths.iter().filter(|path| !unknown.contains(&path.as_str())).cloned().collect();
        if !known.is_empty() {
            self.checked(&with_paths(&["restore", "--worktree", "--"], &known))?;
        }
        for path in unknown {
            std::fs::remove_file(self.root.join(path)).map_err(|error| GitError::Failed(error.to_string()))?;
        }
        Ok(())
    }

    /// Gives these staged files the version of the last commit back, in the index and in the working tree; a file
    /// the last commit does not have is deleted.
    pub fn discard_staged(&self, paths: &[String]) -> Result<(), GitError> {
        let head = self.has_head()?;
        let (old, new): (Vec<String>, Vec<String>) =
            self.both_names(paths)?.into_iter().partition(|path| head && self.in_head(path).unwrap_or(false));
        // The new files go first: where letter case is ignored, a renamed `a.md` and `A.md` are one file.
        if !new.is_empty() {
            self.checked(&with_paths(&["rm", "-f", "-q", "-r", "--"], &new))?;
        }
        if !old.is_empty() {
            self.checked(&with_paths(&["restore", "--staged", "--worktree", "--source=HEAD", "--"], &old))?;
        }
        Ok(())
    }

    fn in_head(&self, path: &str) -> Result<bool, GitError> {
        let output = self.run(&["cat-file", "-e", &format!("HEAD:./{path}")])?;
        Ok(output.status.success())
    }

    /// Applies a patch of [`patch`] to the index (`cached`) or to the working tree, or takes it back (`reverse`).
    pub fn apply(&self, patch: &str, cached: bool, reverse: bool) -> Result<(), GitError> {
        let prefix = self.prefix()?;
        let directory = format!("--directory={}", prefix.trim_end_matches('/'));
        let mut args = vec!["apply", "--whitespace=nowarn"];
        args.extend(cached.then_some("--cached"));
        args.extend(reverse.then_some("-R"));
        args.extend((!prefix.is_empty()).then_some(directory.as_str()));
        args.push("-");
        let output = self.run_input(&args, patch.as_bytes())?;
        if output.status.success() { Ok(()) } else { Err(error(&output)) }
    }

    /// Commits what is staged, or every change of the vault folder when nothing is; `false` when there was nothing.
    pub fn commit(&self, message: &str) -> Result<bool, GitError> {
        let staged = self.run(&["diff", "--cached", "--quiet"])?;
        match staged.status.code() {
            Some(0) => self.commit_all(message),
            Some(1) => {
                if self.status()?.merging {
                    refuse_markers(&self.resolved()?, |path| self.show("", path).unwrap_or_default())?;
                }
                self.checked(&["commit", "-q", "-m", message]).map(|_| true)
            }
            _ => Err(error(&staged)),
        }
    }

    /// Changes the last commit: what is staged goes in, and the message when one is given.
    pub fn amend(&self, message: Option<&str>) -> Result<(), GitError> {
        let args: Vec<&str> = match message.filter(|message| !message.trim().is_empty()) {
            Some(message) => vec!["commit", "-q", "--amend", "-m", message],
            None => vec!["commit", "-q", "--amend", "--no-edit"],
        };
        self.checked(&args).map(|_| ())
    }
}

fn with_paths<'a>(args: &[&'a str], paths: &'a [String]) -> Vec<&'a str> {
    args.iter().copied().chain(paths.iter().map(String::as_str)).collect()
}

/// A patch of one hunk of `path` for `git apply`: `lines` are the lines of the hunk with `' '`, `'-'` or `'+'`, each with
/// its line end as the file has it (`\n`, `\r\n`, or none at the end of the file). `old_start` and `new_start` are the
/// first lines of the hunk in the two versions, 1-based.
pub fn patch(path: &str, old_start: usize, new_start: usize, lines: &[(char, &str)]) -> String {
    let count = |side: char| lines.iter().filter(|(kind, _)| *kind == ' ' || *kind == side).count();
    let (old, new) = (count('-'), count('+'));
    let start = |start: usize, count: usize| if count == 0 { start.saturating_sub(1) } else { start };
    let name = quote(path);
    let mut out = format!(
        "--- \"a/{name}\"\n+++ \"b/{name}\"\n@@ -{},{old} +{},{new} @@\n",
        start(old_start, old),
        start(new_start, new)
    );
    for (kind, text) in lines {
        out.push(*kind);
        out.push_str(text);
        if !text.ends_with('\n') {
            out.push_str("\n\\ No newline at end of file\n");
        }
    }
    out
}

/// A path in the quoted form of Git's patches.
fn quote(path: &str) -> String {
    let mut out = String::new();
    for character in path.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            _ => out.push(character),
        }
    }
    out
}
