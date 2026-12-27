//! The tab of a difference: a changed file against the index or the last commit, a file of a commit against the one
//! before, side by side or in one column, words that changed marked, a button per hunk; pictures in both versions;
//! a file with a conflict with "Take ours", "Take theirs" and "Take both" per place; a version of a file, read only,
//! that can be restored. The lines come from `olivin_agents::diff`.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Div, Entity, HighlightStyle, Hsla, Image, ImageFormat, ScrollHandle, Stateful,
    StyledText, Window, div, img, prelude::*, px,
};
use olivin_agents::{DiffLine, diff};
use olivin_core::{Edit, VaultPath};
use olivin_editor::{Editor, Mode};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, Hue, RADIUS_S, Theme, theme};
use olivin_vault::{ChangeKind, Git, GitError, VaultEvent, patch};

use super::super::{Tab, TabKind, Target};
use super::{Run, Workspace};
use crate::named;

/// What a Git tab shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(in super::super) enum GitTarget {
    /// A changed file: the working tree against the index, or (`staged`) the index against the last commit.
    Change { path: String, staged: bool },
    /// A file of a commit against the commit before; `from` is the path it had there.
    Commit { hash: String, parent: Option<String>, path: String, from: Option<String> },
    /// A file as a commit has it, read only.
    Version { hash: String, path: String },
}

impl GitTarget {
    /// A layout is a vault file. Only accept literal vault paths and full Git object IDs from it.
    pub(in super::super) fn from_layout(value: &serde_json::Value) -> Option<Self> {
        fn path(text: &str) -> bool {
            !text.contains('\0')
                && text.as_bytes().get(1) != Some(&b':')
                && VaultPath::new(text).is_some_and(|path| path.as_str() == text)
        }
        fn object_id(text: &str) -> bool {
            matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
        }

        let target: Self = serde_json::from_value(value.clone()).ok()?;
        let valid = match &target {
            Self::Change { .. } => true,
            Self::Version { hash, .. } => object_id(hash),
            Self::Commit { hash, parent, from, .. } => {
                object_id(hash) && parent.as_deref().is_none_or(object_id) && from.as_deref().is_none_or(path)
            }
        };
        (valid && path(target.path())).then_some(target)
    }

    pub(in super::super) fn path(&self) -> &str {
        match self {
            Self::Change { path, .. } | Self::Commit { path, .. } | Self::Version { path, .. } => path,
        }
    }

    pub(in super::super) fn title(&self) -> String {
        let name = self.path().rsplit('/').next().unwrap_or_default();
        match self {
            Self::Change { staged: true, .. } => format!("{name} (staged)"),
            Self::Change { .. } => format!("{name} (changes)"),
            Self::Commit { hash, .. } | Self::Version { hash, .. } => {
                format!("{name} ({})", hash.get(..7).unwrap_or(hash))
            }
        }
    }
}

pub(in super::super) struct GitTab {
    pub(in super::super) target: GitTarget,
    old: Vec<u8>,
    new: Vec<u8>,
    loaded: bool,
    error: Option<String>,
    side_by_side: bool,
    /// A change of the working tree against the last commit instead of the index.
    against_head: bool,
    /// The kind of the change in the lists of the Git tab.
    kind: Option<ChangeKind>,
    /// Whether the hunk buttons fit the version the patch is made against.
    hunks_apply: bool,
    /// The text of a version, read only.
    version: Option<Entity<Editor>>,
    scroll: ScrollHandle,
}

impl GitTab {
    pub(in super::super) fn new(target: GitTarget) -> Self {
        Self {
            target,
            old: Vec::new(),
            new: Vec::new(),
            loaded: false,
            error: None,
            side_by_side: false,
            against_head: false,
            kind: None,
            hunks_apply: false,
            version: None,
            scroll: ScrollHandle::new(),
        }
    }
}

/// One line of a difference, with its numbers in the two versions.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Line {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub kind: char,
    pub text: String,
}

/// A hunk: its lines in the list, its first lines in the two versions and its lines for a patch, with their ends.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Hunk {
    pub rows: Range<usize>,
    pub old_start: usize,
    pub new_start: usize,
    pub lines: Vec<(char, String)>,
}

