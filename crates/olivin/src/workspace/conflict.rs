//! A note changed both in the editor and on disk: the two versions merge line by line, and where
//! the same lines changed on both sides the user says which version wins.

use std::collections::VecDeque;
use std::io;

use gpui::{AnyElement, BoxShadow, ClickEvent, Context, Window, div, point, prelude::*, px};
use olivin_agents::{DiffLine, diff};
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_L, RADIUS_S, theme};
use olivin_vault::VaultError;

use super::{TabWrite, Target, Workspace};
use crate::named;

/// The marker a clash puts around the note's own lines.
const MINE_MARK: &str = "<<<<<<< your edits";
/// The marker between the two sides of a clash.
const SPLIT_MARK: &str = "=======";
/// The marker that closes a clash: the lines from the file follow it.
const DISK_MARK: &str = ">>>>>>> the version on disk";

/// What became of the two versions.
#[derive(Debug)]
pub(super) enum Merge {
    /// Every change of both sides fits together, with no marker.
    Clean(String),
    /// Lines changed on both sides meet: the text marks each such place.
    Conflicted { merged: String, regions: usize },
}

/// One place where a version differs from the base: `base[start..end]` became `lines`.
#[derive(Clone, Debug)]
struct Hunk {
    start: usize,
    end: usize,
    lines: Vec<String>,
}

/// The version on disk that the user has to settle, once a save wrote the note over it.
#[derive(Debug)]
pub(super) struct Version {
    pub(super) path: VaultPath,
    /// The text the editor holds, and that the save wrote to the file.
    pub(super) mine: String,
    /// The text the file held, kept in the file recovery.
    pub(super) disk: String,
    /// Both sides with a marker around every place they clash.
    pub(super) merged: String,
    pub(super) regions: usize,
}

/// The clashes the user has not settled yet, oldest first.
#[derive(Default)]
pub(super) struct Conflict {
    pending: VecDeque<Version>,
}

/// What the user does with a clash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    /// The note's text stays, and the version from disk stays in the file recovery.
    Mine,
    /// The version from disk goes back into the file, and the note's text is kept in the recovery.
    Disk,
    /// The note holds both, marked, dirty, for the user to settle by hand.
    Both,
    /// The dialog closes and nothing else happens.
    Later,
}

/// The rows the dialog offers, in order, with the selector a test finds each by.
const CHOICES: [(Choice, &str, &str); 4] = [
    (Choice::Mine, "Keep my version", "conflict-keep-mine"),
    (Choice::Disk, "Use the version from disk", "conflict-use-disk"),
    (Choice::Both, "Keep both, with markers", "conflict-keep-both"),
    (Choice::Later, "Decide later", "conflict-cancel"),
];

impl Workspace {
    /// Writes a note, merging the file's version with the tab's when both changed since the tab read it.
    ///
    /// The file's version is kept in the file recovery before anything replaces it, so a write that
    /// cannot keep it fails and nothing is lost.
    pub(super) fn write_note(
        &self,
        path: &VaultPath,
        base: Option<&str>,
        text: &str,
        cx: &Context<Self>,
    ) -> Result<TabWrite, String> {
        let vault = self.session.vault();
        let disk = match vault.read(path) {
            Ok(disk) => disk,
            Err(VaultError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                return vault.create_new(path, text).map(|()| TabWrite::Written).map_err(|error| error.to_string());
            }
            Err(error) => return Err(error.to_string()),
        };
        if disk == text {
            return Ok(TabWrite::Unchanged);
        }
        let Some(base) = base else {
            // The tab never read this file, so whatever is there is the other side.
            self.recovery.protect_outside_version(path, &disk, cx)?;
            vault.replace(path, &disk, text).map_err(|error| error.to_string())?;
            return Ok(TabWrite::Protected);
        };
        if disk == base {
            // Only the tab changed: its text is the whole change.
            vault.replace(path, &disk, text).map_err(|error| error.to_string())?;
            return Ok(TabWrite::Written);
        }
        // Both sides changed since the tab read the file. Keep the version on disk, then write
        // everything that merges of the two.
        let (kept, conflict) = match merge(base, text, &disk) {
            Merge::Clean(merged) if merged != text => (Some(merged), None),
            Merge::Clean(_) => (None, None),
            Merge::Conflicted { merged, regions } => (None, Some((merged, regions))),
        };
        self.recovery.protect_outside_version(path, &disk, cx)?;
        vault.replace(path, &disk, kept.as_deref().unwrap_or(text)).map_err(|error| error.to_string())?;
        Ok(match (kept, conflict) {
            (Some(merged), _) => TabWrite::Merged(merged),
            (None, Some((merged, regions))) => {
                TabWrite::Conflicted(Version { path: path.clone(), mine: text.to_owned(), disk, merged, regions })
            }
            (None, None) => TabWrite::Protected,
        })
    }

