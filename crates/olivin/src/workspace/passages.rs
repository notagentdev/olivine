//! Editable passages borrow their text from the source note, never from the host.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(test)]
use std::time::{Duration, Instant};

use gpui::{App, ClipboardItem, Context, Entity, EntityId, Window};
use olivin_core::{Edit, FileKind, Link, VaultPath};
use olivin_editor::{Editor, Mention, PassageSource, SuggestKind, SuggestRequest, Suggestion};
use olivin_index::NewLink;
use olivin_markdown::{BlockKind, block_at, block_by_id, blocks, blocks_of, crumbs_of, id_edit, parse, syntax};
use olivin_vault::{DailyNotes, Vault, VaultError, daily_note_date};

use super::{AUTOSAVE, SaveState, Tab, TabKind, Target, Workspace};
use crate::embeds::{self, Part};
use crate::suggest::fresh_id;

#[derive(Default)]
pub(super) struct Passages {
    pending: HashMap<VaultPath, Pending>,
    sequence: u64,
    recent_embed: Option<RecentEmbed>,
    embed_links: HashMap<EntityId, Vec<Link>>,
    missing: HashSet<PassageKey>,
    mentions_disabled: bool,
    mention_job: u64,
    mention_host: Option<Entity<Editor>>,
    mentions: Vec<LocatedMention>,
    #[cfg(test)]
    timing: Option<(Duration, Duration)>,
}

struct Pending {
    original: String,
    text: String,
    save: SaveState,
    // Distinguishes saves even when a pending note was opened and then closed.
    token: u64,
}

struct RecentEmbed {
    path: VaultPath,
    heading: Option<String>,
    source: Arc<str>,
    part: Part,
}

#[derive(Eq, Hash, PartialEq)]
enum PassageKey {
    Embed { host: VaultPath, target: String, heading: Option<String> },
    Mention(String),
}

struct LocatedMention {
    mention: Mention,
    path: VaultPath,
    source: Arc<str>,
    range: Range<usize>,
}

struct MentionRequest {
    path: VaultPath,
    memory: Option<String>,
    targets: HashSet<String>,
}

fn read_source(vault: &Vault, path: &VaultPath, memory: Option<&str>) -> Result<String, VaultError> {
    memory.map(str::to_owned).map_or_else(|| vault.read(path), Ok)
}

impl Workspace {
    pub(super) fn open_editor(&self, path: &VaultPath) -> Option<&Entity<Editor>> {
        let tab = self.tabs.get(self.index_of(&Target::File(path.clone()))?)?;
        match &tab.kind {
            TabKind::Note(view) => Some(view),
            _ => None,
        }
    }

    pub(super) fn note_memory<'a>(&'a self, path: &VaultPath, cx: &'a App) -> Option<&'a str> {
        self.open_editor(path)
            .or_else(|| {
                self.tabs.iter().filter(|tab| tab.path() == Some(path)).find_map(|tab| tab.kanban_source.as_ref())
            })
            .map(|view| view.read(cx).text())
            .or_else(|| self.passages.pending.get(path).map(|pending| pending.text.as_str()))
    }

    pub(super) fn note_text(&self, path: &VaultPath, cx: &App) -> Result<String, VaultError> {
        read_source(self.session.vault(), path, self.note_memory(path, cx))
    }

    pub(super) fn pending_passage_base(&self, path: &VaultPath) -> Option<&str> {
        self.passages.pending.get(path).map(|pending| pending.original.as_str())
    }

    pub(super) fn take_passage_edits(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        if self.passages.pending.remove(path).is_some()
            && let Some(index) = self.index_of(&Target::File(path.clone()))
        {
            self.edited(index, cx);
        }
    }