/// The lines of a difference and its hunks.
pub(super) fn difference(old: &str, new: &str) -> (Vec<Line>, Vec<Hunk>) {
    let (raw_old, raw_new): (Vec<&str>, Vec<&str>) =
        (old.split_inclusive('\n').collect(), new.split_inclusive('\n').collect());
    let (mut at_old, mut at_new) = (0usize, 0usize);
    let mut lines = Vec::new();
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut open: Option<Hunk> = None;
    for item in diff(old, new, 3) {
        let (kind, text) = match item {
            DiffLine::Gap(count) => {
                if let Some(mut hunk) = open.take() {
                    hunk.rows.end = lines.len();
                    hunks.push(hunk);
                }
                lines.push(Line { old: None, new: None, kind: '…', text: format!("{count} unchanged lines") });
                at_old += count;
                at_new += count;
                continue;
            }
            DiffLine::Same(text) => (' ', text),
            DiffLine::Removed(text) => ('-', text),
            DiffLine::Added(text) => ('+', text),
        };
        let hunk = open.get_or_insert_with(|| Hunk {
            rows: lines.len()..lines.len(),
            old_start: at_old + 1,
            new_start: at_new + 1,
            lines: Vec::new(),
        });
        let (before, after) = (raw_old.get(at_old), raw_new.get(at_new));
        let raw = |raw: Option<&&str>| raw.map_or_else(|| format!("{text}\n"), |raw| (*raw).to_owned());
        match kind {
            '+' => hunk.lines.push((kind, raw(after))),
            // A line that only got or lost its line end is removed and added in a patch.
            ' ' if before != after => hunk.lines.extend([('-', raw(before)), ('+', raw(after))]),
            _ => hunk.lines.push((kind, raw(before))),
        }
        let line =
            Line { old: (kind != '+').then_some(at_old + 1), new: (kind != '-').then_some(at_new + 1), kind, text };
        at_old += usize::from(kind != '+');
        at_new += usize::from(kind != '-');
        lines.push(line);
    }
    if let Some(mut hunk) = open.take() {
        hunk.rows.end = lines.len();
        hunks.push(hunk);
    }
    // In each run of changes the removed lines come first, as in a patch of Git.
    for hunk in &mut hunks {
        for run in hunk.lines.chunk_by_mut(|a, b| a.0 != ' ' && b.0 != ' ') {
            run.sort_by_key(|(kind, _)| *kind != '-');
        }
    }
    // A hunk of nothing but unchanged lines is no hunk.
    hunks.retain(|hunk| hunk.lines.iter().any(|(kind, _)| *kind != ' '));
    (lines, hunks)
}

/// The words of a line, each marked when it changed.
type Words = Vec<(String, bool)>;

/// The words of a removed line and of the added line that replaces it, each marked when it changed.
pub(super) fn words(old: &str, new: &str) -> (Words, Words) {
    fn tokens(text: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for character in text.chars() {
            match out.last_mut() {
                Some(last) if character.is_alphanumeric() && last.chars().all(char::is_alphanumeric) => {
                    last.push(character)
                }
                _ => out.push(character.to_string()),
            }
        }
        out
    }
    let (a, b) = (tokens(old).join("\n"), tokens(new).join("\n"));
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for item in diff(&a, &b, usize::MAX) {
        match item {
            DiffLine::Same(word) => {
                left.push((word.clone(), false));
                right.push((word, false));
            }
            DiffLine::Removed(word) => left.push((word, true)),
            DiffLine::Added(word) => right.push((word, true)),
            DiffLine::Gap(_) => {}
        }
    }
    (left, right)
}

/// A place with a conflict: its range in the text and the two sides.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Conflict {
    pub range: Range<usize>,
    pub ours: String,
    pub theirs: String,
    /// A side holds a line that reads as the separator: where the sides part cannot be told from the text.
    pub ambiguous: bool,
}

/// Whether `line` is Git's marker of seven `mark`s, alone or followed by a name.
fn marker(line: &str, mark: char) -> bool {
    let mut rest = line.trim_end_matches(['\r', '\n']).chars();
    rest.by_ref().take(7).filter(|c| *c == mark).count() == 7 && rest.next().is_none_or(|c| c == ' ')
}