    /// A save left a clash for the user: keep it until the dialog settles it.
    pub(super) fn queue_conflict(&mut self, version: Version, cx: &mut Context<Self>) {
        self.conflict.pending.push_back(version);
        cx.notify();
    }

    /// The dialog that settles the oldest clash, while one waits.
    pub(super) fn conflict_element(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let version = self.conflict.pending.front()?;
        let colors = theme(cx).clone();
        let width = f32::from(window.viewport_size().width - px(32.)).min(520.);
        let name = version.path.file_name();
        let places = match version.regions {
            1 => "one place".to_owned(),
            regions => format!("{regions} places"),
        };
        let rows: Vec<AnyElement> = CHOICES
            .iter()
            .map(|(choice, label, id)| {
                let (choice, hover) = (*choice, colors.surface_hover);
                named(div().h(px(32.)).px(px(8.)).flex().items_center().rounded(RADIUS_S).cursor_pointer(), *id)
                    .hover(move |row| row.bg(hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.resolve_conflict(choice, cx)))
                    .child(*label)
                    .into_any_element()
            })
            .collect();
        let detail = format!(
            "Your edits to {name} overlap changes on disk in {places}. Olivine saved your edits and kept the previous file in recovery."
        );
        Some(
            div()
                .absolute()
                .inset_0()
                .child(div().absolute().inset_0().bg(colors.scrim).occlude())
                .child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(
                        named(
                            div()
                                .flex()
                                .flex_col()
                                .w(px(width))
                                .overflow_hidden()
                                .bg(colors.background)
                                .text_color(colors.text)
                                .text_size(FONT_UI_SMALL)
                                .border_1()
                                .border_color(colors.border)
                                .rounded(RADIUS_L)
                                .shadow(vec![BoxShadow {
                                    color: colors.shadow,
                                    offset: point(px(0.), px(8.)),
                                    blur_radius: px(24.),
                                    spread_radius: px(0.),
                                }]),
                            "conflict-dialog",
                        )
                        .child(div().px(px(12.)).pt_2().text_size(FONT_UI_MEDIUM).child("Both versions changed"))
                        .child(named(
                            div().px(px(12.)).py_1().text_color(colors.text_muted).child(detail),
                            "conflict-detail",
                        ))
                        .child(
                            div()
                                .px(px(12.))
                                .pb_1()
                                .text_size(FONT_UI_SMALLER)
                                .text_color(colors.text_faint)
                                .child("The version from disk is in the file recovery until you choose."),
                        )
                        .child(named(div().px(px(8.)).pb_1().flex().flex_col(), "conflict-choices").children(rows)),
                    ),
                )
                .into_any_element(),
        )
    }

    /// Settles the oldest clash the way the user chose.
    fn resolve_conflict(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let Some(version) = self.conflict.pending.pop_front() else { return };
        cx.notify();
        // A newly typed edit may still be waiting for autosave when the user clicks a choice.
        if matches!(choice, Choice::Disk | Choice::Both)
            && self.note_memory(&version.path, cx).is_some_and(|text| text != version.mine)
        {
            self.report("The note has newer edits. The previous version is in file recovery.", cx);
            return;
        }
        match choice {
            Choice::Mine => {
                let name = version.path.file_name();
                self.report(format!("{name}: your version is kept; the version from disk is in the file recovery"), cx);
            }
            Choice::Disk => self.use_disk_version(version, cx),
            Choice::Both => self.keep_both_versions(version, cx),
            Choice::Later => {}
        }
    }

    /// Puts the version from the file back, keeping the note's text in the recovery.
    fn use_disk_version(&mut self, version: Version, cx: &mut Context<Self>) {
        let name = version.path.file_name();
        let disk = match self.session.vault().read(&version.path) {
            Ok(disk) => disk,
            Err(error) => {
                self.report(format!("{name}: cannot read the version on disk: {error}"), cx);
                return;
            }
        };
        if disk != version.mine {
            self.report(format!("{name} changed on disk again; nothing was written"), cx);
            return;
        }
        // The note's text goes to the file first, so keep it before it goes.
        if let Err(error) = self.recovery.protect_outside_version(&version.path, &disk, cx) {
            self.report(format!("{name}: {error}"), cx);
            return;
        }
        if let Err(error) = self.session.vault().replace(&version.path, &disk, &version.disk) {
            self.report(format!("{name}: cannot put the version from disk back: {error}"), cx);
            return;
        }
        let target = Target::File(version.path.clone());
        self.reload_note_copies(&version.path, &version.disk, cx);
        self.set_save_base(&target, version.disk.as_str());
        self.update_save_state(&target, |save| save.saved(true));
        self.saved_document(version.path.clone(), version.disk, TabWrite::Written, cx);
        self.report(format!("Restored {name}. Your version is in file recovery."), cx);
    }

    /// Puts both versions in the note, marked, and leaves it dirty so that the user saves what they settle.
    fn keep_both_versions(&mut self, version: Version, cx: &mut Context<Self>) {
        let name = version.path.file_name();
        let disk = match self.session.vault().read(&version.path) {
            Ok(disk) => disk,
            Err(error) => {
                self.report(format!("{name}: cannot read the version on disk: {error}"), cx);
                return;
            }
        };
        if disk != version.mine {
            self.report(format!("{name} changed on disk again; nothing was written"), cx);
            return;
        }
        self.reload_note_copies(&version.path, &version.merged, cx);
        let target = Target::File(version.path.clone());
        if let Some(index) = self.index_of(&target) {
            self.edited(index, cx);
        }
        self.report(format!("{name}: both versions are in the note, marked; save it once you have settled them"), cx);
    }
}

