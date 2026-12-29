//! The pages the web viewer has shown, by day, kept in the app's data folder and not in the vault.
//! Contract: `docs/contracts.md`, "Stage 26: the web viewer", history.
//!
//! One history serves the whole app: a [`Shared`] global holds it, every window reads and writes it, and one file of
//! the data folder holds it between runs. The file is written away from the window, so recording a page never waits.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike};
use gpui::{App, Global};
use serde_json::{Value, json};

/// The name of the file the pages live in, inside the data folder of the app.
pub(crate) const FILE: &str = "web-history.json";

/// One visit: what the page was called and where it was, and when it was shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Page {
    pub id: u64,
    pub title: String,
    pub address: String,
    /// The second of the visit, since the epoch.
    pub at: i64,
}

impl Page {
    /// What the list shows of the page: its title, else its address.
    pub(crate) fn name(&self) -> &str {
        let title = self.title.trim();
        if title.is_empty() { &self.address } else { title }
    }

    fn from_json(value: &Value) -> Option<Self> {
        let address = value.get("address").and_then(Value::as_str)?.trim();
        if address.is_empty() || address == "about:blank" {
            return None;
        }
        Some(Self {
            id: 0,
            title: value.get("title").and_then(Value::as_str).unwrap_or_default().to_owned(),
            address: address.to_owned(),
            at: value.get("at").and_then(Value::as_i64).unwrap_or_default(),
        })
    }
}

/// One day of visits, newest visit first.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Day {
    pub label: String,
    pub pages: Vec<Page>,
}

/// The visits of the web viewer, newest first, and the folder they live in.
#[derive(Debug, Default)]
pub(crate) struct History {
    /// The data folder of the app, where the file goes; `None` in a history that is never written.
    folder: Option<PathBuf>,
    /// Whether the pages are kept: the setting "Keep history".
    keep: bool,
    pages: Vec<Page>,
    next_id: u64,
    /// The number of the newest snapshot.
    changes: u64,
    /// The number of the newest snapshot on disk, held while the file is written.
    written: Arc<Mutex<u64>>,
}

impl History {
    /// A history that is never written.
    pub(crate) fn in_memory() -> Self {
        Self::default()
    }

    #[cfg(test)]
    /// The history the app keeps in its data folder. `keep` is the setting "Keep history": off, the pages of this
    /// run are known but never written, and the file of a run before is forgotten.
    pub(crate) fn in_app_data(folder: Option<&Path>, keep: bool) -> Self {
        let mut history = Self { folder: folder.map(Path::to_path_buf), keep, ..Self::default() };
        history.merge_file();
        history
    }

    /// The file the visits are written to, when they are kept.
    pub(crate) fn file(&self) -> Option<PathBuf> {
        match (&self.folder, self.keep) {
            (Some(folder), true) => Some(folder.join(FILE)),
            _ => None,
        }
    }

