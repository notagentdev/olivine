//! Changing the PDF file itself: the write that keeps the old bytes, the version in file recovery, undo and redo
//! while the tab is open, and the links of the vault that follow a page that moved or left.
//!
//! The reader never writes. It sends [`PdfEvent::Change`](olivin_pdf_view::PdfEvent) or a
//! [`FileRequest`](olivin_pdf_view::FileRequest), and this module does the rest: the change is applied to the bytes
//! the reader shows — not to whatever another program may have put on disk since —, the old bytes go to file recovery
//! before the first change of the session, the new bytes are opened again by the engine with the expected number of
//! pages, and the file is only written when it is still the one the reader read.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use gpui::{Context, Entity, PathPromptOptions, PromptLevel, Window};
use olivin_canvas::{CanvasDoc, NodeType};
use olivin_core::{FileKind, Link, LinkKind, VaultPath};
use olivin_markdown::{destination_ranges, parse};
use olivin_pdf::engine::{Document, OpenError};
use olivin_pdf::links::{Fragment, escape_path, is_address, parse_link};
use olivin_pdf::model::{Destination, PdfRect};
use olivin_pdf::text::PageText;
use olivin_pdf_edit::Change as PdfChange;
use olivin_pdf_edit::Moved;
use olivin_pdf_edit::Target;
use olivin_pdf_view::{FileRequest, LinkPlace};
use olivin_vault::VaultEvent;

use super::Workspace;
use crate::session::Change;
use crate::workspace::file_view::FileView;

#[cfg(test)]
#[path = "pdf_edit_tests.rs"]
mod tests;

impl Workspace {
    /// A row of the reader changed the file: write it, or say why it is not written.
    pub(super) fn pdf_change(
        &mut self,
        file: &Entity<FileView>,
        change: PdfChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.pdf_change_or_ask(file, change, window, cx) {
            self.report(error, cx);
        }
    }

    /// "Paste link here": writes the copied link, or says why it cannot.
    pub(super) fn pdf_paste_link(
        &mut self,
        file: &Entity<FileView>,
        at: LinkPlace,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.pdf_link_target(file, text, cx) {
            Ok(target) => {
                let change = match at {
                    LinkPlace::Existing(link) => PdfChange::SetLinkTarget { link, target },
                    LinkPlace::New(areas) => {
                        let mut links: Vec<_> = areas
                            .into_iter()
                            .map(|(page, rects)| PdfChange::AddLink { page, rects, target: target.clone() })
                            .collect();
                        let one = (links.len() == 1).then(|| links.pop()).flatten();
                        one.unwrap_or(PdfChange::Together(links))
                    }
                };
                self.pdf_change(file, change, window, cx);
            }
            Err(error) => self.report(error, cx),
        }
    }