/// The changes that turn `base` into `text`, in the order they appear in `base`.
fn hunks(base: &str, text: &str) -> Vec<Hunk> {
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut at = 0usize;
    for line in diff(base, text, usize::MAX) {
        match line {
            DiffLine::Same(_) => at += 1,
            DiffLine::Removed(_) => {
                match hunks.last_mut() {
                    Some(hunk) if hunk.end == at => hunk.end = at + 1,
                    _ => hunks.push(Hunk { start: at, end: at + 1, lines: Vec::new() }),
                }
                at += 1;
            }
            DiffLine::Added(line) => match hunks.last_mut() {
                Some(hunk) if hunk.end == at => hunk.lines.push(line),
                _ => hunks.push(Hunk { start: at, end: at, lines: vec![line] }),
            },
            DiffLine::Gap(gap) => at += gap,
        }
    }
    hunks
}

/// Both versions merged: every change of either side kept, and a marker where they clash.
pub(super) fn merge(base: &str, mine: &str, theirs: &str) -> Merge {
    let base_lines: Vec<&str> = base.lines().collect();
    let mine_hunks = hunks(base, mine);
    let theirs_hunks = hunks(base, theirs);
    let mut out: Vec<String> = Vec::new();
    let mut regions = 0usize;
    let mut at = 0usize;
    let (mut mine_at, mut theirs_at) = (0usize, 0usize);
    loop {
        let next = match (mine_hunks.get(mine_at), theirs_hunks.get(theirs_at)) {
            (Some(ours), Some(others)) => Some(ours.start.min(others.start)),
            (Some(ours), None) => Some(ours.start),
            (None, Some(others)) => Some(others.start),
            (None, None) => None,
        };
        let Some(start) = next else { break };
        copy(&mut out, &base_lines, at, start);
        // The changes that begin where this place begins, then everything either side changed inside
        // it, up to the next line neither side touched.
        let mut end = start;
        let mut ours: Vec<Hunk> = Vec::new();
        let mut others: Vec<Hunk> = Vec::new();
        while let Some(hunk) = mine_hunks.get(mine_at).filter(|hunk| hunk.start == start) {
            end = end.max(hunk.end);
            ours.push(hunk.clone());
            mine_at += 1;
        }
        while let Some(hunk) = theirs_hunks.get(theirs_at).filter(|hunk| hunk.start == start) {
            end = end.max(hunk.end);
            others.push(hunk.clone());
            theirs_at += 1;
        }
        loop {
            let mut grew = false;
            // Strictly inside: an edit that starts where this one ends is a place of its own.
            while let Some(hunk) = mine_hunks.get(mine_at).filter(|hunk| hunk.start < end) {
                end = end.max(hunk.end);
                ours.push(hunk.clone());
                mine_at += 1;
                grew = true;
            }
            while let Some(hunk) = theirs_hunks.get(theirs_at).filter(|hunk| hunk.start < end) {
                end = end.max(hunk.end);
                others.push(hunk.clone());
                theirs_at += 1;
                grew = true;
            }
            if !grew {
                break;
            }
        }
        match (ours.is_empty(), others.is_empty()) {
            (false, true) => out.extend(applied(&base_lines, &ours, start, end)),
            (true, false) => out.extend(applied(&base_lines, &others, start, end)),
            (false, false) => {
                let ours = applied(&base_lines, &ours, start, end);
                let others = applied(&base_lines, &others, start, end);
                if ours == others {
                    // The same change on both sides: once is enough.
                    out.extend(ours);
                } else {
                    regions += 1;
                    out.push(MINE_MARK.to_owned());
                    out.extend(ours);
                    out.push(SPLIT_MARK.to_owned());
                    out.extend(others);
                    out.push(DISK_MARK.to_owned());
                }
            }
            (true, true) => {}
        }
        at = end;
    }
    copy(&mut out, &base_lines, at, base_lines.len());
    let newline = newline_of(mine).or_else(|| newline_of(base)).unwrap_or("\n");
    let trailing =
        if mine.ends_with('\n') == base.ends_with('\n') { theirs.ends_with('\n') } else { mine.ends_with('\n') };
    let mut text = out.join(newline);
    if trailing && !out.is_empty() {
        text.push_str(newline);
    }
    if regions == 0 { Merge::Clean(text) } else { Merge::Conflicted { merged: text, regions } }
}