/// The places with Git's conflict markers, also with the base part of `diff3`.
pub(super) fn conflicts(text: &str) -> Vec<Conflict> {
    let mut out = Vec::new();
    let (mut start, mut part, mut ours, mut theirs) = (None, 0, String::new(), String::new());
    let (mut offset, mut separators) = (0, 0);
    for line in text.split_inclusive('\n') {
        let at = offset;
        offset += line.len();
        if marker(line, '<') {
            (start, part, separators) = (Some(at), 1, 0);
            ours.clear();
            theirs.clear();
        } else if start.is_some() && marker(line, '|') {
            part = 2;
        } else if start.is_some() && line.trim_end_matches(['\r', '\n']) == "=======" {
            part = 3;
            separators += 1;
        } else if let Some(begin) = start.filter(|_| marker(line, '>')) {
            let ambiguous = separators > 1;
            out.push(Conflict { range: begin..offset, ours: ours.clone(), theirs: theirs.clone(), ambiguous });
            start = None;
        } else if part == 1 && start.is_some() {
            ours.push_str(line);
        } else if part == 3 && start.is_some() {
            theirs.push_str(line);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Take {
    Ours,
    Theirs,
    Both,
}

/// The text with one place of a conflict resolved.
pub(super) fn resolve(text: &str, conflict: &Conflict, take: Take) -> String {
    let chosen = match take {
        Take::Ours => conflict.ours.clone(),
        Take::Theirs => conflict.theirs.clone(),
        Take::Both => format!("{}{}", conflict.ours, conflict.theirs),
    };
    let before = text.get(..conflict.range.start).unwrap_or_default();
    let after = text.get(conflict.range.end..).unwrap_or_default();
    format!("{before}{chosen}{after}")
}

fn picture_format(path: &str) -> Option<ImageFormat> {
    let extension = path.rsplit('.').next()?.to_lowercase();
    Some(match extension.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::Webp,
        "bmp" => ImageFormat::Bmp,
        "svg" => ImageFormat::Svg,
        "tif" | "tiff" => ImageFormat::Tiff,
        _ => return None,
    })
}

/// What a tab reads of its target.
struct Versions {
    old: Vec<u8>,
    new: Vec<u8>,
    /// The kind of the change as the repository has it now.
    kind: Option<ChangeKind>,
    hunks_apply: bool,
}

/// The workspace may refer to a file that has since become a link or a special file.
/// Check every component before reading a saved diff or restoring a version.
fn working_file(root: &std::path::Path, path: &str) -> std::io::Result<std::path::PathBuf> {
    use std::io::{Error, ErrorKind};

    let relative = VaultPath::new(path)
        .filter(|p| p.as_str() == path)
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "invalid vault path"))?;
    let target = relative.to_fs(root);
    let mut current = root.to_path_buf();
    for component in std::path::Path::new(relative.as_str()).components() {
        let std::path::Component::Normal(name) = component else {
            return Err(Error::new(ErrorKind::InvalidInput, "invalid vault path"));
        };
        current.push(name);
        let info = match std::fs::symlink_metadata(&current) {
            Ok(info) => info,
            Err(error) if error.kind() == ErrorKind::NotFound => break,
            Err(error) => return Err(error),
        };
        let valid = if current == target { info.is_file() } else { info.is_dir() };
        if !valid {
            return Err(Error::new(ErrorKind::InvalidInput, "expected a regular file inside the vault"));
        }
    }
    Ok(target)
}

/// The two versions of a target, before and after. A side the file does not exist on is empty; a failed read is an
/// error.
fn read(git: &Git, target: &GitTarget, against_head: bool) -> Result<Versions, String> {
    let text = |error: GitError| error.to_string();
    let side = |revision: &str, path: &str| git.side(revision, path).map_err(text);
    let disk = |path: &str| match working_file(git.root(), path).and_then(std::fs::read) {
        Ok(bytes) => Ok(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("cannot read {path}: {error}")),
    };
    let versions = |old, new| Versions { old, new, kind: None, hunks_apply: true };
    Ok(match target {
        GitTarget::Change { path, staged } => {
            let files = git.files().map_err(text)?;
            let list = if *staged { &files.staged } else { &files.changes };
            let kind = list.iter().find(|change| &change.path == path).map(|change| change.kind);
            if *staged {
                let old = side("HEAD", files.origin(path).unwrap_or(path))?;
                Versions { kind, ..versions(old, side("", path)?) }
            } else {
                let old = side(if against_head { "HEAD" } else { "" }, path)?;
                let mut new = disk(path)?;
                // A conflict is written back as it was read, with its own line ends.
                if kind != Some(ChangeKind::Conflict) {
                    new = git.as_stored(path, new, &old).map_err(text)?;
                }
                // Against the last commit a patch fits the index and the file only while nothing of it is staged.
                let hunks_apply = !against_head || side("", path)? == old;
                Versions { old, new, kind, hunks_apply }
            }
        }
        GitTarget::Commit { hash, parent, path, from } => {
            let old = match parent {
                Some(parent) => side(parent, from.as_deref().unwrap_or(path))?,
                None => Vec::new(),
            };
            versions(old, side(hash, path)?)
        }
        GitTarget::Version { hash, path } => versions(Vec::new(), git.show(hash, path).map_err(text)?),
    })
}