    /// The target in a PDF of a copied link: an address, a place of this file, or another file of the vault by its
    /// path from the folder of this one.
    fn pdf_link_target(
        &mut self,
        file: &Entity<FileView>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<Target, String> {
        let (name, fragment) = parse_link(text).ok_or("The clipboard holds no link")?;
        if is_address(&name) {
            return Ok(Target::Uri(name));
        }
        let path = file.read(cx).path.clone();
        let found = self.session.index().resolve(&name, &path).cloned();
        let found = found.ok_or_else(|| format!("No file of this vault is “{name}”"))?;
        let page = fragment.page.map(|page| page.saturating_sub(1));
        let passage = fragment.selection.is_some() || fragment.rect.is_some() || fragment.annotation.is_some();
        if found == path {
            let mut destination =
                fragment.destination().unwrap_or(Destination { page: 0, left: None, top: None, zoom: None });
            if passage {
                let password = self.pdf_password(file, cx);
                let shown = self.pdf_current(file, cx)?;
                let document =
                    Document::open(shown, password.as_deref()).map_err(|error| self.cannot_open(&path, &error))?;
                if let Some((left, top)) = corner(&document, destination.page, &fragment) {
                    destination = Destination { left: Some(left), top: Some(top), ..destination };
                }
            }
            return Ok(Target::Page(destination));
        }
        // A place in another file is written in that file's own coordinates.
        let at = match page {
            Some(page) if passage => {
                let document =
                    Document::open(self.read_pdf(&found)?, None).map_err(|error| self.cannot_open(&found, &error))?;
                let space = document.page_space(page);
                corner(&document, page, &fragment).zip(space).map(|((x, y), space)| space.to_pdf(x, y))
            }
            _ => None,
        };
        Ok(Target::File { path: from_folder_of(&path, &found), page, at })
    }

    /// Asks about a signed file the first time, then writes.
    fn pdf_change_or_ask(
        &mut self,
        file: &Entity<FileView>,
        change: PdfChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let path = file.read(cx).path.clone();
        let password = self.pdf_password(file, cx);
        let shown = self.pdf_current(file, cx)?;
        let signed = Document::open(shown.clone(), password.as_deref())
            .map_err(|error| self.cannot_open(&path, &error))?
            .signed();
        let asked = self.pdf.edits.start(&path, &shown).asked;
        if asked || !signed {
            return self.pdf_write(file, &change, cx);
        }
        // A signed file is changed only after a yes.
        let answers = window.prompt(
            PromptLevel::Warning,
            "This PDF is signed",
            Some("Changing it breaks the signature. Change it?"),
            &["Cancel", "Change it"],
            cx,
        );
        let file = file.clone();
        let workspace = cx.weak_entity();
        cx.spawn(async move |_: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            if matches!(answers.await, Ok(1)) {
                workspace
                    .update(cx, |this, cx| {
                        let path = file.read(cx).path.clone();
                        if let Some(version) = this.pdf.edits.keep(&path) {
                            version.asked = true;
                        }
                        if let Err(error) = this.pdf_write(&file, &change, cx) {
                            this.report(error, cx);
                        }
                    })
                    .ok();
            }
        })
        .detach();
        Ok(())
    }

    /// Writes one change: keep the old version, write, check, follow the links, reload the tabs.
    fn pdf_write(&mut self, file: &Entity<FileView>, change: &PdfChange, cx: &mut Context<Self>) -> Result<(), String> {
        let path = file.read(cx).path.clone();
        let password = self.pdf_password(file, cx);
        let password = password.as_deref();
        let shown = self.pdf_current(file, cx)?;
        let pages =
            Document::open(shown.clone(), password).map_err(|error| self.cannot_open(&path, &error))?.page_count();
        let expected = self.expected_pages(change, pages)?;
        let saved = olivin_pdf_edit::apply(&shown, password, change)
            .map_err(|error| format!("{path} is not changed: {error}"))?;
        olivin_pdf_edit::check(&saved.bytes, password, expected)
            .map_err(|error| format!("{path} is not written: {error}"))?;
        let leaving = match saved.extracted.as_ref() {
            Some(new) => {
                let count = saved.pages.iter().filter(|moved| matches!(moved, Moved::Extracted(_))).count();
                olivin_pdf_edit::check(new, password, count)
                    .map_err(|error| format!("{path} is not written: {error}"))?;
                Some(new.clone())
            }
            None => None,
        };
        // Text that is open in a tab and not saved yet is written first: the notes about to be changed are read from
        // disk, and the user's text must not be lost. When it cannot be saved, nothing is changed at all.
        if !self.save_before_leaving(cx) {
            return Err(format!("{path} is not changed: there is text that cannot be saved"));
        }
        // The old version goes to file recovery before the first change of this session. When it cannot be kept, the
        // file is not changed either.
        if !self.pdf.edits.version(&path).is_some_and(|version| version.kept) {
            self.recovery.keep_bytes(&path, &shown, cx)?;
        }
        // A file that changed since the reader read it is never overwritten.
        if self.read_pdf(&path)? != shown {
            self.pdf.edits.forget(&path);
            self.reload_file_tabs(&path, cx);
            return Err(format!("{path} was changed by another program: nothing is written"));
        }
        // The new file of an extraction is made only now: a change that is refused above leaves no stray file.
        let extracted = match leaving {
            Some(bytes) => Some(self.pdf_extract_file(&path, &saved.pages, &bytes)?),
            None => None,
        };
        if let Err(error) = self.session.vault().write_bytes(&path, &saved.bytes) {
            if let Some(made) = extracted.as_ref() {
                let _ = std::fs::remove_file(made.to_fs(self.session.vault().root()));
            }
            return Err(format!("Cannot write {path}: {error}"));
        }
        let mut change = self.session.apply(&VaultEvent::Changed(path.clone())).unwrap_or_default();
        if let Some(extracted) = extracted.as_ref()
            && let Ok(more) = self.session.apply(&VaultEvent::Changed(extracted.clone()))
        {
            merge(&mut change, more);
        }
        let skip = HashSet::new();
        let (notes, failed) = self.pdf_relink(&path, &saved.pages, extracted.as_ref(), &skip, &mut change);
        if let Some(version) = self.pdf.edits.keep(&path) {
            version.kept = true;
            version.seen = saved.bytes.clone();
            let step = Step { bytes: shown, notes: notes.clone(), moves: saved.pages, extracted };
            version.undo.push(step);
            version.redo.clear();
        }
        // Every tab follows, whatever happened to the notes: the file under it is the new one now.
        self.reload_file_tabs(&path, cx);
        for note in &notes {
            self.reload_note(&note.path, cx);
        }
        self.changed(change, cx);
        if let Some(first) = failed.first() {
            self.report(format!("{} notes and whiteboards could not be updated: {first}", failed.len()), cx);
        }
        Ok(())
    }

