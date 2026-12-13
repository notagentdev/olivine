//! Answers to editor suggestion requests.

use std::collections::BTreeSet;

use olivin_core::{FileKind, VaultPath};
use olivin_editor::{SuggestKind, SuggestRequest, Suggestion};
use olivin_index::{LinkStyle, NewLink, match_names};
use olivin_markdown::{Block, block_by_id, id_edit};

use crate::{Session, commands};

struct Name {
    path: VaultPath,
    label: String,
    alias: bool,
    detail: String,
}

/// A listed block: its text, its index when its id is made for the row and not yet written, the row.
struct BlockRow {
    text: String,
    fresh: Option<usize>,
    row: Suggestion,
}

#[derive(Default)]
pub(crate) struct Cache {
    names: Option<Vec<Name>>,
    blocks: Option<(VaultPath, Vec<BlockRow>)>,
}

impl Cache {
    pub(crate) fn clear(&mut self) {
        self.names = None;
        self.blocks = None;
    }

    /// The block a taken row stands for, when its id is not in the note yet: its index in the blocks of the note
    /// and its text as it was listed. The list ends with the taking.
    pub(crate) fn take_block(&mut self, path: &VaultPath, id: &str) -> Option<(usize, String)> {
        let (cached, rows) = self.blocks.take()?;
        (cached == *path).then_some(())?;
        rows.into_iter().find_map(|r| (r.row.insert == id).then_some(r.fresh).flatten().map(|i| (i, r.text)))
    }