    pub(crate) fn pages(&self) -> &[Page] {
        &self.pages
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// Takes what the file holds behind what this run has seen. Read once, when the app finds its data folder again.
    fn merge_file(&mut self) {
        let Some(file) = self.file() else { return };
        let mut known = HashMap::new();
        for page in &self.pages {
            *known.entry((page.address.clone(), page.at)).or_insert(0usize) += 1;
        }
        for mut page in read(&file).unwrap_or_default() {
            if let Some(count) = known.get_mut(&(page.address.clone(), page.at))
                && *count > 0
            {
                *count -= 1;
                continue;
            }
            self.next_id += 1;
            page.id = self.next_id;
            self.pages.push(page);
        }
        self.sort();
    }

    /// Records one visit and returns its identity for later title updates.
    pub(crate) fn record(&mut self, title: &str, address: &str, at: i64) -> Option<u64> {
        let address = address.trim();
        if address.is_empty() || address == "about:blank" {
            return None;
        }
        self.next_id += 1;
        let id = self.next_id;
        // Coalesce consecutive loads without reusing the old title callback's identity.
        if self.pages.first().is_some_and(|page| page.address == address) {
            self.pages.remove(0);
        }
        self.pages.insert(0, Page { id, title: title.trim().to_owned(), address: address.to_owned(), at });
        self.sort();
        Some(id)
    }

    fn title(&mut self, id: u64, title: &str) -> bool {
        let Some(page) = self.pages.iter_mut().find(|page| page.id == id) else { return false };
        page.title = title.trim().to_owned();
        true
    }

    /// Newest visit first; visits of the same second keep the order they came in.
    fn sort(&mut self) {
        self.pages.sort_by(|one, other| other.at.cmp(&one.at));
    }

    #[cfg(test)]
    /// The visits whose title or address has `query` in it, newest first; an empty query gives every visit.
    pub(crate) fn search(&self, query: &str) -> Vec<Page> {
        matching(&self.pages, query)
    }

    /// Forgets exactly one visit; false when it was already removed.
    pub(crate) fn remove(&mut self, id: u64) -> bool {
        let Some(index) = self.pages.iter().position(|page| page.id == id) else {
            return false;
        };
        self.pages.remove(index);
        true
    }

    pub(crate) fn clear(&mut self) {
        self.pages.clear();
    }

    /// Deletes the file, at the end of the app: it goes whether the pages were kept or not.
    pub(crate) fn forget_file(&self) {
        let Some(folder) = &self.folder else { return };
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        // A write still waiting for its turn must not bring the file back.
        *written = self.changes;
        let _ = fs::remove_file(folder.join(FILE));
    }
}

/// The visits of `pages` whose title or address has `query` in it, in their order; an empty query gives them all.
pub(crate) fn matching(pages: &[Page], query: &str) -> Vec<Page> {
    let query = query.trim().to_lowercase();
    pages
        .iter()
        .filter(|page| {
            query.is_empty()
                || page.title.to_lowercase().contains(&query)
                || page.address.to_lowercase().contains(&query)
        })
        .cloned()
        .collect()
}

/// The visited pages whose title or address has `query` in it, each once, the best match first: the start of the
/// address, then the host, the title, the rest of the address; the more often and the newer first among equals.
pub(crate) fn suggestions(pages: &[Page], query: &str) -> Vec<Page> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    // The pages come newest first, so the first of an address is its newest, and the sort keeps that order.
    let mut found: Vec<(u8, usize, &Page)> = Vec::new();
    let mut seen = HashMap::new();
    for page in pages {
        if let Some(&index) = seen.get(page.address.as_str()) {
            if let Some((_, visits, _)) = found.get_mut(index) {
                *visits += 1;
            }
            continue;
        }
        let address = page.address.to_lowercase();
        let bare = address.split_once("://").map_or(address.as_str(), |(_, rest)| rest);
        let bare = bare.strip_prefix("www.").unwrap_or(bare);
        let title = page.title.to_lowercase();
        let rank = if bare.starts_with(&query) || address.starts_with(&query) {
            0
        } else if bare.split('/').next().is_some_and(|host| host.contains(&query)) {
            1
        } else if title.contains(&query) {
            2
        } else if address.contains(&query) {
            3
        } else {
            continue;
        };
        seen.insert(page.address.as_str(), found.len());
        found.push((rank, 1, page));
    }
    found.sort_by(|one, other| one.0.cmp(&other.0).then(other.1.cmp(&one.1)));
    found.into_iter().map(|(_, _, page)| page.clone()).collect()
}

/// The pages of one tab, in the order its back and forward go through them.
#[derive(Debug, Default)]
pub(crate) struct Trail {
    /// Title and address.
    pages: Vec<(String, String)>,
    at: usize,
    /// A step of ours runs: the next address is that of the page it went to.
    stepping: bool,
}

impl Trail {
    pub(crate) fn visit(&mut self, address: &str) {
        let stepped = std::mem::take(&mut self.stepping);
        if address.is_empty() || address == "about:blank" {
            return;
        }
        if let Some(page) = self.pages.get_mut(self.at) {
            if stepped {
                page.1 = address.to_owned();
            }
            if page.1 == address {
                return;
            }
            self.pages.truncate(self.at + 1);
        }
        self.pages.push((String::new(), address.to_owned()));
        self.at = self.pages.len() - 1;
    }