    /// The bytes a change is applied to: the file on disk, when it is what the reader of this tab shows or what
    /// Olivine wrote last (the reader may still be loading that). Anything else was written by another program, and
    /// the page and annotation numbers of the reader do not belong to it.
    fn pdf_current(&mut self, file: &Entity<FileView>, cx: &mut Context<Self>) -> Result<Vec<u8>, String> {
        let path = file.read(cx).path.clone();
        let Some(reader) = file.read(cx).pdf() else {
            return Err(format!("Open {path} again before changing it"));
        };
        let disk = self.read_pdf(&path)?;
        if self.pdf.edits.version(&path).is_some_and(|version| version.seen == disk) {
            return Ok(disk);
        }
        let source = reader.read(cx).source();
        if source.is_empty() {
            return Err(format!("{path} is still opening: change it in a moment"));
        }
        if source == disk {
            return Ok(disk);
        }
        self.pdf.edits.forget(&path);
        self.reload_file_tabs(&path, cx);
        Err(format!("{path} was changed by another program: open it again before changing it"))
    }

    /// The password the user typed for the open file.
    fn pdf_password(&self, file: &Entity<FileView>, cx: &Context<Self>) -> Option<String> {
        file.read(cx).pdf().and_then(|reader| reader.read(cx).password().map(str::to_owned))
    }

    /// A note of the vault the change rewrote: its text before and after, for undo and redo.
    fn reload_note(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        self.disk_event(path, cx);
        self.reload_file_tabs(path, cx);
    }

    /// The number of pages the changed file must have.
    fn expected_pages(&self, change: &PdfChange, pages: usize) -> Result<usize, String> {
        Ok(match change {
            PdfChange::InsertBlankPage { .. } => pages + 1,
            PdfChange::DeletePages { pages: gone } | PdfChange::ExtractPages { pages: gone } => {
                pages.saturating_sub(gone.len())
            }
            PdfChange::InsertPages { bytes, .. } | PdfChange::AppendFile { bytes } => {
                let inserted = Document::open(bytes.clone(), None)
                    .map_err(|error| format!("Cannot read the PDF to insert: {error:?}"))?;
                pages + inserted.page_count()
            }
            _ => pages,
        })
    }

    /// The new file that an extraction makes: beside the PDF, with a name that is not taken.
    fn pdf_extract_file(&mut self, source: &VaultPath, moves: &[Moved], bytes: &[u8]) -> Result<VaultPath, String> {
        let mut numbers: Vec<usize> = moves
            .iter()
            .enumerate()
            .filter_map(|(page, moved)| matches!(moved, Moved::Extracted(_)).then_some(page + 1))
            .collect();
        numbers.sort_unstable();
        let pages = match numbers.as_slice() {
            [] => "1".to_owned(),
            [one] => one.to_string(),
            _ => match (numbers.first(), numbers.last()) {
                (Some(first), Some(last)) => format!("{first}-{last}"),
                _ => "1".to_owned(),
            },
        };
        let name = format!("{}-pages-{pages}.pdf", source.stem());
        let vault = self.session.vault();
        let mut attempt = 0;
        loop {
            let name = match attempt {
                0 => name.clone(),
                n => format!("{name}-{n}.pdf").replace(".pdf-", "-"),
            };
            attempt += 1;
            let Some(path) = source.parent().map_or_else(|| VaultPath::new(&name), |folder| folder.join(&name)) else {
                return Err(format!("Cannot make a new file for the pages of {source}: {name} is not a path"));
            };
            if std::fs::metadata(path.to_fs(vault.root())).is_ok() {
                continue;
            }
            match vault.create_new_bytes(&path, bytes) {
                Ok(()) => return Ok(path),
                Err(_) if std::fs::metadata(path.to_fs(vault.root())).is_ok() => continue,
                Err(error) => return Err(format!("Cannot write {path}: {error}")),
            }
        }
    }