    pub(super) fn refresh_embeds(&mut self, index: usize, force: bool, cx: &mut Context<Self>) {
        let Some(Tab { target: Target::File(path), kind: TabKind::Note(view), .. }) = self.tabs.get(index) else {
            return;
        };
        self.refresh_web_pictures(view, cx);
        let links = view.read(cx).embeds();
        if !force
            && self.passages.embed_links.get(&view.entity_id()).is_some_and(|previous| {
                previous.len() == links.len()
                    && previous.iter().zip(&links).all(|(a, b)| a.target == b.target && a.heading == b.heading)
            })
        {
            return;
        }
        let view = view.clone();
        let mut embeds = embeds::resolve(&self.session, path, links.clone(), |path| self.note_text(path, cx).ok());
        self.passages.embed_links.insert(view.entity_id(), links);
        self.refresh_base_embeds(index, &mut embeds, cx);
        self.refresh_kanban_embeds(index, &mut embeds, cx);
        self.refresh_pdf_embeds(index, &mut embeds, cx);
        self.refresh_video_embeds(index, &mut embeds, cx);
        self.refresh_wav_embeds(index, &mut embeds, cx);
        self.refresh_widget_embeds(index, &mut embeds, cx);
        #[cfg(test)]
        self.embeds_trace.clone_from(&embeds);
        view.update(cx, |view, cx| view.set_embeds(embeds, cx));
        self.give_passage_widths(&view, cx);
        self.refresh_nested_embeds(index, cx);
    }

