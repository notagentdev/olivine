//! Branches: list, create, switch, rename, delete, merge, publish.

use super::{ChangeKind, Git, GitError, error, under};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// `main`, or `origin/main` for a branch of a remote.
    pub name: String,
    pub remote: bool,
    /// The branch the working tree is on.
    pub current: bool,
    /// The branch it follows, `origin/main`.
    pub upstream: Option<String>,
}

impl Git {
    /// The local branches, then the branches of the remotes, each sorted by name.
    pub fn branches(&self) -> Result<Vec<Branch>, GitError> {
        let format = "--format=%(refname)%00%(refname:short)%00%(HEAD)%00%(upstream:short)";
        let text = self.checked(&["for-each-ref", format, "refs/heads", "refs/remotes"])?;
        Ok(text
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\0');
                let (full, name, head, upstream) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
                // `origin/HEAD` names another branch of the remote.
                (!full.ends_with("/HEAD")).then(|| Branch {
                    name: name.to_owned(),
                    remote: full.starts_with("refs/remotes/"),
                    current: head == "*",
                    upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
                })
            })
            .collect())
    }

    /// Makes a branch at the current commit and switches to it.
    pub fn create_branch(&self, name: &str) -> Result<(), GitError> {
        self.checked(&["switch", "-q", "-c", name]).map(|_| ())
    }

    /// Switches to `branch`; a branch of a remote gets a local branch that follows it. When changed files of the
    /// working tree differ in `branch`, nothing is switched and they are the answer.
    pub fn switch_branch(&self, branch: &Branch) -> Result<Vec<String>, GitError> {
        let prefix = self.prefix()?;
        // A branch of a remote whose local branch is there already is that local branch.
        let mut remote = branch.remote;
        let mut name = branch.name.as_str();
        if let Some((_, local)) = branch.name.split_once('/').filter(|_| remote)
            && self.run(&["rev-parse", "--verify", "-q", &format!("refs/heads/{local}")])?.status.success()
        {
            (name, remote) = (local, false);
        }
        let changed: Vec<String> = self
            .status()?
            .changes
            .into_iter()
            .filter(|change| change.kind != ChangeKind::Conflict)
            .map(|change| change.path)
            .collect();
        if !changed.is_empty() && self.has_head()? {
            let differ = self.checked(&["diff", "--name-only", "-z", "HEAD", name, "--"])?;
            let blocking: Vec<String> = differ
                .split('\0')
                .filter_map(|path| under(&prefix, path))
                .filter(|path| changed.iter().any(|changed| changed == path))
                .map(str::to_owned)
                .collect();
            if !blocking.is_empty() {
                return Ok(blocking);
            }
        }
        let args: Vec<&str> = if remote { vec!["switch", "-q", "--track", name] } else { vec!["switch", "-q", name] };
        self.checked(&args).map(|_| Vec::new())
    }

    pub fn rename_branch(&self, from: &str, to: &str) -> Result<(), GitError> {
        self.checked(&["branch", "-m", from, to]).map(|_| ())
    }

    /// Deletes a local branch that is merged; Git refuses one whose commits would be lost.
    pub fn delete_branch(&self, name: &str) -> Result<(), GitError> {
        self.checked(&["branch", "-d", name]).map(|_| ())
    }

    /// Merges `branch` into the current one; the files with conflicts, which wait for the next commit.
    pub fn merge(&self, branch: &str) -> Result<Vec<String>, GitError> {
        let output = self.run(&["merge", "--no-edit", branch])?;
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
        if conflicts.is_empty() { Err(error(&output)) } else { Ok(conflicts) }
    }

    /// Pushes a local branch to `origin` and makes it follow the branch there.
    pub fn publish(&self, branch: &str) -> Result<(), GitError> {
        if self.remote()?.is_none() {
            return Err(GitError::Failed("No remote origin".to_owned()));
        }
        self.checked(&["push", "-u", "origin", branch]).map(|_| ())
    }
}