    /// Rewrites every link of the vault that points at a page which moved, and returns the notes it changed with the
    /// notes it could not write. A link to a page that left for a new file points at that file, with its new page
    /// number, in the same step. A whiteboard is taken along: the page of a PDF card and the links of its text cards.
    /// Nothing is read when no page moved; the files of `skip` have their text already.
    fn pdf_relink(
        &mut self,
        path: &VaultPath,
        moves: &[Moved],
        extracted: Option<&VaultPath>,
        skip: &HashSet<VaultPath>,
        change: &mut Change,
    ) -> (Vec<NoteEdit>, Vec<VaultPath>) {
        let mut notes = Vec::new();
        let mut failed = Vec::new();
        if moves.iter().enumerate().all(|(page, moved)| *moved == Moved::To(page)) {
            return (notes, failed);
        }
        let mut planned = self.planned_note_links(path, moves, extracted, skip, &mut failed);
        planned.extend(self.planned_board_links(path, moves, extracted, skip, &mut failed));
        for (source, old, new) in planned {
            if old == new {
                continue;
            }
            match self.session.vault().write(&source, &new) {
                Ok(()) => {}
                Err(_) => {
                    failed.push(source);
                    continue;
                }
            }
            if let Ok(more) = self.session.apply(&VaultEvent::Changed(source.clone())) {
                merge(change, more);
            }
            notes.push(NoteEdit { path: source, before: old, after: new });
        }
        (notes, failed)
    }

    /// The notes that link to a page of `path` which moved, with the text each has now and the text it must have. A
    /// note that cannot be read, or has a link that cannot be rewritten, is named in `failed`.
    fn planned_note_links(
        &self,
        path: &VaultPath,
        moves: &[Moved],
        extracted: Option<&VaultPath>,
        skip: &HashSet<VaultPath>,
        failed: &mut Vec<VaultPath>,
    ) -> Vec<(VaultPath, String, String)> {
        let mut planned = Vec::new();
        let index = self.session.index();
        let vault = self.session.vault();
        for source in index.backlinks(path) {
            if skip.contains(source) {
                continue;
            }
            let source = source.clone();
            let Ok(text) = vault.read(&source) else {
                failed.push(source);
                continue;
            };
            let (edits, lost) = self.page_edits(&text, &source, index.links(&source), path, moves, extracted);
            if lost {
                failed.push(source.clone());
            }
            if edits.is_empty() {
                continue;
            }
            match splice(&text, edits) {
                Some(new) => planned.push((source, text, new)),
                None => failed.push(source),
            }
        }
        planned
    }