    pub(crate) fn title(&mut self, title: &str) {
        if let Some(page) = self.pages.get_mut(self.at) {
            page.0 = title.to_owned();
        }
    }

    /// Goes `steps` on; false when there is no such page.
    pub(crate) fn step(&mut self, steps: isize) -> bool {
        let Some(at) = self.at.checked_add_signed(steps).filter(|at| *at < self.pages.len()) else { return false };
        self.at = at;
        self.stepping = true;
        true
    }

    /// How far the neighbor with `address` is: the web view may have gone there by itself.
    pub(crate) fn neighbor(&self, address: &str) -> Option<isize> {
        if self.stepping {
            return None;
        }
        [-1, 1].into_iter().find(|step| {
            let at = self.at.checked_add_signed(*step);
            at.and_then(|at| self.pages.get(at)).is_some_and(|page| page.1 == address)
        })
    }

    /// The pages before (`back`) or after the shown one, nearest first: the steps to each, its title and address.
    pub(crate) fn list(&self, back: bool) -> Vec<(isize, String, String)> {
        let count = if back { self.at } else { self.pages.len().saturating_sub(self.at + 1) };
        (1..=count)
            .filter_map(|far| {
                let steps = isize::try_from(far).ok()?;
                let steps = if back { -steps } else { steps };
                let (title, address) = self.pages.get(self.at.checked_add_signed(steps)?)?;
                Some((steps, title.clone(), address.clone()))
            })
            .collect()
    }
}

/// Writes the pages to `path`, away from a window. Never fails loudly: a history that cannot be written is a
/// history of this session.
pub(crate) fn write(pages: &[Page], path: &Path) {
    let pages: Vec<Value> =
        pages.iter().map(|page| json!({"title": page.title, "address": page.address, "at": page.at})).collect();
    let text = json!({ "pages": pages }).to_string();
    if let Some(folder) = path.parent() {
        let _ = fs::create_dir_all(folder);
    }
    let written = path.with_extension("json.new");
    let _ = fs::write(&written, text).and_then(|()| fs::rename(&written, path));
}

fn read(path: &Path) -> Option<Vec<Page>> {
    let text = fs::read_to_string(path).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let pages = json.get("pages").and_then(Value::as_array)?;
    Some(pages.iter().filter_map(Page::from_json).collect())
}

/// The one history of the app: every window shows the same pages and writes the same file.
pub(crate) struct Shared(RefCell<History>);

impl Default for Shared {
    fn default() -> Self {
        Self(RefCell::new(History::in_memory()))
    }
}

impl Global for Shared {}

/// Installs the one history of the app, once.
pub(crate) fn init(cx: &mut App) {
    if cx.try_global::<Shared>().is_none() {
        cx.set_global(Shared::default());
    }
}

fn with<R>(cx: &App, read: impl FnOnce(&mut History) -> R) -> R {
    // A window built before `init` ran gets the history here rather than a panic.
    if cx.try_global::<Shared>().is_none() {
        return read(&mut History::in_memory());
    }
    let shared = cx.global::<Shared>();
    let mut history = shared.0.borrow_mut();
    read(&mut history)
}

/// The pages of the app, newest first.
pub(crate) fn pages(cx: &App) -> Vec<Page> {
    with(cx, |history| history.pages().to_vec())
}

/// What the file has to hold after one change. Writes may run in any order: the last change wins.
pub(crate) struct Snapshot {
    file: PathBuf,
    pages: Vec<Page>,
    change: u64,
    written: Arc<Mutex<u64>>,
}

impl Snapshot {
    /// Writes the pages, unless a later change is on disk already. Waits for a write that runs.
    pub(crate) fn write(self) {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if self.change > *written {
            write(&self.pages, &self.file);
            *written = self.change;
        }
    }
}

/// `None` when the pages are not kept.
fn snapshot(history: &mut History) -> Option<Snapshot> {
    let file = history.file()?;
    history.changes += 1;
    Some(Snapshot { file, pages: history.pages().to_vec(), change: history.changes, written: history.written.clone() })
}

