//! What was committed: the log in pages, the log of one file through renames, a version of a file, the author of each line.

use std::collections::HashMap;

use super::{ChangeKind, Git, GitChange, GitError, error, under};

/// The name Git gives to lines that are not committed yet.
pub const NOT_COMMITTED: &str = "0000000000000000000000000000000000000000";

/// The fields of one commit in the log, in the order of [`FORMAT`].
const FORMAT: &str = "--format=%H%x00%P%x00%an%x00%ae%x00%at%x00%D%x00%s";
const FIELDS: usize = 7;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// Seconds since 1970, the time of the author.
    pub time: i64,
    /// The branches and tags that point at it: `HEAD -> main`, `origin/main`, `tag: v1`.
    pub refs: Vec<String>,
    pub subject: String,
}

/// A commit of the log of one file, with the path the file had in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCommit {
    pub commit: Commit,
    /// Relative to the vault folder.
    pub path: String,
    /// The path it had before, when the commit renamed or copied it.
    pub from: Option<String>,
    pub kind: ChangeKind,
}

/// Who wrote which line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Blame {
    /// The commits that wrote the lines; [`NOT_COMMITTED`] for lines that are not committed.
    pub commits: Vec<BlameCommit>,
    /// For each line of the text, the index of its commit in `commits`.
    pub lines: Vec<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlameCommit {
    pub hash: String,
    pub author: String,
    /// Seconds since 1970.
    pub time: i64,
    pub summary: String,
}

impl Blame {
    /// The commit of line `line` (0-based).
    pub fn line(&self, line: usize) -> Option<&BlameCommit> {
        self.commits.get(*self.lines.get(line)?)
    }
}

/// One commit from its [`FIELDS`] fields.
fn commit(fields: &[&str]) -> Option<Commit> {
    let [hash, parents, author, email, time, refs, subject] = fields else { return None };
    Some(Commit {
        hash: (*hash).to_owned(),
        parents: parents.split(' ').filter(|parent| !parent.is_empty()).map(str::to_owned).collect(),
        author: (*author).to_owned(),
        email: (*email).to_owned(),
        time: time.parse().unwrap_or_default(),
        refs: refs.split(", ").filter(|item| !item.is_empty()).map(str::to_owned).collect(),
        subject: (*subject).to_owned(),
    })
}

