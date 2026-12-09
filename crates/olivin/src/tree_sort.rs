//! File ordering and the timestamp snapshot used by the sidebar.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use olivin_core::VaultPath;
use olivin_vault::{Times, Vault};

pub type TimesByPath = HashMap<VaultPath, Times>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TreeSort {
    #[default]
    Name,
    NameDesc,
    Modified,
    ModifiedAsc,
    Created,
    CreatedAsc,
}

impl TreeSort {
    const OPTIONS: [(Self, &'static str, &'static str); 6] = [
        (Self::Name, "name", "File name (A to Z)"),
        (Self::NameDesc, "name-desc", "File name (Z to A)"),
        (Self::Modified, "modified", "Modified time (new to old)"),
        (Self::ModifiedAsc, "modified-asc", "Modified time (old to new)"),
        (Self::Created, "created", "Created time (new to old)"),
        (Self::CreatedAsc, "created-asc", "Created time (old to new)"),
    ];

    pub(crate) fn options() -> impl Iterator<Item = (Self, &'static str, &'static str)> {
        Self::OPTIONS.into_iter()
    }

    pub(crate) fn as_str(self) -> &'static str {
        Self::options().find(|&(sort, _, _)| sort == self).map_or("name", |(_, key, _)| key)
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::options().find(|&(_, key, _)| key == name).map(|(sort, _, _)| sort)
    }

    pub(crate) fn by_time(self) -> bool {
        !matches!(self, Self::Name | Self::NameDesc)
    }

    pub(crate) fn timestamp(self, path: &VaultPath, times: &TimesByPath) -> Option<SystemTime> {
        match self {
            Self::Name | Self::NameDesc => None,
            Self::Modified | Self::ModifiedAsc => times.get(path)?.modified,
            Self::Created | Self::CreatedAsc => times.get(path)?.created,
        }
    }

    pub(crate) fn compare(
        self,
        a: (Option<SystemTime>, (&str, &str)),
        b: (Option<SystemTime>, (&str, &str)),
    ) -> Ordering {
        let ((a_time, a_name), (b_time, b_name)) = (a, b);
        let name = a_name.cmp(&b_name);
        match self {
            Self::Name => name,
            Self::NameDesc => name.reverse(),
            _ => match (a_time, b_time) {
                (Some(a), Some(b)) if matches!(self, Self::Modified | Self::Created) => b.cmp(&a).then(name),
                (Some(a), Some(b)) => a.cmp(&b).then(name),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => name,
            },
        }
    }
}

#[derive(Default)]
pub(crate) struct SortState {
    pub(crate) requested: TreeSort,
    pub(crate) applied: TreeSort,
    pub(crate) times: TimesByPath,
    revision: u64,
    pending: HashMap<VaultPath, u64>,
    // Publish a complete snapshot, not an intermediate order while reads overlap.
    staged: TimesByPath,
}

impl SortState {
    pub(crate) fn cancel(&mut self) {
        self.requested = self.applied;
        self.pending.clear();
        self.staged.clear();
    }

    pub(crate) fn remove(&mut self, path: &VaultPath) {
        self.pending.remove(path);
        self.staged.remove(path);
        self.times.remove(path);
    }

    pub(crate) fn request(&mut self, paths: &[VaultPath]) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        for path in paths {
            self.staged.remove(path);
            self.pending.insert(path.clone(), self.revision);
        }
        self.revision
    }

    pub(crate) fn receive(&mut self, revision: u64, times: TimesByPath) -> bool {
        let mut accepted = false;
        for (path, times) in times {
            if self.pending.get(&path) == Some(&revision) {
                self.pending.remove(&path);
                self.staged.insert(path, times);
                accepted = true;
            }
        }
        accepted && self.publish()
    }

    pub(crate) fn publish(&mut self) -> bool {
        if !self.pending.is_empty() || (self.applied == self.requested && self.staged.is_empty()) {
            return false;
        }
        self.applied = self.requested;
        self.times.extend(self.staged.drain());
        true
    }

    #[cfg(test)]
    pub(crate) fn pending_for_test(&self) -> bool {
        !self.pending.is_empty()
    }
}

#[cfg(test)]
pub(crate) type TimesTrace = std::sync::Arc<std::sync::Mutex<ReadTrace>>;

#[cfg(test)]
#[derive(Default)]
pub(crate) struct ReadTrace {
    pub(crate) paths: Vec<VaultPath>,
    pub(crate) elapsed: std::time::Duration,
}

pub(crate) fn read_times(root: PathBuf, paths: Vec<VaultPath>, #[cfg(test)] trace: TimesTrace) -> TimesByPath {
    #[cfg(test)]
    let (start, mut asked) = (std::time::Instant::now(), Vec::new());
    let vault = Vault::open(root).ok();
    let times = paths
        .into_iter()
        .map(|path| {
            let times = vault.as_ref().map_or_else(Times::default, |vault| {
                #[cfg(test)]
                asked.push(path.clone());
                vault.times(&path)
            });
            (path, times)
        })
        .collect();
    #[cfg(test)]
    {
        let mut trace = trace.lock().expect("timestamp trace");
        trace.elapsed += start.elapsed();
        trace.paths.extend(asked);
    }
    times
}