/// Reads the data folder again: the setting "Keep history" may have changed, and so may the folder.
pub(crate) fn sync(cx: &App, folder: Option<&Path>, keep: bool) -> Option<Snapshot> {
    with(cx, |history| {
        let wanted = (folder.map(Path::to_path_buf), keep);
        if wanted == (history.folder.clone(), history.keep) {
            return None;
        }
        history.folder = wanted.0;
        history.keep = wanted.1;
        if keep {
            history.merge_file();
        } else {
            // Nothing is kept, so nothing of the pages stays on disk either.
            history.clear();
            history.forget_file();
        }
        // Nothing to write yet makes no folder.
        if history.pages.is_empty() { None } else { snapshot(history) }
    })
}

/// Records a visit of `address`, then tells the caller what to write away from the window.
pub(crate) fn record(cx: &App, title: &str, address: &str, at: i64) -> (Option<u64>, Option<Snapshot>) {
    with(cx, |history| {
        let id = history.record(title, address, at);
        let saved = id.and_then(|_| snapshot(history));
        (id, saved)
    })
}

pub(crate) fn title(cx: &App, id: u64, title: &str) -> Option<Snapshot> {
    with(cx, |history| history.title(id, title).then(|| snapshot(history)).flatten())
}

/// Forgets the exact visit; what to write when there was one.
pub(crate) fn remove(cx: &App, id: u64) -> Option<Snapshot> {
    with(cx, |history| history.remove(id).then(|| snapshot(history)).flatten())
}

/// Forgets every visit; what to write.
pub(crate) fn clear(cx: &App) -> Option<Snapshot> {
    with(cx, |history| {
        history.clear();
        snapshot(history)
    })
}

/// The end of the app: "Clear history when the app ends" forgets every page and deletes the file, whether the pages
/// were kept or not.
pub(crate) fn forget_at_end(cx: &App) {
    with(cx, |history| {
        history.clear();
        history.forget_file();
    });
}

/// The end of the app: writes the pages now, when they are kept.
pub(crate) fn flush(cx: &App) {
    if let Some(snapshot) = with(cx, snapshot) {
        snapshot.write();
    }
}

/// The visits by day, newest day first: "Today", "Yesterday", then the date of the day.
pub(crate) fn by_day(pages: &[Page], now: i64) -> Vec<Day> {
    let today = local_day(now);
    let mut days: Vec<Day> = Vec::new();
    for page in pages {
        let day = local_day(page.at);
        let label = day_label(day, today);
        match days.last_mut() {
            Some(last) if last.label == label => last.pages.push(page.clone()),
            _ => days.push(Day { label, pages: vec![page.clone()] }),
        }
    }
    days
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn local_day(at: i64) -> Option<NaiveDate> {
    DateTime::from_timestamp(at, 0).map(|utc| utc.with_timezone(&Local).date_naive())
}

/// The second this computer's clock shows: what a visit is kept with.
pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_secs()).unwrap_or_default())
        .unwrap_or_default()
}

/// The local day of `at` as `2025-03-01`: what the `created` property of a saved page holds.
pub(crate) fn day(at: i64) -> String {
    local_day(at).unwrap_or_else(|| Local::now().date_naive()).to_string()
}

/// The local time of the day of `at`, `14:05`: what a visit with its day shows.
pub(crate) fn clock(at: i64) -> String {
    let Some(time) = DateTime::from_timestamp(at, 0).map(|utc| utc.with_timezone(&Local)) else {
        return String::new();
    };
    format!("{:02}:{:02}", time.hour(), time.minute())
}

fn day_label(day: Option<NaiveDate>, today: Option<NaiveDate>) -> String {
    let (Some(day), Some(today)) = (day, today) else {
        return "Earlier".to_owned();
    };
    if day == today {
        return "Today".to_owned();
    }
    if today.pred_opt() == Some(day) {
        return "Yesterday".to_owned();
    }
    let month = MONTHS.get(usize::try_from(day.month0()).unwrap_or(11)).copied().unwrap_or_default();
    format!("{month} {}, {}", day.day(), day.year())
}

#[cfg(test)]
#[path = "web_history_tests.rs"]
mod tests;