    /// The whiteboards that hold a page of `path` which moved, with the text each has now and the text it must have: a
    /// PDF card keeps its page in the `subpath` of its file, and the Markdown of a text card holds links. A whiteboard
    /// that cannot be read or written, and names the file, is named in `failed`.
    fn planned_board_links(
        &self,
        path: &VaultPath,
        moves: &[Moved],
        extracted: Option<&VaultPath>,
        skip: &HashSet<VaultPath>,
        failed: &mut Vec<VaultPath>,
    ) -> Vec<(VaultPath, String, String)> {
        let mut planned = Vec::new();
        let vault = self.session.vault();
        let names = [path.file_name().to_owned(), escape_path(path.file_name())];
        for entry in self.session.entries() {
            if entry.is_dir || entry.path.kind() != FileKind::Canvas || skip.contains(&entry.path) {
                continue;
            }
            let source = &entry.path;
            let text = vault.read(source);
            let doc = text.as_ref().ok().map(|text| CanvasDoc::from_json(text));
            let (Ok(text), Some(Ok(mut doc))) = (text, doc) else {
                let could = vault.read_bytes(source).map_or(true, |bytes| {
                    let text = String::from_utf8_lossy(&bytes);
                    names.iter().any(|name| text.contains(name.as_str()))
                });
                if could {
                    failed.push(source.clone());
                }
                continue;
            };
            let mut changed = 0;
            for node in &mut doc.nodes {
                match node.kind {
                    NodeType::File => {
                        let Some(file) = node.file.clone() else { continue };
                        if !self.links_to(&file, source, path) {
                            continue;
                        }
                        let Some(subpath) = node.subpath.clone() else { continue };
                        let bare = subpath.trim_start_matches('#');
                        let Some(page) = Fragment::parse(bare).page else { continue };
                        let Some(moved) = moves.get(page.saturating_sub(1)) else { continue };
                        let mut touched = false;
                        let new = match moved {
                            Moved::To(to) => with_page(bare, to + 1),
                            Moved::Extracted(to) => match extracted {
                                Some(extracted) => {
                                    // A page that keeps its number still leaves for another file.
                                    if node.file.as_deref() != Some(extracted.as_str()) {
                                        node.file = Some(extracted.as_str().to_owned());
                                        touched = true;
                                    }
                                    with_page(bare, to + 1)
                                }
                                None => without_page(bare),
                            },
                            Moved::Gone => without_page(bare),
                        };
                        if new != bare {
                            node.subpath = (!new.is_empty()).then(|| format!("#{new}"));
                            touched = true;
                        }
                        if touched {
                            changed += 1;
                        }
                    }
                    NodeType::Text => {
                        let Some(card) = node.text.clone() else { continue };
                        let (edits, lost) = self.page_edits(&card, source, &parse(&card).links, path, moves, extracted);
                        if lost {
                            failed.push(source.clone());
                        }
                        if edits.is_empty() {
                            continue;
                        }
                        match splice(&card, edits) {
                            Some(new) => {
                                node.text = Some(new);
                                changed += 1;
                            }
                            None => failed.push(source.clone()),
                        }
                    }
                    _ => {}
                }
            }
            if changed == 0 {
                continue;
            }
            match doc.to_json() {
                Ok(new) => planned.push((source.clone(), text, new)),
                Err(_) => failed.push(source.clone()),
            }
        }
        planned
    }

    /// The edits that move the `page=` of every link of `text` that points at `path`, for a text in `source`, and
    /// whether one of those links cannot be rewritten. Where a link's parts stand comes from the parser.
    fn page_edits(
        &self,
        text: &str,
        source: &VaultPath,
        links: &[Link],
        path: &VaultPath,
        moves: &[Moved],
        extracted: Option<&VaultPath>,
    ) -> (Vec<(Range<usize>, String)>, bool) {
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        let mut lost = false;
        for link in links {
            if !self.links_to(&link.target, source, path) || link.heading.is_none() {
                continue;
            }
            let parts = destination_ranges(text, link)
                .and_then(|(target, heading)| Some((target, heading.clone()?, text.get(heading?)?)));
            let Some((target, at, heading)) = parts else {
                lost = true;
                continue;
            };
            let Some(page) = Fragment::parse(heading).page else { continue };
            let Some(moved) = moves.get(page.saturating_sub(1)) else { continue };
            let new = match moved {
                Moved::To(to) | Moved::Extracted(to) => with_page(heading, to + 1),
                Moved::Gone => without_page(heading),
            };
            if let (Moved::Extracted(_), Some(extracted)) = (moved, extracted) {
                match self.written_target(text, link, &target, extracted, source) {
                    Some(written) => edits.push((target, written)),
                    None => {
                        lost = true;
                        continue;
                    }
                }
            }
            if new != heading {
                edits.push((with_hash(text, at, &new), new));
            }
        }
        (edits, lost)
    }

    /// The target of `link` when it goes to `file`, in the form the link is written in. `None` when that form cannot
    /// hold the name.
    fn written_target(
        &self,
        text: &str,
        link: &Link,
        target: &Range<usize>,
        file: &VaultPath,
        source: &VaultPath,
    ) -> Option<String> {
        let name = self.session.index().link_text(file, source);
        let angled = text.get(..target.start).is_some_and(|before| before.ends_with('<'));
        match link.kind {
            LinkKind::Wiki => (!name.contains(['#', '|', '[', ']'])).then_some(name),
            LinkKind::Markdown if angled => (!name.contains(['<', '>', '#'])).then_some(name),
            LinkKind::Markdown => Some(escape_path(&name)),
        }
    }