    /// Resolve only visible child editors. Back edges become ordinary file links, so
    /// even a note containing itself never builds an unbounded chain of editors.
    pub(super) fn refresh_nested_embeds(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Tab { target: Target::File(path), kind: TabKind::Note(root), .. }) = self.tabs.get(index) else {
            return;
        };
        let mut pending = vec![(root.clone(), path.clone(), vec![path.clone()])];
        while let Some((parent, from, ancestors)) = pending.pop() {
            for (link, child) in parent.read(cx).embedded_notes() {
                let Some(path) = self.session.index().resolve(link.target.trim(), &from).cloned() else { continue };
                if path.kind() != FileKind::Note {
                    continue;
                }
                let mut chain = ancestors.clone();
                chain.push(path.clone());
                let links = child.read(cx).embeds();
                let answers = embeds::resolve(&self.session, &path, links, |target| {
                    if chain.contains(target) {
                        return None;
                    }
                    self.note_text(target, cx).ok()
                });
                child.update(cx, |editor, cx| editor.set_passage_embeds(path.clone(), answers, cx));
                self.refresh_web_pictures(&child, cx);
                pending.push((child, path, chain));
            }
        }
        self.sync_web_pictures(cx);
    }

    pub(super) fn forget_passage_tab(&mut self, index: usize) {
        if let Some(Tab { target: Target::File(path), kind: TabKind::Note(view), .. }) = self.tabs.get(index) {
            self.passages.embed_links.remove(&view.entity_id());
            if !self.has_other_copy(index) {
                self.passages.missing.retain(|key| !matches!(key, PassageKey::Embed { host, .. } if host == path));
            }
        }
    }

    fn editable_embed(&self, from: &VaultPath, link: &Link, cx: &App) -> Option<(VaultPath, String, Part)> {
        let path = self.session.index().resolve(link.target.trim(), from)?.clone();
        if path.kind() != FileKind::Note {
            return None;
        }
        let source = self.note_text(&path, cx).ok()?;
        let part = self
            .passages
            .recent_embed
            .as_ref()
            .filter(|recent| recent.path == path && recent.heading == link.heading && *recent.source == source)
            .map(|recent| recent.part.clone())
            .or_else(|| embeds::part(&source, link.heading.as_deref()))?;
        Some((path, source, part))
    }

    pub(super) fn edit_embed(&mut self, index: usize, link: &Link, text: &str, cx: &mut Context<Self>) {
        let Some(from) = self.tabs.get(index).and_then(Tab::path).cloned() else { return };
        self.edit_embed_from(&from, link, text, cx);
    }

    pub(super) fn edit_embed_from(&mut self, from: &VaultPath, link: &Link, text: &str, cx: &mut Context<Self>) {
        let key = PassageKey::Embed { host: from.clone(), target: link.target.clone(), heading: link.heading.clone() };
        let Some((path, source, part)) = self.editable_embed(from, link, cx) else {
            return self.report_missing_passage(key, cx);
        };
        if let Some((source, part)) = self.replace_passage(&path, source, &part, text, cx) {
            self.passages.missing.remove(&key);
            self.passages.recent_embed =
                (!text.is_empty()).then(|| RecentEmbed { path, heading: link.heading.clone(), source, part });
        }
    }

    pub(super) fn edit_mention(&mut self, view: &Entity<Editor>, id: &str, text: &str, cx: &mut Context<Self>) {
        let key = PassageKey::Mention(id.to_owned());
        let located = self.mention(view, id).and_then(|mention| {
            let source = self.note_text(&mention.path, cx).ok()?;
            (*mention.source == source && !mention.range.is_empty())
                .then(|| (mention.path.clone(), source, Part::new(mention.range.clone())))
        });
        let Some((path, source, part)) = located else {
            return self.report_missing_passage(key, cx);
        };
        if self.replace_passage(&path, source, &part, text, cx).is_some() {
            self.passages.missing.remove(&key);
        }
    }

    fn report_missing_passage(&mut self, key: PassageKey, cx: &mut Context<Self>) {
        if self.passages.missing.insert(key) {
            self.report("Cannot save passage: its source changed or the part is missing", cx);
        }
    }

    pub(super) fn replace_passage(
        &mut self,
        path: &VaultPath,
        source: String,
        part: &Part,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<(Arc<str>, Part)> {
        if part.shown(&source)?.as_str() == text {
            return None;
        }
        let Some((replacement, next)) = part.replace(&source, text) else {
            self.report("This edit cannot keep the block id", cx);
            return None;
        };
        let edit = Edit { range: part.range.clone(), text: replacement };
        Some((self.edit_passage(path, source, &edit, cx)?, next))
    }

    pub(super) fn edit_passage(
        &mut self,
        path: &VaultPath,
        mut source: String,
        edit: &Edit,
        cx: &mut Context<Self>,
    ) -> Option<Arc<str>> {
        if source.get(edit.range.clone())? == edit.text {
            return None;
        }
        if let Some(index) = self.index_of(&Target::File(path.clone()))
            && let Some(Tab { kind: TabKind::Note(view), .. }) = self.tabs.get(index)
        {
            let view = view.clone();
            if view.read(cx).text() != source || !view.update(cx, |view, cx| view.edit(edit, cx)) {
                return None;
            }
            // Some callers save immediately, before the editor's queued Changed event.
            self.note_changed_before_event(index, &view, cx);
        } else if let Some(changed) = self.edit_kanban_source(path, &source, edit, cx) {
            if !changed {
                return None;
            }
        } else if !self.queue_passage_save(path, &source, edit, cx) {
            return None;
        }
        // A result started before this edit must not echo the previous text into a child.
        self.passages.mention_job += 1;
        let previous = source.clone();
        source.replace_range(edit.range.clone(), &edit.text);
        let source: Arc<str> = source.into();
        let inserted = edit.range.start..edit.range.start + edit.text.len();
        for mention in &mut self.passages.mentions {
            if mention.path == *path && *mention.source == previous {
                if mention.range == edit.range {
                    mention.range = inserted.clone();
                    mention.mention.text.clone_from(&edit.text);
                } else if mention.range.start >= edit.range.end {
                    mention.range = inserted.end + (mention.range.start - edit.range.end)
                        ..inserted.end + (mention.range.end - edit.range.end);
                } else if mention.range.end > edit.range.start {
                    // The edit overlapped this block: only a new parse can locate it safely.
                    continue;
                }
                mention.source = source.clone();
            }
        }
        Some(source)
    }

    /// False when the pending text is not `source`, for which `edit` was made.
    fn queue_passage_save(&mut self, path: &VaultPath, source: &str, edit: &Edit, cx: &mut Context<Self>) -> bool {
        if self.passages.pending.get(path).is_some_and(|pending| pending.text != source) {
            return false;
        }
        self.passages.sequence += 1;
        let token = self.passages.sequence;
        let pending = self.passages.pending.entry(path.clone()).or_insert_with(|| Pending {
            original: source.to_owned(),
            text: source.to_owned(),
            save: SaveState::default(),
            token,
        });
        pending.text.replace_range(edit.range.clone(), &edit.text);
        let generation = pending.save.changed();
        let token = pending.token;
        let path = path.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE).await;
            this.update(cx, |this, cx| {
                if this.passages.pending.get(&path).is_some_and(|p| p.token == token && p.save.due(generation)) {
                    this.save_passage(&path, cx);
                }
            })
            .ok();
        })
        .detach();
        true
    }

    pub(super) fn check_passage_source(&mut self, path: &VaultPath, cx: &mut Context<Self>) -> bool {
        if let Err(message) = self.verify_passage_source(path) {
            self.report(message, cx);
            return false;
        }
        true
    }

    fn verify_passage_source(&self, path: &VaultPath) -> Result<(), String> {
        if let Some(pending) = self.passages.pending.get(path)
            && !self.session.read_note(path).is_ok_and(|text| text == pending.original)
        {
            return Err(format!("Cannot save passage: {path} changed on disk"));
        }
        Ok(())
    }

    fn save_passage(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        if let Err(message) = self.flush_passage(path, cx) {
            self.report(message, cx);
        }
    }

    pub(super) fn flush_passage(&mut self, path: &VaultPath, cx: &mut Context<Self>) -> Result<(), String> {
        self.verify_passage_source(path)?;
        let Some(pending) = self.passages.pending.get(path) else { return Ok(()) };
        if pending.text == pending.original {
            self.passages.pending.remove(path);
            self.show_mentions(cx);
            return Ok(());
        }
        let change =
            self.session.save_note(path, &pending.text).map_err(|error| format!("cannot save {path}: {error}"))?;
        if let Some(pending) = self.passages.pending.remove(path) {
            self.take_snapshot(path.clone(), pending.text, cx);
        }
        self.changed(change, cx);
        self.emit_file_event("file.changed", path);
        Ok(())
    }

    pub(super) fn discard_passage(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        self.passages.pending.remove(path);
        self.show_mentions(cx);
    }

    pub(super) fn save_passages(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<_> = self.passages.pending.keys().cloned().collect();
        for path in paths {
            self.save_passage(&path, cx);
        }
    }

    pub(super) fn save_from_editor(&mut self, index: usize, cx: &mut Context<Self>) {
        self.save_passages(cx);
        self.save(index, cx);
    }

    pub(super) fn save_before_leaving(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_all(cx);
        self.passages.pending.is_empty() && !self.tabs.iter().any(|tab| tab.save.dirty)
    }

    pub(super) fn show_mentions(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        let started = Instant::now();
        self.passages.mention_job += 1;
        let job = self.passages.mention_job;
        let Some(path) = self.active_note() else {
            self.passages.mention_host = None;
            self.passages.mentions.clear();
            return;
        };
        let Some(view) = self.open_editor(&path).cloned() else { return };
        if self.passages.mention_host.as_ref() != Some(&view) {
            self.passages.mentions.clear();
            self.passages.mention_host = Some(view.clone());
        }
        if !self.mentions_enabled() {
            self.passages.mentions.clear();
            view.update(cx, |view, cx| view.set_mentions(Vec::new(), cx));
            return;
        }
        let index = self.session.index();
        let requests = index
            .backlinks(&path)
            .into_iter()
            .map(|from| MentionRequest {
                path: from.clone(),
                memory: self.note_memory(from, cx).map(str::to_owned),
                targets: index
                    .links(from)
                    .iter()
                    .filter(|link| index.resolve(&link.target, from) == Some(&path))
                    .map(|link| link.target.clone())
                    .collect(),
            })
            .collect();
        let root = self.session.vault().root().to_owned();
        let daily = self.session.config().daily.clone();
        #[cfg(test)]
        let before_spawn = started.elapsed();
        cx.spawn(async move |this, cx| {
            let mentions =
                cx.background_executor().spawn(async move { collect_mentions(root, &daily, requests) }).await;
            this.update(cx, |this, cx| {
                if this.passages.mention_job != job || this.active_note().as_ref() != Some(&path) {
                    return;
                }
                #[cfg(test)]
                let resumed = Instant::now();
                this.set_located_mentions(&view, mentions, cx);
                #[cfg(test)]
                {
                    this.passages.timing = Some((started.elapsed(), before_spawn + resumed.elapsed()));
                }
            })
            .ok();
        })
        .detach();
    }

    fn set_located_mentions(
        &mut self,
        view: &Entity<Editor>,
        mut mentions: Vec<LocatedMention>,
        cx: &mut Context<Self>,
    ) {
        let ids: HashMap<_, _> =
            self.passages.mentions.drain(..).map(|old| ((old.path, old.range.start), old.mention.id)).collect();
        for item in &mut mentions {
            item.mention.id = ids.get(&(item.path.clone(), item.range.start)).cloned().unwrap_or_else(|| {
                self.passages.sequence += 1;
                self.passages.sequence.to_string()
            });
        }
        view.update(cx, |view, cx| view.set_mentions(mentions.iter().map(|item| item.mention.clone()).collect(), cx));
        self.passages.mentions = mentions;
        self.give_passage_widths(view, cx);
    }

    #[cfg(test)]
    pub(super) fn mentions_for_test(&self) -> Vec<Mention> {
        self.passages.mentions.iter().map(|item| item.mention.clone()).collect()
    }

    #[cfg(test)]
    pub(super) fn mentions_timing_for_test(&self) -> Option<(Duration, Duration)> {
        self.passages.timing
    }

    fn mentions_enabled(&self) -> bool {
        self.settings.as_ref().map_or(!self.passages.mentions_disabled, |(_, settings)| settings.mentions_in_note)
    }

    pub(super) fn toggle_mentions(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.mentions_enabled();
        self.set_mentions_enabled(enabled, cx);
        self.save_settings(cx);
    }

    /// Shows or hides the linked mentions in the notes. The caller saves the settings.
    pub(super) fn set_mentions_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.passages.mentions_disabled = !enabled;
        if let Some((_, settings)) = &mut self.settings {
            settings.mentions_in_note = enabled;
        }
        self.show_mentions(cx);
    }

    pub(super) fn mention_ids(&self, view: &Entity<Editor>) -> Vec<String> {
        let shown = self.passages.mention_host.as_ref() == Some(view);
        self.passages.mentions.iter().filter(|_| shown).map(|item| item.mention.id.clone()).collect()
    }

    fn mention(&self, view: &Entity<Editor>, id: &str) -> Option<&LocatedMention> {
        (self.passages.mention_host.as_ref() == Some(view)).then_some(())?;
        self.passages.mentions.iter().find(|item| item.mention.id == id)
    }

    pub(super) fn open_mention(
        &mut self,
        view: &Entity<Editor>,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mention) = self.mention(view, id) else { return };
        let (path, start, source) = (mention.path.clone(), mention.range.start, mention.source.clone());
        self.open_path(&path, window, cx);
        if self.open_editor(&path).is_some_and(|view| view.read(cx).text() == source.as_ref()) {
            self.move_caret(&path, start, window, cx);
        }
    }

    pub(super) fn open_at_part(
        &mut self,
        path: &VaultPath,
        link: &Link,
        right: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file(path, right, window, cx);
        self.open_pdf_fragment(path, link.heading.as_deref(), cx);
        self.open_epub_fragment(path, link.heading.as_deref(), cx);
        if let Some(heading) = link.heading.as_deref()
            && let Some(view) = self.open_editor(path)
        {
            let start = embeds::part(view.read(cx).text(), Some(heading)).map_or(0, |part| part.range.start);
            self.move_caret(path, start, window, cx);
        }
    }

    /// The note a link is written in: the note of the tab, or for a link of a passage the note that passage shows.
    /// The tab's note when the source is gone (the embed removed, the mention not listed any more).
    pub(super) fn link_origin(
        &self,
        index: usize,
        view: &Entity<Editor>,
        source: Option<&PassageSource>,
        cx: &App,
    ) -> Option<VaultPath> {
        let host = self.tabs.get(index).and_then(Tab::path)?;
        let shown = match source {
            Some(PassageSource::Embed(embed))
                if view.read(cx).embeds().iter().any(|l| l.target == embed.target && l.heading == embed.heading) =>
            {
                self.session.index().resolve(embed.target.trim(), host).filter(|p| p.kind() == FileKind::Note).cloned()
            }
            Some(PassageSource::Nested(path)) => Some(path.clone()),
            Some(PassageSource::Mention(id)) => self.mention(view, id).map(|mention| mention.path.clone()),
            _ => None,
        };
        Some(shown.unwrap_or_else(|| host.clone()))
    }

    /// A row of a block without an id was taken: the id it names goes into that block, as "Copy link to block" does.
    pub(super) fn block_id_taken(
        &mut self,
        from: &VaultPath,
        request: &SuggestRequest,
        row: &Suggestion,
        cx: &mut Context<Self>,
    ) {
        let SuggestKind::Block { target } = &request.kind else { return };
        let index = self.session.index();
        let Some(path) = (if target.is_empty() { Some(from) } else { index.resolve(target, from) }).cloned() else {
            return;
        };
        let Some((at, listed)) = self.suggestions.take_block(&path, &row.insert) else { return };
        let written = self.note_text(&path, cx).ok().and_then(|text| {
            let blocks = blocks(&text);
            let block = blocks.get(at).filter(|block| {
                block.id.is_none()
                    && text.get(block.own.clone()) == Some(listed.as_str())
                    && block_by_id(&blocks, &row.insert).is_none()
            })?;
            let edit = id_edit(&text, block, &row.insert);
            (!edit.text.is_empty()).then_some((text, edit))
        });
        let Some((text, edit)) = written else {
            return self.report("The link has no block yet: the note changed", cx);
        };
        if self.edit_passage(&path, text, &edit, cx).is_none() {
            self.report("The link has no block yet: the note changed", cx);
        }
    }

    pub(super) fn copy_block(&mut self, embed: bool, cx: &mut Context<Self>) {
        let Some(path) = self.active_note() else { return };
        let Some(view) = self.open_editor(&path).cloned() else { return };
        let editor = view.read(cx);
        let text = editor.text();
        let blocks = blocks(text);
        // At EOF the caret is still on the last line unless that line is blank.
        let offset = if editor.cursor() == text.len() && !text.ends_with('\n') {
            text.len().saturating_sub(1)
        } else {
            editor.cursor()
        };
        let Some(block) = block_at(&blocks, offset).and_then(|index| blocks.get(index)) else {
            return self.report("There is no block at the caret", cx);
        };
        let anchor = if matches!(block.kind, BlockKind::Heading(_)) {
            let Some(heading) = parse(text).headings.into_iter().find(|heading| heading.offset == block.own.start)
            else {
                return self.report("This heading cannot be linked", cx);
            };
            heading.text
        } else if let Some(id) = &block.id {
            format!("^{id}")
        } else {
            let id = fresh_id(&blocks);
            let edit = id_edit(text, block, &id);
            if edit.text.is_empty() || !view.update(cx, |view, cx| view.edit(&edit, cx)) {
                return self.report("This block cannot carry an id", cx);
            }
            format!("^{id}")
        };
        // The clipboard link may be pasted in any note, so it has no source folder.
        let link = NewLink { heading: Some(&anchor), embed, ..self.clipboard_link() };
        let text = self.session.index().link_markup(&path, &path, &link);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
}