impl Workspace {
    /// Opens the tab of a target, or shows it when it is open.
    pub(in super::super) fn open_git_target(&mut self, target: GitTarget, window: &mut Window, cx: &mut Context<Self>) {
        let target = Target::Git(target);
        if let Some(index) = self.tab_of(&target) {
            self.activate(index, window, cx);
            // A change is read again: the file may have changed since the tab read it.
            if let Target::Git(change @ GitTarget::Change { .. }) = &target {
                let against_head = self.git_tab_mut(change).is_some_and(|tab| tab.against_head);
                self.load_git_tab(change.clone(), against_head, cx);
            }
            return;
        }
        if let Some((view, save)) = self.build_view(&target, false, window, cx) {
            self.push_tab(target, view, save, self.groups.focused(), window, cx);
        }
    }

    pub(super) fn open_git_change(&mut self, path: &str, staged: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_git_target(GitTarget::Change { path: path.to_owned(), staged }, window, cx);
    }

    /// `git:open-diff`: the difference of the active note.
    pub(in super::super) fn open_git_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.require_git(cx) {
            return;
        }
        let Some(path) = self.active_path_string() else { return self.report("Git: no file is open", cx) };
        self.open_git_change(&path, false, window, cx);
    }

    /// The view of a new tab: it reads its versions off the main thread.
    pub(in super::super) fn build_git_tab(&mut self, target: &GitTarget, cx: &mut Context<Self>) -> TabKind {
        self.load_git_tab(target.clone(), false, cx);
        TabKind::Git(Box::new(GitTab::new(target.clone())))
    }

    fn load_git_tab(&mut self, target: GitTarget, against_head: bool, cx: &mut Context<Self>) {
        let git = Git::new(self.vault_root());
        cx.spawn(async move |this, cx| {
            let wanted = target.clone();
            let read = cx.background_executor().spawn(async move { read(&git, &wanted, against_head) }).await;
            this.update(cx, |this, cx| {
                let version = match (&read, &target) {
                    (Ok(Versions { new, .. }), GitTarget::Version { path, .. }) if picture_format(path).is_none() => {
                        let text = String::from_utf8_lossy(new).into_owned();
                        Some(cx.new(|cx| {
                            let mut editor = Editor::new(text, cx);
                            editor.set_mode(Mode::Reading, cx);
                            editor
                        }))
                    }
                    _ => None,
                };
                let Some(tab) = this.git_tab_mut(&target) else { return };
                match read {
                    Ok(read) => {
                        (tab.old, tab.new, tab.error) = (read.old, read.new, None);
                        (tab.kind, tab.hunks_apply) = (read.kind, read.hunks_apply);
                    }
                    Err(error) => tab.error = Some(error),
                }
                (tab.loaded, tab.against_head, tab.version) = (true, against_head, version);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn git_tab_mut(&mut self, target: &GitTarget) -> Option<&mut GitTab> {
        self.tabs.iter_mut().find_map(|tab| match &mut tab.kind {
            TabKind::Git(git) if &git.target == target => Some(git.as_mut()),
            _ => None,
        })
    }

    /// A run changed the index or the working tree: the differences are read again.
    pub(super) fn reload_git_tabs(&mut self, cx: &mut Context<Self>) {
        let targets: Vec<(GitTarget, bool)> = self
            .tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Git(git) if matches!(git.target, GitTarget::Change { .. }) => {
                    Some((git.target.clone(), git.against_head))
                }
                _ => None,
            })
            .collect();
        for (target, against_head) in targets {
            self.load_git_tab(target, against_head, cx);
        }
    }

    fn hunk_action(
        &mut self,
        target: &GitTarget,
        hunk: &Hunk,
        action: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = target.path().to_owned();
        let lines: Vec<(char, &str)> = hunk.lines.iter().map(|(kind, text)| (*kind, text.as_str())).collect();
        let text = patch(&path, hunk.old_start, hunk.new_start, &lines);
        // A file Git does not know yet, or one that is deleted, has one hunk: the whole file.
        let whole =
            matches!(self.git_tab_mut(target).and_then(|tab| tab.kind), Some(ChangeKind::Added | ChangeKind::Deleted));
        let run = match (action, whole) {
            ("stage", true) => Run::Stage(vec![path]),
            ("stage", false) => Run::Apply { patch: text, cached: true, reverse: false },
            // Taking the patch of a new file back would leave it staged and empty.
            ("unstage", true) => Run::Unstage(vec![path]),
            ("unstage", false) => Run::Apply { patch: text, cached: true, reverse: true },
            _ => {
                let run = if whole {
                    Run::Discard(vec![path.clone()])
                } else {
                    Run::Apply { patch: text, cached: false, reverse: true }
                };
                let after =
                    Box::new(move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| this.run_git(run, cx));
                return self.protected(&path, "Discard changes?", "Discard", after, window, cx);
            }
        };
        self.run_git(run, cx);
    }

    /// Writes a text the user chose in a Git tab: into the open note, or straight to the file.
    fn write_git_file(&mut self, path: &str, text: &str, cx: &mut Context<Self>) {
        let Some(path) = VaultPath::new(path) else { return };
        let target = Target::File(path.clone());
        if let Some(index) = self.index_of(&target)
            && let Some(Tab { kind: TabKind::Note(editor), .. }) = self.tabs.get(index)
        {
            let len = editor.read(cx).text().len();
            editor.update(cx, |editor, cx| editor.edit(&Edit { range: 0..len, text: text.to_owned() }, cx));
            self.save(index, cx);
            self.refresh_git(cx);
            return;
        }
        let file = match working_file(self.vault_root(), path.as_str()) {
            Ok(file) => file,
            Err(error) => return self.report(format!("Git: cannot write {path}: {error}"), cx),
        };
        let saved = if file.exists() {
            self.session.save_file(&path, text)
        } else {
            self.session
                .vault()
                .create_new(&path, text)
                .map_err(Into::into)
                .and_then(|()| self.session.apply(&VaultEvent::Changed(path.clone())))
        };
        match saved {
            Ok(change) => {
                self.wrote_file(&path, text, cx);
                self.changed(change, cx);
            }
            Err(error) => self.report(format!("Git: cannot write {path}: {error}"), cx),
        }
    }

    /// The text of a file as the user has it: of its open note, else of the disk.
    fn git_text_now(&self, path: &str, cx: &App) -> Option<String> {
        let open = VaultPath::new(path)
            .and_then(|path| self.index_of(&Target::File(path)))
            .and_then(|index| self.tabs.get(index));
        match open {
            Some(Tab { kind: TabKind::Note(editor), .. }) => Some(editor.read(cx).text().to_owned()),
            _ => std::fs::read_to_string(working_file(self.vault_root(), path).ok()?).ok(),
        }
    }

    fn take_conflict(
        &mut self,
        target: &GitTarget,
        place: usize,
        take: Take,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.git_tab_mut(target) else { return };
        let against_head = tab.against_head;
        let Ok(text) = String::from_utf8(tab.new.clone()) else {
            return self.report("Git: only a conflict in a text can be solved here", cx);
        };
        // The tab shows the text as it was read: a file that changed since then is shown again, never overwritten.
        if self.git_text_now(target.path(), cx).as_deref() != Some(text.as_str()) {
            self.load_git_tab(target.clone(), against_head, cx);
            return self.report("Git: the file changed meanwhile; look at its conflicts again", cx);
        }
        let Some(tab) = self.git_tab_mut(target) else { return };
        let Some(conflict) = conflicts(&text).into_iter().nth(place).filter(|conflict| !conflict.ambiguous) else {
            return;
        };
        let resolved = resolve(&text, &conflict, take);
        tab.new = resolved.clone().into_bytes();
        let path = target.path().to_owned();
        self.write_git_file(&path, &resolved, cx);
        // The note stays where the user resolves its places.
        self.open_git_target(target.clone(), window, cx);
    }

    fn restore_version(&mut self, target: &GitTarget, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.git_tab_mut(target).filter(|tab| tab.loaded && tab.error.is_none()) else { return };
        let Ok(text) = String::from_utf8(tab.new.clone()) else {
            return self.report("Git: only a text can be restored", cx);
        };
        let path = target.path().to_owned();
        let name = path.clone();
        let after = Box::new(move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.write_git_file(&path, &text, cx);
            if let Some(file) = VaultPath::new(&path) {
                this.open_path(&file, window, cx);
            }
        });
        self.protected(&name, "Restore this version?", "Restore", after, window, cx);
    }

    pub(in super::super) fn git_document(&self, tab: &GitTab, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme(cx).clone();
        let target = tab.target.clone();
        let button = |id: &str, label: String| {
            named(div(), id.to_owned())
                .px_2()
                .py_1()
                .rounded(RADIUS_S)
                .bg(colors.control)
                .cursor_pointer()
                .hover(|style| style.bg(colors.control_hover))
                .child(label)
        };
        let mut bar = div().flex().flex_wrap().items_center().gap_2().p_2().border_b_1().border_color(colors.border);
        bar = bar.child(div().flex_1().truncate().child(target.path().to_owned()));
        if !matches!(target, GitTarget::Version { .. }) {
            let toggled = target.clone();
            bar = bar.child(
                button("git-diff-layout", if tab.side_by_side { "One column" } else { "Side by side" }.into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(tab) = this.git_tab_mut(&toggled) {
                            tab.side_by_side = !tab.side_by_side;
                            cx.notify();
                        }
                    })),
            );
        }
        if matches!(target, GitTarget::Change { staged: false, .. }) {
            let against = target.clone();
            let head = tab.against_head;
            bar = bar.child(
                button("git-diff-against", if head { "Against the index" } else { "Against the last commit" }.into())
                    .on_click(cx.listener(move |this, _, _, cx| this.load_git_tab(against.clone(), !head, cx))),
            );
        }
        match &target {
            GitTarget::Commit { hash, path, .. } => {
                let version = GitTarget::Version { hash: hash.clone(), path: path.clone() };
                bar = bar.child(button("git-diff-version", "Open this version".into()).on_click(
                    cx.listener(move |this, _, window, cx| this.open_git_target(version.clone(), window, cx)),
                ));
            }
            // Only a version that was read can be written.
            GitTarget::Version { .. } if tab.loaded && tab.error.is_none() => {
                let restore = target.clone();
                bar = bar.child(
                    button("git-version-restore", "Restore".into())
                        .on_click(cx.listener(move |this, _, window, cx| this.restore_version(&restore, window, cx))),
                );
            }
            GitTarget::Version { .. } => {}
            GitTarget::Change { path, .. } => {
                if let Some(file) = VaultPath::new(path) {
                    bar = bar.child(
                        button("git-diff-open", "Open file".into())
                            .on_click(cx.listener(move |this, _, window, cx| this.open_path(&file, window, cx))),
                    );
                }
            }
        }
        let body: AnyElement = if !tab.loaded {
            div().p_3().child("Reading…").into_any_element()
        } else if let Some(error) = &tab.error {
            named(div().p_3(), "git-diff-error").child(error.clone()).into_any_element()
        } else if let Some(editor) = &tab.version {
            div().size_full().child(editor.clone()).into_any_element()
        } else if let Some(format) = picture_format(target.path()) {
            let picture = |bytes: &[u8], label: &'static str, id: &'static str| {
                named(div().flex().flex_col().gap_1().flex_1(), id)
                    .child(div().text_color(colors.text_muted).child(label))
                    .when(!bytes.is_empty(), |cell| {
                        cell.child(img(Arc::new(Image::from_bytes(format, bytes.to_vec()))).max_w_full())
                    })
            };
            let pictures = if matches!(target, GitTarget::Version { .. }) {
                div().flex().p_3().child(picture(&tab.new, "This version", "git-picture-new"))
            } else {
                div().flex().gap_3().p_3().child(picture(&tab.old, "Before", "git-picture-old")).child(picture(
                    &tab.new,
                    "After",
                    "git-picture-new",
                ))
            };
            pictures.into_any_element()
        } else if tab.kind == Some(ChangeKind::Conflict) {
            self.conflict_view(tab, &colors, cx).into_any_element()
        } else {
            self.difference_view(tab, &colors, cx).into_any_element()
        };
        named(div(), "git-diff")
            .size_full()
            .flex()
            .flex_col()
            .text_size(FONT_UI_SMALL)
            .child(bar)
            .child(
                div()
                    .id("git-diff-body")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&tab.scroll)
                    .when_some(self.code_family(), |body, family| body.font_family(family))
                    .child(body),
            )
            .into_any_element()
    }

    fn difference_view(&self, tab: &GitTab, colors: &Theme, cx: &mut Context<Self>) -> Div {
        let (old, new) = (String::from_utf8_lossy(&tab.old), String::from_utf8_lossy(&tab.new));
        let (lines, hunks) = difference(&old, &new);
        if hunks.is_empty() {
            return div().p_3().child(named(div(), "git-diff-same").child("No differences."));
        }
        let actions: &[&'static str] = match &tab.target {
            _ if !tab.hunks_apply => &[],
            GitTarget::Change { staged: false, .. } => &["stage", "discard"],
            GitTarget::Change { staged: true, .. } => &["unstage"],
            _ => &[],
        };
        let pairs = pairs(&lines);
        let marks = word_marks(&lines, &pairs);
        let added = colors.hue(Hue::Green).opacity(0.13);
        let removed = colors.hue(Hue::Red).opacity(0.13);
        let strong = (colors.hue(Hue::Green).opacity(0.35), colors.hue(Hue::Red).opacity(0.35));
        let mut out = div().flex().flex_col().w_full();
        let mut next_hunk = hunks.iter().enumerate().peekable();
        for (index, line) in lines.iter().enumerate() {
            if let Some((number, hunk)) = next_hunk.next_if(|(_, hunk)| hunk.rows.start == index) {
                let mut header = named(div(), format!("git-hunk-{number}"))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .bg(colors.surface)
                    .text_color(colors.text_muted)
                    .child(format!("@@ -{} +{} @@", hunk.old_start, hunk.new_start));
                for action in actions {
                    let (target, hunk) = (tab.target.clone(), hunk.clone());
                    header = header.child(
                        named(div(), format!("git-hunk-{number}-{action}"))
                            .px_2()
                            .rounded(RADIUS_S)
                            .bg(colors.control)
                            .cursor_pointer()
                            .child(match *action {
                                "stage" => "Stage",
                                "unstage" => "Unstage",
                                _ => "Discard",
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.hunk_action(&target, &hunk, action, window, cx)
                            })),
                    );
                }
                out = out.child(header);
            }
            let mark = marks.get(index).cloned().flatten();
            out = out.child(if tab.side_by_side {
                side_row(index, line, &lines, (&pairs, &marks), (added, removed), strong, colors)
            } else {
                one_row(index, line, mark, (added, removed), strong, colors)
            });
        }
        out
    }

    fn conflict_view(&self, tab: &GitTab, colors: &Theme, cx: &mut Context<Self>) -> Div {
        let text = String::from_utf8_lossy(&tab.new).into_owned();
        let places = conflicts(&text);
        let mut out = div().flex().flex_col().p_2().gap_1();
        let mut at = 0;
        for (place, conflict) in places.iter().enumerate() {
            out = out.child(
                div()
                    .text_color(colors.text_muted)
                    .child(text.get(at..conflict.range.start).unwrap_or_default().to_owned()),
            );
            at = conflict.range.end;
            let framed = named(div(), format!("git-conflict-{place}"))
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded(RADIUS_S)
                .border_1()
                .border_color(colors.accent);
            if conflict.ambiguous {
                let raw = text.get(conflict.range.clone()).unwrap_or_default().to_owned();
                out = out.child(
                    framed
                        .child(named(div(), format!("git-conflict-{place}-unclear")).child(
                            "A side holds a line \"=======\", so the sides cannot be told apart. Solve this place in the file.",
                        ))
                        .child(raw),
                );
                continue;
            }
            let mut buttons = div().flex().gap_2();
            for (take, label, id) in [
                (Take::Ours, "Take ours", "ours"),
                (Take::Theirs, "Take theirs", "theirs"),
                (Take::Both, "Take both", "both"),
            ] {
                let target = tab.target.clone();
                buttons =
                    buttons.child(
                        named(div(), format!("git-conflict-{place}-{id}"))
                            .px_2()
                            .rounded(RADIUS_S)
                            .bg(colors.control)
                            .cursor_pointer()
                            .child(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.take_conflict(&target, place, take, window, cx)
                            })),
                    );
            }
            out = out.child(
                framed
                    .child(buttons)
                    .child(div().bg(colors.hue(Hue::Green).opacity(0.13)).child(conflict.ours.clone()))
                    .child(div().bg(colors.hue(Hue::Blue).opacity(0.13)).child(conflict.theirs.clone())),
            );
        }
        out.child(div().text_color(colors.text_muted).child(text.get(at..).unwrap_or_default().to_owned()))
    }
}