    /// Whether `target`, written in `source`, is `path`. A whiteboard's card is not a note, so a target the index does
    /// not know is compared as it is written.
    fn links_to(&self, target: &str, source: &VaultPath, path: &VaultPath) -> bool {
        match self.session.index().resolve(target, source) {
            Some(found) => found == path,
            None => VaultPath::new(target).as_ref() == Some(path),
        }
    }

    fn read_pdf(&self, path: &VaultPath) -> Result<Vec<u8>, String> {
        self.session.vault().read_bytes(path).map_err(|error| format!("Cannot read {path}: {error}"))
    }

    fn cannot_open(&self, path: &VaultPath, error: &OpenError) -> String {
        match error {
            OpenError::Encrypted => {
                format!("{path} is encrypted: it can be read, but it is not changed, and it stays as it is")
            }
            OpenError::Damaged(reason) => format!("Cannot change {path}: {reason}"),
        }
    }

    /// A row of the reader needs the bytes of another PDF: ask for the file, then write the change.
    pub(super) fn pdf_pick(
        &mut self,
        file: &Entity<FileView>,
        request: FileRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a PDF".into()),
        });
        let file = file.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update_in(cx, |this, window, cx| this.pdf_picked(&file, request, &path, window, cx)).ok();
        })
        .detach();
    }

    /// The file the user chose for an insertion: the same way through the check and the question as every other
    /// change of the file.
    pub(super) fn pdf_picked(
        &mut self,
        file: &Entity<FileView>,
        request: FileRequest,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => return self.report(format!("Cannot read {}: {error}", path.display()), cx),
        };
        if let Err(error) = Document::open(bytes.clone(), None) {
            return self.report(format!("{} cannot be read as a PDF: {error:?}", path.display()), cx);
        }
        let change = match request {
            FileRequest::InsertPages { at } => PdfChange::InsertPages { at, bytes },
            FileRequest::Append => PdfChange::AppendFile { bytes },
        };
        self.pdf_change(file, change, window, cx);
    }

    /// Takes back the last change of the PDF in the active tab, the links of the notes with it.
    pub(super) fn pdf_undo(&mut self, cx: &mut Context<Self>) {
        self.pdf_step(true, cx);
    }

    /// Makes the change that was taken back again.
    pub(super) fn pdf_redo(&mut self, cx: &mut Context<Self>) {
        self.pdf_step(false, cx);
    }

    fn pdf_step(&mut self, undo: bool, cx: &mut Context<Self>) {
        let Some(file) = self.active_pdf_file().cloned() else {
            self.report("Open a PDF to undo a change of the file", cx);
            return;
        };
        let path = file.read(cx).path.clone();
        let password = self.pdf_password(&file, cx);
        let shown = match self.pdf_current(&file, cx) {
            Ok(shown) => shown,
            Err(error) => return self.report(error, cx),
        };
        // A tab that loaded the file again starts its own history: what was undone before is gone with the old file.
        let step = self.pdf.edits.start(&path, &shown);
        let step = if undo { step.undo.last().cloned() } else { step.redo.last().cloned() };
        let Some(step) = step else {
            self.report(if undo { "Nothing to undo in this PDF" } else { "Nothing to redo in this PDF" }, cx);
            return;
        };
        if !self.save_before_leaving(cx) {
            return self.report(format!("{path} is not changed: there is text that cannot be saved"), cx);
        }
        if let Err(error) = Document::open(step.bytes.clone(), password.as_deref()) {
            return self.report(format!("{path} is not written: {error:?}"), cx);
        }
        match self.read_pdf(&path) {
            Ok(current) if current == shown => {}
            Ok(_) => {
                self.pdf.edits.forget(&path);
                self.reload_file_tabs(&path, cx);
                return self.report(format!("{path} was changed by another program: nothing is written"), cx);
            }
            Err(error) => return self.report(error, cx),
        }
        if let Err(error) = self.session.vault().write_bytes(&path, &step.bytes) {
            return self.report(format!("Cannot write {path}: {error}"), cx);
        }
        let mut change = self.session.apply(&VaultEvent::Changed(path.clone())).unwrap_or_default();
        let (notes, failed) = self.pdf_step_notes(&path, &step, undo, &mut change);
        if let Some(version) = self.pdf.edits.keep(&path) {
            version.seen = step.bytes.clone();
            let step = Step { bytes: shown, ..step };
            if undo {
                version.undo.pop();
                version.redo.push(step);
            } else {
                version.redo.pop();
                version.undo.push(step);
            }
        }
        self.reload_file_tabs(&path, cx);
        for note in &notes {
            self.reload_note(note, cx);
        }
        self.changed(change, cx);
        if let Some(first) = failed.first() {
            self.report(format!("{} notes and whiteboards could not be updated: {first}", failed.len()), cx);
        }
    }

    /// Moves the links back (`undo`) or forward again: a note that is as the step left it gets its old text back,
    /// and every other link to a page of the file, written since, moves with its page. Returns the files it changed
    /// and the ones it could not.
    fn pdf_step_notes(
        &mut self,
        path: &VaultPath,
        step: &Step,
        undo: bool,
        change: &mut Change,
    ) -> (Vec<VaultPath>, Vec<VaultPath>) {
        let moves = if undo { inverse(&step.moves) } else { step.moves.clone() };
        let mut changed = Vec::new();
        let mut failed = Vec::new();
        let mut done = HashSet::new();
        for note in &step.notes {
            let (from, to) = if undo { (&note.after, &note.before) } else { (&note.before, &note.after) };
            let Ok(text) = self.session.vault().read(&note.path) else {
                failed.push(note.path.clone());
                done.insert(note.path.clone());
                continue;
            };
            if &text == to {
                done.insert(note.path.clone());
            } else if &text == from {
                done.insert(note.path.clone());
                if self.session.vault().write(&note.path, to).is_err() {
                    failed.push(note.path.clone());
                    continue;
                }
                if let Ok(more) = self.session.apply(&VaultEvent::Changed(note.path.clone())) {
                    merge(change, more);
                }
                changed.push(note.path.clone());
            } else if moves.contains(&Moved::Gone) || step.moves.contains(&Moved::Gone) {
                // It was edited since: the page a deletion took out of a link cannot be put back.
                failed.push(note.path.clone());
            }
        }
        let (notes, more) = self.pdf_relink(path, &moves, step.extracted.as_ref(), &done, change);
        changed.extend(notes.into_iter().map(|note| note.path));
        failed.extend(more);
        (changed, failed)
    }
}