fn collect_mentions(root: PathBuf, daily: &DailyNotes, mut requests: Vec<MentionRequest>) -> Vec<LocatedMention> {
    if requests.is_empty() {
        return Vec::new();
    }
    let Ok(vault) = Vault::open(root) else { return Vec::new() };
    requests.sort_by_cached_key(|request| (Reverse(daily_note_date(daily, &request.path)), request.path.clone()));
    let mut mentions = Vec::new();
    for request in requests {
        let Ok(text) = read_source(&vault, &request.path, request.memory.as_deref()) else { continue };
        let text: Arc<str> = text.into();
        let syntax = syntax(&text);
        let blocks = blocks_of(&text, &syntax);
        let indices: BTreeSet<_> = parse(&text)
            .links
            .into_iter()
            .filter(|link| request.targets.contains(&link.target))
            .filter_map(|link| block_at(&blocks, link.range.start))
            .collect();
        for i in indices {
            let Some(block) = blocks.get(i) else { continue };
            let range = if matches!(block.kind, BlockKind::Heading(_)) { &block.own } else { &block.whole };
            let Some(passage) = text.get(range.clone()) else { continue };
            mentions.push(LocatedMention {
                path: request.path.clone(),
                source: text.clone(),
                range: range.clone(),
                mention: Mention {
                    id: String::new(),
                    source: request.path.stem().to_owned(),
                    crumbs: crumbs_of(&text, &syntax, &blocks, i),
                    text: passage.to_owned(),
                },
            });
        }
    }
    mentions
}
