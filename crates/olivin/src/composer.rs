//! Move text between notes without discarding the source before the destination is saved.

use std::ops::Range;
use std::rc::Rc;

use gpui::{App, AppContext, Context, Entity, Focusable, Window};
use olivin_core::{Edit, FileKind, VaultPath};
use olivin_editor::{Editor, Mode};
use olivin_index::{LinkEdit, match_names};
use olivin_markdown::{BlockKind, LineKind, PropertyValue, blocks, parse, properties, set_property, syntax};
use olivin_vault::VaultEvent;

use super::{Target, Workspace};
use crate::FileMatch;
use crate::session::{name_is_free, rewritten};
use crate::switcher::{ChosenNote, ExtractOptions, Place, Replacement, Switcher, SwitcherEvent};

enum Compose {
    Merge(VaultPath),
    Extract(Extraction),
}

struct Extraction {
    path: VaultPath,
    view: Entity<Editor>,
    range: Range<usize>,
    text: String,
    version: u64,
}

impl Compose {
    fn source(&self) -> &VaultPath {
        match self {
            Self::Merge(path) => path,
            Self::Extract(extraction) => &extraction.path,
        }
    }
}

impl Workspace {
    pub(super) fn merge_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.active_note() {
            self.pick_merge(path, window, cx);
        }
    }

    pub(super) fn pick_merge(&mut self, path: VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        let switcher = cx.new(|cx| Switcher::merge(path.clone(), cx));
        self.open_composer(Compose::Merge(path), switcher, window, cx);
    }

    pub(super) fn pick_extract(&mut self, heading: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active_note() else { return };
        let Some(view) = self.open_editor(&path).cloned() else { return };
        let editor = view.read(cx);
        if editor.mode() == Mode::Reading {
            return;
        }
        let (initial, range) = if heading {
            let Some(section) = heading_at(editor.text(), editor.cursor()) else {
                return self.report("No heading here", cx);
            };
            section
        } else {
            let range = editor.selection();
            if range.is_empty() {
                return self.report("Nothing is selected", cx);
            }
            (String::new(), range)
        };
        let version = editor.text_version();
        let Some(text) = editor.text().get(range.clone()).map(str::to_owned) else { return };
        let templates = self
            .session
            .config()
            .templates
            .folder
            .as_ref()
            .map(|folder| {
                self.session
                    .entries()
                    .iter()
                    .filter(|entry| {
                        !entry.is_dir
                            && entry.path != path
                            && entry.path.kind() == FileKind::Note
                            && std::path::Path::new(entry.path.as_str()).starts_with(folder.as_str())
                    })
                    .map(|entry| entry.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        let switcher = cx.new(|cx| Switcher::extract(initial, templates, cx));
        self.open_composer(Compose::Extract(Extraction { path, view, range, text, version }), switcher, window, cx);
    }

    fn open_composer(
        &mut self,
        compose: Compose,
        switcher: Entity<Switcher>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette = None;
        let compose = Rc::new(compose);
        let picker = compose.clone();
        cx.subscribe_in(&switcher, window, move |this, view, event: &SwitcherEvent, window, cx| {
            if this.switcher.as_ref() != Some(view) {
                return;
            }
            match event {
                SwitcherEvent::Query(query) => {
                    let notes: Vec<_> = this
                        .session
                        .entries()
                        .iter()
                        .filter_map(|entry| {
                            (!entry.is_dir && entry.path.kind() == FileKind::Note && &entry.path != picker.source())
                                .then_some(&entry.path)
                        })
                        .collect();
                    let names: Vec<_> = notes.iter().map(|path| path.as_str()).collect();
                    let matches = match_names(query, &names, usize::MAX)
                        .into_iter()
                        .filter_map(|found| {
                            Some(FileMatch { path: (*notes.get(found.index)?).clone(), positions: found.positions })
                        })
                        .collect();
                    view.update(cx, |view, cx| view.set_matches(matches, cx));
                }
                SwitcherEvent::Open(path) => view.update(cx, |view, cx| view.choose_note(path.clone(), Place::End, cx)),
                SwitcherEvent::Create(name) => {
                    if let Compose::Extract(extraction) = picker.as_ref() {
                        this.dismiss_modal(window, cx);
                        this.extract_passage(extraction, Destination::New(name), view.read(cx).extraction.clone(), cx);
                    }
                }
                // A picker of the composer has no group to open into.
                SwitcherEvent::OpenRight(_) => {}
                SwitcherEvent::Dismiss => this.dismiss_modal(window, cx),
            }
        })
        .detach();
        cx.subscribe_in(&switcher, window, move |this, view, ChosenNote(target, place), window, cx| {
            if this.switcher.as_ref() != Some(view) || target == compose.source() {
                return;
            }
            this.dismiss_modal(window, cx);
            match compose.as_ref() {
                Compose::Merge(source) => this.merge_notes(source, target, *place, window, cx),
                Compose::Extract(extraction) => this.extract_passage(
                    extraction,
                    Destination::Existing(target, *place),
                    view.read(cx).extraction.clone(),
                    cx,
                ),
            }
        })
        .detach();
        window.focus(&switcher.read(cx).focus_handle(cx));
        self.switcher = Some(switcher);
        cx.notify();
    }

    fn merge_notes(
        &mut self,
        source: &VaultPath,
        target: &VaultPath,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let report = |this: &mut Self, step, error, cx: &mut Context<Self>| {
            this.report(format!("Merge failed {step}: {error}. {source} is still there"), cx);
        };
        if !self.save_before_leaving(cx) || self.tabs.iter().any(|tab| tab.save.dirty) {
            return report(self, "rewriting links", "some changes could not be saved".into(), cx);
        }
        let source_text = match self.merge_input(source, cx) {
            Ok(text) => text,
            Err(error) => return report(self, "rewriting links", error, cx),
        };
        let (linked_source, target_links) = match self.merge_links(source, target, &source_text, cx) {
            Ok(plan) => plan,
            Err(error) => return report(self, "rewriting links", error, cx),
        };
        let result = (|| {
            let original = self.merge_input(target, cx)?;
            let linked = rewritten(&original, &target_links).ok_or_else(|| format!("{target} changed"))?;
            let moving = linked_source.as_deref().unwrap_or(&source_text);
            let combined = match merge_text(moving, &linked, place) {
                Ok(combined) => combined,
                Err(error) => {
                    // A property conflict must not undo the link rewrite step.
                    self.write_composed(target, original, linked, cx)?;
                    return Err(error);
                }
            };
            self.write_composed(target, original, combined, cx)
        })();
        if let Err(error) = result {
            return report(self, "adding text and properties to the target", error, cx);
        }
        if !self.session.read_note(source).is_ok_and(|text| text == source_text) {
            return report(self, "moving the source to the trash", format!("{source} changed on disk"), cx);
        }
        let (boards, failed) = self.session.retarget_boards(source, target);
        for path in &boards.paths {
            self.disk_event(path, cx);
        }
        self.changed(boards, cx);
        match self.session.delete(source) {
            Ok(change) => {
                self.close_path_tabs(source, window, cx);
                self.bookmarks_forget(source, cx);
                self.changed(change, cx);
                self.open_path(target, window, cx);
                if let Some((board, reason)) = failed.first() {
                    let count = failed.len();
                    self.report(format!("{count} whiteboards could not be updated: {board}: {reason}"), cx);
                }
            }
            Err(error) => report(self, "moving the source to the trash", error.to_string(), cx),
        }
    }

    fn merge_links(
        &mut self,
        source: &VaultPath,
        target: &VaultPath,
        source_text: &str,
        cx: &mut Context<Self>,
    ) -> Result<(Option<String>, Vec<LinkEdit>), String> {
        let mut linked_source = None;
        let mut target_links = Vec::new();
        for (path, edits) in self.session.link_edits(&[(source.clone(), target.clone())]) {
            if &path == target {
                // Fold these replacements into the target's single undo step.
                target_links = edits;
            } else if &path == source {
                // Carry the rewritten links to the target, but keep the trash copy intact.
                linked_source = Some(rewritten(source_text, &edits).ok_or_else(|| format!("{path} changed"))?);
            } else {
                let original = self.merge_input(&path, cx)?;
                let updated = rewritten(&original, &edits).ok_or_else(|| format!("{path} changed"))?;
                self.write_composed(&path, original, updated, cx)?;
            }
        }
        Ok((linked_source, target_links))
    }

    fn merge_input(&self, path: &VaultPath, cx: &App) -> Result<String, String> {
        let disk = self.session.read_note(path).map_err(|error| error.to_string())?;
        if self.open_editor(path).is_some_and(|view| view.read(cx).text() != disk) {
            return Err(format!("{path} changed on disk"));
        }
        Ok(disk)
    }

    fn write_composed(
        &mut self,
        path: &VaultPath,
        original: String,
        text: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if original == text {
            return Ok(());
        }
        let edit = Edit { range: 0..original.len(), text };
        self.edit_passage(path, original, &edit, cx).ok_or_else(|| format!("could not edit {path}"))?;
        if let Some(index) = self.index_of(&Target::File(path.clone())) {
            self.save(index, cx);
            if self.tabs.get(index).is_some_and(|tab| tab.save.dirty) {
                return Err(format!("could not save {path}"));
            }
        } else if let Err(error) = self.flush_passage(path, cx) {
            self.discard_passage(path, cx);
            return Err(error);
        }
        Ok(())
    }

    fn extract_passage(
        &mut self,
        extraction: &Extraction,
        destination: Destination<'_>,
        options: ExtractOptions,
        cx: &mut Context<Self>,
    ) {
        let Extraction { path, view, range, text, version } = extraction;
        if self.open_editor(path) != Some(view)
            || view.read(cx).mode() == Mode::Reading
            || view.read(cx).text_version() != *version
        {
            return self.report("Cannot extract: the source changed", cx);
        }
        let contents = if let Some(template) = options.template {
            let title = match &destination {
                Destination::New(name) => *name,
                Destination::Existing(path, _) => path.stem(),
            };
            let raw = match self.note_text(&template, cx) {
                Ok(raw) => raw,
                Err(error) => return self.report(format!("Cannot read template {template}: {error}"), cx),
            };
            let filled = olivin_vault::fill(&raw, title, &olivin_vault::now(), &self.session.config().templates);
            if filled.contains("{{content}}") {
                filled.replace("{{content}}", text)
            } else {
                insert_body(&filled, text, Place::End)
            }
        } else {
            text.clone()
        };
        let result = (|| match destination {
            Destination::New(name) => self.create_extracted(name, &contents, cx),
            Destination::Existing(target, place) => {
                self.flush_passage(target, cx)?;
                let original = self.note_text(target, cx).map_err(|error| error.to_string())?;
                let updated = insert_body(&original, &contents, place);
                self.write_composed(target, original, updated, cx)?;
                Ok(target.clone())
            }
        })();
        let target = match result {
            Ok(target) => target,
            Err(error) => return self.report(format!("Cannot extract: {error}. The source is unchanged"), cx),
        };
        let link = match options.replacement {
            Replacement::Nothing => String::new(),
            Replacement::Link => self.session.index().link_markup(&target, path, &self.new_link()),
            Replacement::Embed => format!("!{}", self.session.index().link_markup(&target, path, &self.new_link())),
        };
        let trailing = text.trim_end_matches(['\r', '\n']).len();
        let replacement = if options.replacement == Replacement::Nothing {
            String::new()
        } else {
            format!("{link}{}", text.get(trailing..).unwrap_or_default())
        };
        let edit = Edit { range: range.clone(), text: replacement };
        if !view.update(cx, |view, cx| view.edit(&edit, cx)) {
            self.report("Cannot replace the source text; the extracted text is in the destination", cx);
        }
    }

    fn create_extracted(&mut self, name: &str, text: &str, cx: &mut Context<Self>) -> Result<VaultPath, String> {
        if !name_is_free(name) {
            return Err(format!("invalid note name {name:?}"));
        }
        let file = format!("{name}.md");
        let path = match self.configured_note_folder() {
            Some(folder) => folder.join(&file),
            None => VaultPath::new(&file),
        }
        .ok_or_else(|| format!("invalid note name {name:?}"))?;
        self.session.vault().create_new(&path, text).map_err(|error| error.to_string())?;
        self.wrote_file(&path, text, cx);
        self.take_snapshot(path.clone(), text.to_owned(), cx);
        let change = self.session.apply(&VaultEvent::Changed(path.clone())).map_err(|error| error.to_string())?;
        self.changed(change, cx);
        Ok(path)
    }
}

enum Destination<'a> {
    New(&'a str),
    Existing(&'a VaultPath, Place),
}

pub(super) fn heading_at(text: &str, cursor: usize) -> Option<(String, Range<usize>)> {
    let blocks = blocks(text);
    let mut headings = blocks.iter().filter_map(|block| match block.kind {
        BlockKind::Heading(level) => Some((&block.own, level)),
        _ => None,
    });
    let (own, level) = headings.clone().take_while(|(own, _)| own.start <= cursor).last()?;
    let end = headings
        .find(|(next, rank)| next.start > own.start && *rank <= level)
        .map_or(text.len(), |(next, _)| next.start);
    let heading = text.get(own.clone())?;
    let title = parse(heading)
        .headings
        .into_iter()
        .next()
        .map_or_else(|| heading.lines().next().unwrap_or_default().trim().to_owned(), |heading| heading.text);
    Some((title, own.start..end))
}

fn front_end(text: &str) -> usize {
    if text.lines().next().is_none_or(|line| line.trim() != "---") {
        return 0;
    }
    syntax(text).lines.into_iter().rfind(|line| line.kind == LineKind::FrontMatterEdge).map_or(0, |line| {
        text.get(line.range.end..).and_then(|rest| rest.find('\n')).map_or(text.len(), |n| line.range.end + n + 1)
    })
}

fn merge_text(source: &str, target: &str, place: Place) -> Result<String, String> {
    let source_properties = properties(source);
    let target_properties = properties(target);
    let mut target = target.to_owned();
    let mut set = |key: &str, value: &PropertyValue| -> Result<(), String> {
        target = set_property(&target, key, value).apply(&target).ok_or_else(|| format!("could not set {key}"))?;
        Ok(())
    };
    for property in &source_properties {
        if !matches!(property.key.as_str(), "tags" | "aliases")
            && !target_properties.iter().any(|other| other.key == property.key)
        {
            set(&property.key, &property.value)?;
        }
    }
    for key in ["tags", "aliases"] {
        let existing = target_properties.iter().find(|p| p.key == key);
        let incoming = source_properties.iter().find(|p| p.key == key);
        let mut items = Vec::new();
        for property in [existing, incoming].into_iter().flatten() {
            let PropertyValue::List(list) = &property.value else {
                return Err(format!("{key} cannot be combined as a list"));
            };
            for item in list {
                if !items.contains(item) {
                    items.push(item.clone());
                }
            }
        }
        let value = PropertyValue::List(items);
        if (existing.is_some() || incoming.is_some()) && !existing.is_some_and(|p| p.value == value) {
            set(key, &value)?;
        }
    }
    Ok(insert_body(&target, source.get(front_end(source)..).unwrap_or_default(), place))
}

#[test]
fn composing_preserves_front_matter_and_uses_the_targets_line_endings() {
    let target = "---\r\ntitle: Café\r\n---";
    assert_eq!(insert_body(target, "", Place::Start), target);
    assert_eq!(insert_body(target, "Body", Place::End), format!("{target}\r\nBody"));
    assert_eq!(insert_body("A\r\n", "\r\nB", Place::End), "A\r\n\r\nB");
    assert_eq!(insert_body("A\r\n", " \t", Place::Start), "A\r\n");
}

fn insert_body(target: &str, text: &str, place: Place) -> String {
    let (front, body) = target.split_at(front_end(target));
    let (first, second) = match place {
        Place::Start => (text, body),
        Place::End => (body, text),
    };
    if text.is_empty() {
        return target.to_owned();
    }
    let first = first.trim_end_matches(['\r', '\n']);
    let trailing: usize = first.rsplit('\n').take_while(|line| line.trim().is_empty()).map(|line| line.len() + 1).sum();
    let first = first.get(..first.len().saturating_sub(trailing)).unwrap_or_default().trim_end_matches('\r');
    let leading: usize = second.split_inclusive('\n').take_while(|line| line.trim().is_empty()).map(str::len).sum();
    let second = second.get(leading..).unwrap_or_default();
    let newline =
        if target.split_once('\n').or_else(|| text.split_once('\n')).is_some_and(|(line, _)| line.ends_with('\r')) {
            "\r\n"
        } else {
            "\n"
        };
    let mut out = front.to_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(newline);
    }
    if body.trim().is_empty() {
        out.push_str(text);
    } else if text.trim().is_empty() {
        out.push_str(body);
    } else {
        out.push_str(first);
        out.push_str(newline);
        out.push_str(newline);
        out.push_str(second);
    }
    out
}