impl Git {
    /// `count` commits of every branch, newest first, after the first `skip`; empty while there is no commit.
    pub fn log(&self, skip: usize, count: usize) -> Result<Vec<Commit>, GitError> {
        let (skip, count) = (format!("--skip={skip}"), format!("--max-count={count}"));
        let output = self.run(&["log", "--all", "-z", FORMAT, &skip, &count])?;
        if !output.status.success() {
            return if self.has_head()? { Err(error(&output)) } else { Ok(Vec::new()) };
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let text = text.strip_suffix('\0').unwrap_or(&text);
        if text.is_empty() {
            return Ok(Vec::new());
        }
        let fields: Vec<&str> = text.split('\0').collect();
        Ok(fields.chunks(FIELDS).filter_map(commit).collect())
    }

    /// One commit, by its hash or another name of it.
    pub fn find_commit(&self, revision: &str) -> Result<Commit, GitError> {
        let text = self.checked(&["log", "-1", "-z", FORMAT, revision, "--"])?;
        let fields: Vec<&str> = text.strip_suffix('\0').unwrap_or(&text).split('\0').collect();
        commit(&fields).ok_or_else(|| GitError::Failed(format!("No commit {revision}")))
    }

    /// The commits of the branch that changed `path`, newest first, through its renames.
    pub fn file_log(&self, path: &str, skip: usize, count: usize) -> Result<Vec<FileCommit>, GitError> {
        if !self.has_head()? {
            return Ok(Vec::new());
        }
        let prefix = self.prefix()?;
        // `--follow` does not honour `--skip`: the first `skip` commits are read and dropped here.
        let most = format!("--max-count={}", skip.saturating_add(count));
        let text = self.checked(&["log", "--follow", "-z", "-M", "--name-status", FORMAT, &most, "--", path])?;
        let mut tokens = text.split('\0').peekable();
        let mut out = Vec::new();
        loop {
            let fields: Vec<&str> = tokens.by_ref().take(FIELDS).collect();
            let Some(commit) = commit(&fields) else { break };
            let mut file = None;
            // The files of the commit follow, each status after a line break.
            while let Some(status) = tokens.next_if(|token| token.starts_with('\n')) {
                let status = status.trim_start_matches('\n');
                let kind = match status.chars().next() {
                    Some('A' | 'C') => ChangeKind::Added,
                    Some('D') => ChangeKind::Deleted,
                    Some('R') => ChangeKind::Renamed,
                    _ => ChangeKind::Modified,
                };
                let relative = |name: &str| under(&prefix, name).unwrap_or(name).to_owned();
                let from = matches!(status.chars().next(), Some('R' | 'C'))
                    .then(|| relative(tokens.next().unwrap_or_default()));
                file = Some((relative(tokens.next().unwrap_or_default()), from, kind));
            }
            let (path, from, kind) = file.unwrap_or_else(|| (path.to_owned(), None, ChangeKind::Modified));
            out.push(FileCommit { commit, path, from, kind });
        }
        Ok(out.into_iter().skip(skip).collect())
    }

    /// The files a commit changed against its first parent, with the old path of each rename.
    pub fn commit_files(&self, commit: &Commit) -> Result<Vec<(GitChange, Option<String>)>, GitError> {
        let prefix = self.prefix()?;
        let mut args = vec!["diff-tree", "-r", "-z", "-M", "--name-status", "--no-commit-id"];
        match commit.parents.first() {
            Some(parent) => args.push(parent),
            None => args.push("--root"),
        }
        args.push(&commit.hash);
        let text = self.checked(&args)?;
        let mut tokens = text.split('\0').filter(|token| !token.is_empty());
        let mut out = Vec::new();
        while let Some(status) = tokens.next() {
            let (kind, from) = match status.chars().next() {
                Some('R') => (ChangeKind::Renamed, tokens.next()),
                Some('C') => (ChangeKind::Added, tokens.next()),
                Some('A') => (ChangeKind::Added, None),
                Some('D') => (ChangeKind::Deleted, None),
                _ => (ChangeKind::Modified, None),
            };
            let Some(path) = tokens.next() else { break };
            if let Some(path) = under(&prefix, path) {
                let from = from.map(|from| under(&prefix, from).unwrap_or(from).to_owned());
                out.push((GitChange { path: path.to_owned(), kind }, from));
            }
        }
        Ok(out)
    }

    /// The bytes of `path` in `revision` (`HEAD`, a hash), or in the index when `revision` is empty.
    pub fn show(&self, revision: &str, path: &str) -> Result<Vec<u8>, GitError> {
        self.checked_bytes(&["cat-file", "blob", &format!("{revision}:./{path}")])
    }

    /// The bytes of one side of a difference: as [`Git::show`], and empty when that side has no such file.
    pub fn side(&self, revision: &str, path: &str) -> Result<Vec<u8>, GitError> {
        let there = if revision.is_empty() {
            // A file with a conflict has the stages 1 to 3 only.
            let listing = self.checked(&["ls-files", "-s", "-z", "--", path])?;
            listing
                .split('\0')
                .any(|entry| entry.split_once('\t').is_some_and(|(meta, name)| name == path && meta.ends_with(" 0")))
        } else if revision == "HEAD" && !self.has_head()? {
            false
        } else {
            !self.checked(&["ls-tree", "-z", revision, "--", path])?.is_empty()
        };
        if there { self.show(revision, path) } else { Ok(Vec::new()) }
    }

    /// `disk`, the bytes of the file `path`, with the line ends Git would store: a patch against `base`, the side
    /// of the index or of a commit, must have its line ends (`core.autocrlf`, `.gitattributes`).
    pub fn as_stored(&self, path: &str, disk: Vec<u8>, base: &[u8]) -> Result<Vec<u8>, GitError> {
        let crlf = |bytes: &[u8]| bytes.windows(2).any(|pair| pair == b"\r\n");
        if !crlf(&disk) || crlf(base) {
            return Ok(disk);
        }
        let mut plain = disk.clone();
        let mut bytes = disk.iter().skip(1);
        plain.retain(|byte| !(bytes.next() == Some(&b'\n') && *byte == b'\r'));
        let hash = |args: &[&str], input: &[u8]| {
            let output = self.run_input(args, input)?;
            if output.status.success() { Ok(output.stdout) } else { Err(error(&output)) }
        };
        let stored = hash(&["hash-object", &format!("--path={path}"), "--stdin"], &disk)?;
        Ok(if stored == hash(&["hash-object", "--no-filters", "--stdin"], &plain)? { plain } else { disk })
    }

    /// The commit of each line of `contents`, the text of `path` as the editor holds it; lines that are not committed
    /// carry [`NOT_COMMITTED`]. A file Git does not know is not committed in every line.
    pub fn blame(&self, path: &str, contents: &str) -> Result<Blame, GitError> {
        let output = self.run_input(&["blame", "--porcelain", "--contents", "-", "--", path], contents.as_bytes())?;
        if !output.status.success() {
            let known = self.has_head()? && self.run(&["ls-files", "--error-unmatch", "--", path])?.status.success();
            if known {
                return Err(error(&output));
            }
            let lines = contents.lines().count();
            let commit = BlameCommit { hash: NOT_COMMITTED.to_owned(), ..BlameCommit::default() };
            return Ok(Blame { commits: vec![commit], lines: vec![0; lines] });
        }
        Ok(porcelain(&String::from_utf8_lossy(&output.stdout)))
    }
}

/// The output of `git blame --porcelain`.
fn porcelain(text: &str) -> Blame {
    let mut blame = Blame::default();
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut current = None;
    for line in text.split('\n') {
        if line.starts_with('\t') {
            if let Some(index) = current {
                blame.lines.push(index);
            }
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key.len() == 40 && key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            let index = *known.entry(key.to_owned()).or_insert_with(|| {
                blame.commits.push(BlameCommit { hash: key.to_owned(), ..BlameCommit::default() });
                blame.commits.len() - 1
            });
            current = Some(index);
            continue;
        }
        let Some(commit) = current.and_then(|index| blame.commits.get_mut(index)) else { continue };
        match key {
            "author" => value.clone_into(&mut commit.author),
            "author-time" => commit.time = value.parse().unwrap_or_default(),
            "summary" => value.clone_into(&mut commit.summary),
            _ => {}
        }
    }
    blame
}
