//! The shared, immutable file snapshot queried by the base tabs of one vault.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use olivin_bases::{FileRecord, Files, LinkRef};
use olivin_index::LinkIndex;
use olivin_vault::{Moment, moment_at};

use super::*;

pub(super) struct Records {
    rows: Vec<FileRecord>,
    index: Arc<LinkIndex>,
}

impl Files for Records {
    fn all(&self) -> &[FileRecord] {
        &self.rows
    }

    fn get(&self, path: &VaultPath) -> Option<&FileRecord> {
        self.rows.binary_search_by(|row| row.path.cmp(path)).ok().and_then(|i| self.rows.get(i))
    }

    fn resolve(&self, target: &str, from: &VaultPath) -> Option<VaultPath> {
        self.index.resolve(target, from).cloned()
    }

    fn backlinks(&self, path: &VaultPath) -> Vec<VaultPath> {
        self.index.backlinks(path).into_iter().cloned().collect()
    }
}

#[derive(Default)]
pub(super) struct BaseRecords {
    started: bool,
    running: bool,
    pending: BTreeSet<VaultPath>,
    pub(super) snapshot: Option<Arc<Records>>,
}

impl Workspace {
    pub(super) fn start_base_records(&mut self, cx: &mut Context<Self>) {
        if self.base_records.started {
            return;
        }
        self.base_records.started = true;
        self.base_records.pending.extend(self.session.file_paths().iter().cloned());
        self.build_base_records(cx);
    }

    pub(super) fn queue_base_rescan(&mut self) {
        if self.base_records.started {
            self.base_records.pending.extend(self.session.file_paths().iter().cloned());
        }
    }

    pub(super) fn base_records_changed(&mut self, paths: &[VaultPath], cx: &mut Context<Self>) {
        if !self.base_records.started {
            return;
        }
        self.base_records.pending.extend(paths.iter().cloned());
        if !self.base_records.pending.is_empty() {
            self.build_base_records(cx);
        }
    }

    fn build_base_records(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.base_records;
        if state.running {
            return;
        }
        state.running = true;
        let previous = state.snapshot.clone();
        let index = self.session.link_snapshot();
        let root = self.session.vault().root().to_owned();
        let edits = std::mem::take(&mut state.pending)
            .into_iter()
            .map(|path| {
                let present = self.session.file_paths().binary_search(&path).is_ok();
                (path, present)
            })
            .collect::<Vec<_>>();
        let work = cx.background_executor().spawn(async move { rebuild(&root, previous.as_deref(), index, edits) });
        cx.spawn(async move |this, cx| {
            let records = work.await;
            let _ = this.update(cx, |this, cx| {
                this.base_records.running = false;
                this.base_records.snapshot = Some(Arc::new(records));
                if this.base_records.pending.is_empty() {
                    this.query_bases(None, cx);
                } else {
                    this.build_base_records(cx);
                }
            });
        })
        .detach();
    }
}

fn rebuild(root: &Path, previous: Option<&Records>, index: Arc<LinkIndex>, edits: Vec<(VaultPath, bool)>) -> Records {
    let mut rows: BTreeMap<_, _> =
        previous.into_iter().flat_map(|records| &records.rows).map(|row| (row.path.clone(), row.clone())).collect();
    for (path, present) in edits {
        if present {
            let row = record(root, path.clone(), &index);
            rows.insert(path, row);
        } else {
            rows.remove(&path);
        }
    }
    // Adding or moving a target can change what an untouched note links to.
    let rows = rows
        .into_values()
        .map(|mut row| {
            for link in &mut row.links {
                link.path = index.resolve(&link.target, &row.path).cloned();
            }
            row
        })
        .collect();
    Records { rows, index }
}

fn record(root: &Path, path: VaultPath, index: &LinkIndex) -> FileRecord {
    let disk = path.to_fs(root);
    let metadata = fs::symlink_metadata(&disk).ok().filter(|metadata| metadata.is_file());
    let (properties, tags) = if path.kind() == FileKind::Note && metadata.is_some() {
        fs::read_to_string(&disk).ok().map_or_else(Default::default, |text| {
            let properties = olivin_markdown::properties(&text).into_iter().map(|p| (p.key, p.value)).collect();
            (properties, olivin_markdown::parse(&text).tags)
        })
    } else {
        (Vec::new(), Vec::new())
    };
    let links = index
        .links(&path)
        .iter()
        .map(|link| LinkRef { target: link.target.clone(), display: link.alias.clone(), path: None, embed: link.embed })
        .collect();
    FileRecord {
        path,
        size: metadata.as_ref().map_or(0, fs::Metadata::len),
        created: metadata.as_ref().and_then(|metadata| metadata.created().ok()).and_then(moment),
        modified: metadata.as_ref().and_then(|metadata| metadata.modified().ok()).and_then(moment),
        properties,
        tags,
        links,
    }
}

fn moment(time: SystemTime) -> Option<Moment> {
    Some(moment_at(time.duration_since(UNIX_EPOCH).ok()?.as_secs()))
}