/// For each line of a run of removed lines followed by added lines, the line of the other kind it pairs with.
fn pairs(lines: &[Line]) -> Vec<Option<usize>> {
    let mut pairs = vec![None; lines.len()];
    let kind_at = |at: usize| lines.get(at).map(|line| line.kind);
    let mut index = 0;
    while index < lines.len() {
        let removed_end = (index..lines.len()).find(|&at| kind_at(at) != Some('-')).unwrap_or(lines.len());
        let added_end = (removed_end..lines.len()).find(|&at| kind_at(at) != Some('+')).unwrap_or(lines.len());
        for (old, new) in (index..removed_end).zip(removed_end..added_end) {
            if let Some(slot) = pairs.get_mut(old) {
                *slot = Some(new);
            }
            if let Some(slot) = pairs.get_mut(new) {
                *slot = Some(old);
            }
        }
        index = added_end.max(index + 1);
    }
    pairs
}

/// The words of each paired line, marked where they changed.
fn word_marks(lines: &[Line], pairs: &[Option<usize>]) -> Vec<Option<Words>> {
    let mut marks = vec![None; lines.len()];
    for (old, partner) in pairs.iter().enumerate() {
        let (Some(new), Some(a)) = (partner, lines.get(old).filter(|line| line.kind == '-')) else { continue };
        let Some(b) = lines.get(*new) else { continue };
        let (left, right) = words(&a.text, &b.text);
        if let Some(slot) = marks.get_mut(old) {
            *slot = Some(left);
        }
        if let Some(slot) = marks.get_mut(*new) {
            *slot = Some(right);
        }
    }
    marks
}

