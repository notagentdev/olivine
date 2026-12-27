//! Submodules: their list with a state, init, update, and commit and sync through them.

use std::path::PathBuf;

use super::{Git, GitError, Synced, path_of, under};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submodule {
    /// Relative to the vault folder.
    pub path: String,
    pub state: SubmoduleState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmoduleState {
    /// Listed in `.gitmodules`, not checked out.
    NotInitialized,
    Clean,
    /// Its checked out commit is not the one the repository records.
    NewCommits,
    /// Changed files inside it.
    Modified,
    /// Files inside it Git does not know.
    Untracked,
}

impl Git {
    /// The top folder of the repository.
    fn top(&self) -> Result<PathBuf, GitError> {
        let out = self.checked(&["rev-parse", "--show-toplevel"])?;
        Ok(PathBuf::from(out.lines().next().unwrap_or_default()))
    }

    /// The submodules of `.gitmodules` that lie in the vault folder, in its order.
    pub fn submodules(&self) -> Result<Vec<Submodule>, GitError> {
        let top = self.top()?;
        let prefix = self.prefix()?;
        let file = top.join(".gitmodules");
        if !file.exists() {
            return Ok(Vec::new());
        }
        let Some(file) = file.to_str() else { return Ok(Vec::new()) };
        let output = self.run(&["config", "-z", "--file", file, "--get-regexp", r"^submodule\..*\.path$"])?;
        let listing = String::from_utf8_lossy(&output.stdout);
        let status = self.checked(&["status", "--porcelain=v2", "-z"])?;
        let mut out = Vec::new();
        for entry in listing.split('\0').filter(|entry| !entry.is_empty()) {
            let Some((_, path)) = entry.split_once('\n') else { continue };
            let Some(relative) = under(&prefix, path) else { continue };
            let state = if !top.join(path).join(".git").exists() {
                SubmoduleState::NotInitialized
            } else {
                // The `sub` field of a porcelain entry: `S<c><m><u>`.
                let sub = status
                    .split('\0')
                    .find(|entry| entry.starts_with('1') && path_of(entry, 9) == Some(path))
                    .and_then(|entry| entry.split(' ').nth(2))
                    .unwrap_or("N...");
                let mut codes = sub.chars().skip(1);
                match (codes.next(), codes.next(), codes.next()) {
                    (Some('C'), _, _) => SubmoduleState::NewCommits,
                    (_, Some('M'), _) => SubmoduleState::Modified,
                    (_, _, Some('U')) => SubmoduleState::Untracked,
                    _ => SubmoduleState::Clean,
                }
            };
            out.push(Submodule { path: relative.to_owned(), state });
        }
        Ok(out)
    }

    /// Checks out every submodule at the commit the repository records, nested ones too.
    pub fn submodule_init(&self) -> Result<(), GitError> {
        self.checked(&["submodule", "update", "--init", "--recursive"]).map(|_| ())
    }

    /// Brings every submodule to the newest commit of the branch it follows, merged with its own commits.
    pub fn submodule_update(&self) -> Result<(), GitError> {
        self.checked(&["submodule", "update", "--init", "--remote", "--merge", "--recursive"]).map(|_| ())
    }

    /// Commit and sync in every checked out submodule that is on a branch, then in the repository.
    pub fn sync_with_submodules(&self, message: &str) -> Result<Synced, GitError> {
        let mut committed = false;
        for submodule in self.submodules()? {
            if submodule.state == SubmoduleState::NotInitialized {
                continue;
            }
            let inner = Git::new(&self.root.join(&submodule.path)).with_env(self.env.clone());
            // A detached submodule has no branch to commit on.
            if inner.status()?.branch.is_some() {
                let synced = inner.sync(message)?;
                committed |= synced.committed;
                // Nothing is committed over a conflict that waits.
                if !synced.conflicts.is_empty() {
                    let conflicts = synced.conflicts.iter().map(|file| format!("{}/{file}", submodule.path)).collect();
                    return Ok(Synced { committed, pulled: true, pushed: false, conflicts });
                }
            }
        }
        let synced = self.sync(message)?;
        Ok(Synced { committed: committed || synced.committed, ..synced })
    }
}