    pub(crate) fn answer(
        &mut self,
        session: &Session,
        from: &VaultPath,
        request: &SuggestRequest,
        recent: &[VaultPath],
        link: NewLink<'_>,
        block_text: impl FnOnce(&VaultPath) -> Option<String>,
    ) -> Vec<Suggestion> {
        let index = session.index();
        let whole = |path: &VaultPath, heading: Option<&str>, alias: Option<&str>, embed| {
            (link.style == LinkStyle::Markdown)
                .then(|| index.link_markup(path, from, &NewLink { heading, alias, embed, ..link }))
        };
        let excluded = |path: &VaultPath| session.config().is_excluded(path);
        match &request.kind {
            SuggestKind::Link | SuggestKind::Embed => {
                let embed = matches!(request.kind, SuggestKind::Embed);
                if request.query.is_empty() {
                    let mut seen = BTreeSet::new();
                    let mut paths: Vec<_> = recent
                        .iter()
                        .filter(|path| *path != from && session.lists_file(path) && seen.insert((*path).clone()))
                        .collect();
                    if !session.config().excluded.is_empty() {
                        paths.sort_by_key(|path| excluded(path));
                    }
                    return paths
                        .into_iter()
                        .take(50)
                        .map(|path| Suggestion {
                            label: name(path),
                            detail: Some(folder(path)),
                            insert: index.link_text_as(path, from, link.format),
                            whole: whole(path, None, None, embed),
                        })
                        .collect();
                }
                let names = self.names.get_or_insert_with(|| {
                    let mut names = Vec::new();
                    for entry in session.entries().iter().filter(|entry| !entry.is_dir) {
                        let path = &entry.path;
                        names.push(Name { path: path.clone(), label: name(path), alias: false, detail: folder(path) });
                        if path.kind() == FileKind::Note {
                            for alias in index.aliases(path) {
                                names.push(Name {
                                    path: path.clone(),
                                    label: alias.clone(),
                                    alias: true,
                                    detail: name(path),
                                });
                            }
                            if let Some(title) = index.title(path) {
                                names.push(Name {
                                    path: path.clone(),
                                    label: title.to_string(),
                                    alias: false,
                                    detail: name(path),
                                });
                            }
                        }
                    }
                    names
                });
                let labels: Vec<_> = names.iter().map(|name| name.label.as_str()).collect();
                let mut matches = match_names(&request.query, &labels, labels.len());
                if embed {
                    matches.sort_by(|a, b| {
                        b.score.cmp(&a.score).then_with(|| {
                            let note = |i: usize| names.get(i).is_some_and(|n| n.path.kind() == FileKind::Note);
                            note(a.index).cmp(&note(b.index))
                        })
                    });
                }
                if !session.config().excluded.is_empty() {
                    matches.sort_by_key(|m| names.get(m.index).is_some_and(|n| excluded(&n.path)));
                }
                let mut seen = BTreeSet::new();
                matches
                    .into_iter()
                    .filter_map(|m| {
                        let name = names.get(m.index)?;
                        if !session.lists_file(&name.path) || !seen.insert(name.path.clone()) {
                            return None;
                        }
                        let target = index.link_text_as(&name.path, from, link.format);
                        Some(Suggestion {
                            label: name.label.clone(),
                            detail: Some(name.detail.clone()),
                            insert: if name.alias { format!("{target}|{}", name.label) } else { target },
                            whole: whole(&name.path, None, name.alias.then_some(name.label.as_str()), embed),
                        })
                    })
                    .take(50)
                    .collect()
            }
            SuggestKind::Heading { target } => {
                let path = if target.is_empty() { Some(from) } else { index.resolve(target, from) };
                let Some(path) = path else { return Vec::new() };
                let headings = index.headings(path);
                let labels: Vec<_> = headings.iter().map(|h| h.text.as_str()).collect();
                match_names(&request.query, &labels, 50)
                    .into_iter()
                    .filter_map(|m| headings.get(m.index))
                    .map(|h| Suggestion {
                        label: h.text.clone(),
                        detail: Some(format!("H{}", h.level)),
                        insert: h.text.clone(),
                        whole: whole(path, Some(&h.text), None, false),
                    })
                    .collect()
            }
            SuggestKind::Block { target } => {
                let path = if target.is_empty() { Some(from) } else { index.resolve(target, from) };
                let Some(path) = path else {
                    self.blocks = None;
                    return Vec::new();
                };
                // The first answer of a typing session (no query yet) reads the note as it is now.
                if request.query.is_empty() || self.blocks.as_ref().is_none_or(|(cached, _)| cached != path) {
                    let rows = block_text(path).map_or_else(Vec::new, |text| {
                        let blocks = olivin_markdown::blocks(&text);
                        blocks
                            .iter()
                            .enumerate()
                            .filter_map(|(i, block)| {
                                let own = text.get(block.own.clone())?;
                                let line = own.lines().next()?.trim();
                                // A block without an id is offered when it can take one; the id is written on taking.
                                let fresh = block.id.is_none().then_some(i);
                                if fresh.is_some() && id_edit(&text, block, "a").text.is_empty() {
                                    return None;
                                }
                                let line = block
                                    .id
                                    .as_deref()
                                    .and_then(|id| line.strip_suffix(&format!("^{id}")))
                                    .unwrap_or(line)
                                    .trim_end();
                                let line = line
                                    .strip_prefix("- ")
                                    .or_else(|| line.strip_prefix("* "))
                                    .or_else(|| line.strip_prefix("+ "))
                                    .or_else(|| {
                                        let (number, rest) = line.split_once(". ")?;
                                        (!number.is_empty() && number.bytes().all(|c| c.is_ascii_digit()))
                                            .then_some(rest)
                                    })
                                    .unwrap_or(line);
                                let line = line
                                    .strip_prefix("[ ] ")
                                    .or_else(|| line.strip_prefix("[x] "))
                                    .or_else(|| line.strip_prefix("[X] "))
                                    .unwrap_or(line);
                                Some(BlockRow {
                                    text: own.to_string(),
                                    fresh,
                                    row: Suggestion {
                                        label: line.chars().take(80).collect(),
                                        detail: block.id.as_ref().map(|id| format!("^{id}")),
                                        insert: block.id.clone().unwrap_or_else(|| fresh_id(&blocks)),
                                        whole: None,
                                    },
                                })
                            })
                            .collect()
                    });
                    self.blocks = Some((path.clone(), rows));
                }
                let Some((_, rows)) = &self.blocks else { return Vec::new() };
                let labels: Vec<_> = rows.iter().map(|r| r.text.as_str()).collect();
                match_names(&request.query, &labels, 50)
                    .into_iter()
                    .filter_map(|m| rows.get(m.index))
                    .map(|r| Suggestion {
                        whole: whole(path, Some(&format!("^{}", r.row.insert)), None, false),
                        ..r.row.clone()
                    })
                    .collect()
            }
            SuggestKind::Tag => {
                let mut tags = index.tags();
                if request.query.is_empty() {
                    tags.sort_by_key(|tag| std::cmp::Reverse(tag.notes));
                }
                let labels: Vec<_> = tags.iter().map(|tag| tag.tag.as_str()).collect();
                match_names(&request.query, &labels, 50)
                    .into_iter()
                    .filter_map(|m| tags.get(m.index))
                    .map(|tag| Suggestion {
                        label: format!("#{}", tag.tag),
                        detail: Some(tag.notes.to_string()),
                        insert: tag.tag.clone(),
                        whole: None,
                    })
                    .collect()
            }
            SuggestKind::Command => command_rows(&request.query, &commands::Hotkeys::new()),
            // Answered by the workspace from the task index (`task_state.rs`).
            SuggestKind::Task { .. } => Vec::new(),
        }
    }
}

pub(crate) fn command_rows(query: &str, hotkeys: &commands::Hotkeys) -> Vec<Suggestion> {
    let commands: Vec<_> = commands::all().iter().filter(|c| commands::is_note_command(c.id)).collect();
    let labels: Vec<_> = commands.iter().map(|c| c.title).collect();
    match_names(query, &labels, labels.len())
        .into_iter()
        .filter_map(|m| commands.get(m.index))
        .map(|command| Suggestion {
            label: command.title.to_string(),
            detail: commands::key_of(command, hotkeys),
            insert: command.id.to_string(),
            whole: None,
        })
        .collect()
}

/// An id of six characters of `a-z0-9` that no block of the note has.
pub(crate) fn fresh_id(blocks: &[Block]) -> String {
    loop {
        let alphabet = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let id: String = (0..6).map(|_| fastrand::choice(alphabet).copied().map_or('a', char::from)).collect();
        if block_by_id(blocks, &id).is_none() {
            return id;
        }
    }
}

fn name(path: &VaultPath) -> String {
    if path.kind() == FileKind::Note { path.stem().to_string() } else { path.file_name().to_string() }
}

fn folder(path: &VaultPath) -> String {
    path.parent().map_or_else(String::new, |path| path.as_str().to_string())
}