/// The path of `to` as a link written in the folder of `from` names it.
fn from_folder_of(from: &VaultPath, to: &VaultPath) -> String {
    let folders: Vec<_> = from.as_str().split('/').collect();
    let folders = folders.split_last().map(|(_, folders)| folders).unwrap_or_default();
    let parts: Vec<_> = to.as_str().split('/').collect();
    let shared = folders.iter().zip(&parts).take_while(|(a, b)| a == b).count();
    let up = std::iter::repeat_n("..", folders.len().saturating_sub(shared));
    up.chain(parts.into_iter().skip(shared)).collect::<Vec<_>>().join("/")
}

/// The top left corner of the passage a fragment names on `page`, in page points.
fn corner(document: &Document, page: usize, fragment: &Fragment) -> Option<(f32, f32)> {
    let areas: Vec<PdfRect> = if let Some(selection) = fragment.selection {
        PageText::new(document.glyphs(page)).rects(selection)
    } else if let Some(rect) = fragment.rect {
        vec![document.page_space(page)?.display(rect)]
    } else {
        let id = fragment.annotation?;
        document.annotations(page).iter().filter(|mark| mark.id == id).map(|mark| mark.rect).collect()
    };
    let top = areas.iter().map(|area| area.y1).reduce(f32::max)?;
    let left = areas.iter().map(|area| area.x0).reduce(f32::min)?;
    Some((left, top))
}

/// Where the pages of the changed file are again once the change is taken back: a page it did not have before is gone.
fn inverse(moves: &[Moved]) -> Vec<Moved> {
    let count = moves.iter().filter_map(|moved| if let Moved::To(to) = moved { Some(to + 1) } else { None }).max();
    let mut back = vec![Moved::Gone; count.unwrap_or_default()];
    for (old, moved) in moves.iter().enumerate() {
        if let Moved::To(new) = moved
            && let Some(slot) = back.get_mut(*new)
        {
            *slot = Moved::To(old);
        }
    }
    back
}