fn number(value: Option<usize>, colors: &Theme) -> Div {
    div()
        .w(px(40.))
        .flex_none()
        .text_right()
        .pr_1()
        .text_size(FONT_UI_SMALLER)
        .text_color(colors.text_faint)
        .child(value.map(|number| number.to_string()).unwrap_or_default())
}

/// The text of a line; a long one wraps.
fn text_cell(text: &str, mark: Option<Words>, strong: Hsla) -> Div {
    let text = match mark {
        Some(words) => {
            let mut line = String::new();
            let mut changed = Vec::new();
            for (word, marked) in words {
                let start = line.len();
                line.push_str(&word);
                if marked {
                    changed.push((
                        start..line.len(),
                        HighlightStyle { background_color: Some(strong), ..Default::default() },
                    ));
                }
            }
            StyledText::new(line).with_highlights(changed)
        }
        None => StyledText::new(text.to_owned()),
    };
    div().flex_1().min_w_0().child(text)
}

fn one_row(
    index: usize,
    line: &Line,
    mark: Option<Words>,
    (added, removed): (Hsla, Hsla),
    (strong_added, strong_removed): (Hsla, Hsla),
    colors: &Theme,
) -> Stateful<Div> {
    let (background, strong) = match line.kind {
        '+' => (Some(added), strong_added),
        '-' => (Some(removed), strong_removed),
        _ => (None, strong_added),
    };
    named(div(), format!("git-line-{index}"))
        .flex()
        .when_some(background, |row, background| row.bg(background))
        .when(line.kind == '…', |row| row.text_color(colors.text_faint))
        .child(number(line.old, colors))
        .child(number(line.new, colors))
        .child(div().w(px(14.)).flex_none().child(line.kind.to_string()))
        .child(text_cell(&line.text, mark, strong))
}