/// Copies the base lines of `base[from..to]` into `out`.
fn copy(out: &mut Vec<String>, base: &[&str], from: usize, to: usize) {
    if let Some(slice) = base.get(from..to) {
        out.extend(slice.iter().map(|line| (*line).to_owned()));
    }
}

/// The lines one side's changes give, over the base lines `base[start..end]`.
fn applied(base: &[&str], hunks: &[Hunk], start: usize, end: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = start;
    for hunk in hunks {
        copy(&mut out, base, at, hunk.start);
        out.extend(hunk.lines.iter().cloned());
        at = hunk.end;
    }
    copy(&mut out, base, at, end);
    out
}

/// The line ending a text uses, when it has a line at all.
fn newline_of(text: &str) -> Option<&'static str> {
    if text.contains("\r\n") {
        Some("\r\n")
    } else if text.contains('\n') {
        Some("\n")
    } else {
        None
    }
}

#[cfg(test)]
impl Workspace {
    /// The clash the dialog is asking about: its note, and how many places clash.
    pub(crate) fn conflict_for_test(&self) -> Option<(String, usize)> {
        let version = self.conflict.pending.front()?;
        Some((version.path.to_string(), version.regions))
    }

    /// The clash the dialog is asking about: the note's text, the file's, and both marked.
    pub(crate) fn conflict_versions_for_test(&self) -> Option<(String, String, String)> {
        let version = self.conflict.pending.front()?;
        Some((version.mine.clone(), version.disk.clone(), version.merged.clone()))
    }
}