/// What the app knows about each PDF it changed in this session.
#[derive(Default)]
pub(crate) struct Edits(HashMap<VaultPath, Version>);

/// One PDF of the session: the bytes the app last saw or wrote, the steps that can be taken back and made again,
/// whether the old version went to file recovery, and whether a signed file was asked about.
struct Version {
    seen: Vec<u8>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    kept: bool,
    asked: bool,
}

/// One change of a PDF: the bytes before it, and what it did to the links of the notes.
#[derive(Clone)]
struct Step {
    bytes: Vec<u8>,
    notes: Vec<NoteEdit>,
    /// Where each page of the file before the change is after it.
    moves: Vec<Moved>,
    extracted: Option<VaultPath>,
}

/// The text of one note before and after a change of the PDF.
#[derive(Clone)]
struct NoteEdit {
    path: VaultPath,
    before: String,
    after: String,
}

impl Version {
    fn new(seen: &[u8]) -> Self {
        Self { seen: seen.to_vec(), undo: Vec::new(), redo: Vec::new(), kept: false, asked: false }
    }
}

impl Edits {
    /// The state of `path` for a tab that shows `shown`. A tab that loaded the file again starts a new one: nothing
    /// that was undone before belongs to the file it shows now.
    fn start(&mut self, path: &VaultPath, shown: &[u8]) -> &mut Version {
        let version = self.0.entry(path.clone()).or_insert_with(|| Version::new(shown));
        if version.seen != shown {
            *version = Version::new(shown);
        }
        version
    }

    fn version(&self, path: &VaultPath) -> Option<&Version> {
        self.0.get(path)
    }

    fn keep(&mut self, path: &VaultPath) -> Option<&mut Version> {
        self.0.get_mut(path)
    }

    /// Forgets `path`: the file on disk is not the one the app wrote any more.
    fn forget(&mut self, path: &VaultPath) {
        self.0.remove(path);
    }

    /// Drops what belongs to files that are not in the vault any more: a file that was renamed or moved starts again,
    /// so that a new file with the old name never gets the history of another one.
    pub(crate) fn prune(&mut self, exists: impl Fn(&VaultPath) -> bool) {
        self.0.retain(|path, _| exists(path));
    }

    /// The steps of `path` that can be taken back and made again.
    #[cfg(test)]
    fn steps(&self, path: &VaultPath) -> (usize, usize) {
        self.version(path).map_or((0, 0), |version| (version.undo.len(), version.redo.len()))
    }
}

/// Adds one change of the vault to another.
fn merge(into: &mut Change, from: Change) {
    into.entries |= from.entries;
    into.graph |= from.graph;
    into.paths.extend(from.paths);
}

/// The heading of a link with a new page number: `page=` is replaced, or put in front.
fn with_page(heading: &str, page: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut found = false;
    for part in heading.split('&') {
        if part.starts_with("page=") {
            found = true;
            parts.push(format!("page={page}"));
        } else if !part.is_empty() {
            parts.push(part.to_owned());
        }
    }
    if !found {
        parts.insert(0, format!("page={page}"));
    }
    parts.join("&")
}

/// The heading of a link without its page number, for a page that is deleted.
fn without_page(heading: &str) -> String {
    heading.split('&').filter(|part| !part.starts_with("page=") && !part.is_empty()).collect::<Vec<_>>().join("&")
}

/// The range to replace for a heading that becomes empty: the `#` before it goes too.
fn with_hash(text: &str, at: Range<usize>, heading: &str) -> Range<usize> {
    if heading.is_empty() && text.get(at.start.saturating_sub(1)..at.start) == Some("#") {
        at.start - 1..at.end
    } else {
        at
    }
}

/// The text with every edit put in, or `None` when two of them overlap or one of them is out of the text.
fn splice(text: &str, mut edits: Vec<(Range<usize>, String)>) -> Option<String> {
    edits.sort_by(|a, b| b.0.start.cmp(&a.0.start));
    let mut out = text.to_owned();
    let mut last = text.len();
    for (range, new) in edits {
        if range.start > range.end || range.end > last || range.end > text.len() {
            return None;
        }
        last = range.start;
        out.replace_range(range, &new);
    }
    Some(out)
}