/// A row of two columns: a removed line beside the added line it pairs with, an unchanged line on both sides.
fn side_row(
    index: usize,
    line: &Line,
    lines: &[Line],
    (pairs, marks): (&[Option<usize>], &[Option<Words>]),
    (added, removed): (Hsla, Hsla),
    (strong_added, strong_removed): (Hsla, Hsla),
    colors: &Theme,
) -> Stateful<Div> {
    let half = |line: Option<&Line>, mark: Option<Words>, background: Hsla, strong: Hsla, old: bool| {
        let cell = div().flex().flex_1().min_w_0().overflow_hidden();
        match line {
            Some(line) => cell
                .when(line.kind != ' ' && line.kind != '…', |cell| cell.bg(background))
                .child(number(if old { line.old } else { line.new }, colors))
                .child(text_cell(&line.text, mark, strong)),
            None => cell,
        }
    };
    let mark = |at: usize| marks.get(at).cloned().flatten();
    let row = named(div(), format!("git-line-{index}")).flex();
    match line.kind {
        // A removed line takes the added line its marks pair it with to its right.
        '-' => {
            let partner = pairs.get(index).copied().flatten();
            row.child(half(Some(line), mark(index), removed, strong_removed, true)).child(half(
                partner.and_then(|at| lines.get(at)),
                partner.and_then(mark),
                added,
                strong_added,
                false,
            ))
        }
        // An added line that has a partner was drawn with it.
        '+' if pairs.get(index).is_some_and(Option::is_some) => row.h(px(0.)).overflow_hidden(),
        '+' => row.child(half(None, None, removed, strong_removed, true)).child(half(
            Some(line),
            None,
            added,
            strong_added,
            false,
        )),
        _ => row
            .when(line.kind == '…', |row| row.text_color(colors.text_faint))
            .child(half(Some(line), None, removed, strong_removed, true))
            .child(half(Some(line), None, added, strong_added, false)),
    }
}

#[cfg(test)]
impl Workspace {
    /// Title, loaded, hunks, places with a conflict and the kind of every Git tab.
    pub(in super::super) fn git_tabs_for_test(&self) -> Vec<(String, bool, usize, usize, Option<ChangeKind>)> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Git(git) => {
                    let (old, new) = (String::from_utf8_lossy(&git.old), String::from_utf8_lossy(&git.new));
                    let hunks = difference(&old, &new).1.len();
                    Some((git.target.title(), git.loaded, hunks, conflicts(&new).len(), git.kind))
                }
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tab_tests.rs"]
mod tab_tests;
