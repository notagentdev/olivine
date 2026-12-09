//! Answers to editor suggestion requests.

use std::collections::BTreeSet;

use olivin_core::{FileKind, VaultPath};
use olivin_editor::{SuggestKind, SuggestRequest, Suggestion};
use olivin_index::match_names;

use crate::{Session, commands, palette};

struct Name {
    path: VaultPath,
    label: String,
    alias: bool,
    detail: String,
}

#[derive(Default)]
pub(crate) struct Cache {
    names: Option<Vec<Name>>,
    blocks: Option<(VaultPath, Vec<(String, Suggestion)>)>,
}

impl Cache {
    pub(crate) fn clear(&mut self) {
        self.names = None;
        self.blocks = None;
    }

    pub(crate) fn answer(
        &mut self,
        session: &Session,
        from: &VaultPath,
        request: &SuggestRequest,
        recent: &[VaultPath],
        block_text: impl FnOnce(&VaultPath) -> Option<String>,
    ) -> Vec<Suggestion> {
        let index = session.index();
        match &request.kind {
            SuggestKind::Link | SuggestKind::Embed => {
                if request.query.is_empty() {
                    let mut seen = BTreeSet::new();
                    return recent
                        .iter()
                        .filter(|path| *path != from && seen.insert((*path).clone()))
                        .take(50)
                        .map(|path| Suggestion {
                            label: name(path),
                            detail: Some(folder(path)),
                            insert: index.link_text(path, from),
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
                if matches!(request.kind, SuggestKind::Embed) {
                    matches.sort_by(|a, b| {
                        b.score.cmp(&a.score).then_with(|| {
                            let note = |i: usize| names.get(i).is_some_and(|n| n.path.kind() == FileKind::Note);
                            note(a.index).cmp(&note(b.index))
                        })
                    });
                }
                let mut seen = BTreeSet::new();
                matches
                    .into_iter()
                    .filter_map(|m| {
                        let name = names.get(m.index)?;
                        if !seen.insert(name.path.clone()) {
                            return None;
                        }
                        let target = index.link_text(&name.path, from);
                        Some(Suggestion {
                            label: name.label.clone(),
                            detail: Some(name.detail.clone()),
                            insert: if name.alias { format!("{target}|{}", name.label) } else { target },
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
                    })
                    .collect()
            }
            SuggestKind::Block { target } => {
                let path = if target.is_empty() { Some(from) } else { index.resolve(target, from) };
                let Some(path) = path else {
                    self.blocks = None;
                    return Vec::new();
                };
                if self.blocks.as_ref().is_none_or(|(cached, _)| cached != path) {
                    let rows = block_text(path).map_or_else(Vec::new, |text| {
                        olivin_markdown::blocks(&text)
                            .into_iter()
                            .filter_map(|block| {
                                let id = block.id?;
                                let own = text.get(block.own)?;
                                let line = own.lines().next()?.trim();
                                let line = line.strip_suffix(&format!("^{id}")).unwrap_or(line).trim_end();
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
                                Some((
                                    own.to_string(),
                                    Suggestion {
                                        label: line.chars().take(80).collect(),
                                        detail: Some(format!("^{id}")),
                                        insert: id,
                                    },
                                ))
                            })
                            .collect()
                    });
                    self.blocks = Some((path.clone(), rows));
                }
                let Some((_, rows)) = &self.blocks else { return Vec::new() };
                let labels: Vec<_> = rows.iter().map(|(text, _)| text.as_str()).collect();
                match_names(&request.query, &labels, 50)
                    .into_iter()
                    .filter_map(|m| rows.get(m.index).map(|(_, row)| row.clone()))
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
                    })
                    .collect()
            }
            SuggestKind::Command => {
                let commands: Vec<_> = commands::all().iter().filter(|c| c.id.starts_with("editor:")).collect();
                let labels: Vec<_> = commands.iter().map(|c| c.title).collect();
                match_names(&request.query, &labels, 50)
                    .into_iter()
                    .filter_map(|m| commands.get(m.index))
                    .map(|command| Suggestion {
                        label: command.title.to_string(),
                        detail: command.key.map(|key| palette::key_chips(key).join(" ")),
                        insert: command.id.to_string(),
                    })
                    .collect()
            }
        }
    }
}

fn name(path: &VaultPath) -> String {
    if path.kind() == FileKind::Note { path.stem().to_string() } else { path.file_name().to_string() }
}

fn folder(path: &VaultPath) -> String {
    path.parent().map_or_else(String::new, |path| path.as_str().to_string())
}
