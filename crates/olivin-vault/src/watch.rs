use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecursiveMode, Watcher as _};
use olivin_core::VaultPath;

use crate::error::VaultError;
use crate::vault::is_hidden;

/// A burst of file system events for one path within `DEBOUNCE` becomes one event.
const DEBOUNCE: Duration = Duration::from_millis(100);
const MAX_BATCH: Duration = Duration::from_millis(500);

/// What changed in a vault, as reported by [`Watcher`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultEvent {
    /// A file was created or modified.
    Changed(VaultPath),
    /// A file was deleted. A rename is `Removed(old)` plus `Changed(new)`.
    Removed(VaultPath),
    /// Events were lost or a folder moved: run `scan` again.
    Rescan,
}

/// Watches a vault. Watching stops when this is dropped.
#[derive(Debug)]
pub struct Watcher {
    _watcher: notify::RecommendedWatcher,
}

/// Starts watching `root`. The debounce runs on its own thread and owns the
/// pending state, so no lock is shared between threads.
pub(crate) fn spawn(root: PathBuf, on_event: impl Fn(VaultEvent) + Send + 'static) -> Result<Watcher, VaultError> {
    let (sender, receiver) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(sender).map_err(failure)?;
    watcher.watch(&root, RecursiveMode::Recursive).map_err(failure)?;
    thread::Builder::new()
        .name("olivin-vault-watch".to_string())
        .spawn(move || debounce(&root, |wait| receive(&receiver, wait), Instant::now, on_event))?;
    Ok(Watcher { _watcher: watcher })
}

#[test]
fn watch_failure_keeps_the_notify_error() {
    let VaultError::Io(error) = failure(notify::Error::generic("bad watch")) else { panic!("expected I/O error") };
    assert!(error.get_ref().unwrap().is::<notify::Error>());
    assert!(error.to_string().contains("bad watch"));
}

fn failure(error: notify::Error) -> VaultError {
    VaultError::Io(io::Error::other(error))
}

fn receive(receiver: &Receiver<notify::Result<Event>>, wait: Option<Duration>) -> Option<notify::Result<Event>> {
    match wait {
        Some(wait) => receiver.recv_timeout(wait).ok(),
        None => receiver.recv().ok(),
    }
}

fn debounce(
    root: &Path,
    mut receive: impl FnMut(Option<Duration>) -> Option<notify::Result<Event>>,
    now: impl Fn() -> Instant,
    on_event: impl Fn(VaultEvent),
) {
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    let mut rescan = false;
    while let Some(first) = receive(None) {
        let start = now();
        if !collect(root, first, &mut paths, &mut seen, &mut rescan) {
            continue;
        }
        let cap = start + MAX_BATCH;
        let mut deadline = start + DEBOUNCE;
        loop {
            let wait = deadline.saturating_duration_since(now());
            if wait.is_zero() {
                break;
            }
            let Some(event) = receive(Some(wait)) else { break };
            if collect(root, event, &mut paths, &mut seen, &mut rescan) {
                deadline = cap.min(now() + DEBOUNCE);
            }
        }
        flush(root, &mut paths, &mut rescan, &on_event);
        seen.clear();
    }
}

/// Folds one raw event into the pending burst and reports whether it was relevant.
fn collect(
    root: &Path,
    event: notify::Result<Event>,
    paths: &mut Vec<VaultPath>,
    seen: &mut HashSet<VaultPath>,
    rescan: &mut bool,
) -> bool {
    let Ok(event) = event else {
        *rescan = true;
        return true;
    };
    let mut relevant = event.need_rescan();
    *rescan |= relevant;
    // Access events are reads, not changes.
    if matches!(event.kind, EventKind::Access(_)) {
        return relevant;
    }
    for path in &event.paths {
        let Some(path) = VaultPath::from_fs(root, path) else {
            continue;
        };
        if is_hidden(&path) {
            continue;
        }
        relevant = true;
        if seen.insert(path.clone()) {
            paths.push(path);
        }
    }
    relevant
}

/// Emits what the paths look like now: a rename arrives as one path that is gone
/// and one that is new, and only the file system knows which is which.
fn flush(root: &Path, paths: &mut Vec<VaultPath>, rescan: &mut bool, on_event: &impl Fn(VaultEvent)) {
    let mut events = Vec::new();
    for path in paths.drain(..) {
        let absolute = path.to_fs(root);
        if !absolute.try_exists().unwrap_or(false) {
            events.push(VaultEvent::Removed(path));
        } else if absolute.is_dir() {
            *rescan = true;
        } else {
            events.push(VaultEvent::Changed(path));
        }
    }
    if *rescan {
        *rescan = false;
        on_event(VaultEvent::Rescan);
    } else {
        events.into_iter().for_each(on_event);
    }
}

#[cfg(test)]
mod watch_tests {
    use std::cell::Cell;

    use super::*;

    fn burst(root: &Path, events: impl IntoIterator<Item = notify::Result<Event>>) -> Vec<VaultEvent> {
        let mut events = events.into_iter();
        let reported = std::cell::RefCell::new(Vec::new());
        let fixed = Instant::now();
        debounce(root, |_| events.next(), || fixed, |event| reported.borrow_mut().push(event));
        reported.into_inner()
    }

    #[test]
    fn rename_burst_reports_each_visible_path_once_in_its_final_state() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let old = VaultPath::new("old.md").unwrap();
        let new = VaultPath::new("工作 1.md").unwrap();
        std::fs::write(new.to_fs(root), "note").unwrap();
        let rename = Event::new(EventKind::Modify(notify::event::ModifyKind::Name(notify::event::RenameMode::Both)))
            .add_path(old.to_fs(root))
            .add_path(new.to_fs(root));
        let hidden = Event::new(EventKind::Any).add_path(root.join(".trash").join("old.md"));
        assert_eq!(
            burst(root, [Ok(rename.clone()), Ok(hidden), Ok(rename)]),
            [VaultEvent::Removed(old), VaultEvent::Changed(new)]
        );
    }

    #[test]
    fn a_folder_change_or_lost_events_replace_partial_updates_with_one_rescan() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let folder = root.join("moved");
        std::fs::create_dir(&folder).unwrap();
        for event in [Ok(Event::new(EventKind::Any).add_path(folder)), Err(notify::Error::generic("lost events"))] {
            let removed = Event::new(EventKind::Any).add_path(root.join("old.md"));
            assert_eq!(burst(root, [Ok(removed), event]), [VaultEvent::Rescan]);
        }
    }

    #[test]
    fn collect_uses_seen_index_and_keeps_first_observed_order() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut paths = Vec::new();
        let mut seen = HashSet::from([VaultPath::new("seen.md").unwrap()]);
        let mut rescan = false;
        let event = Event::new(EventKind::Any)
            .add_path(root.join("b.md"))
            .add_path(root.join("seen.md"))
            .add_path(root.join("a.md"))
            .add_path(root.join("b.md"));
        collect(root, Ok(event), &mut paths, &mut seen, &mut rescan);
        assert_eq!(paths, [VaultPath::new("b.md").unwrap(), VaultPath::new("a.md").unwrap()]);
        assert_eq!(seen.len(), 3);
    }

    #[test]
    fn ignored_events_do_not_delay_flush_and_relevant_events_cannot_starve_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let note = root.join("note.md");
        for (noise, flush_at) in [
            (Event::new(EventKind::Any).add_path(root.join(".git").join("index")), 100),
            (Event::new(EventKind::Access(notify::event::AccessKind::Read)).add_path(note.clone()), 100),
            (Event::new(EventKind::Any).add_path(note.clone()), 500),
        ] {
            let start = Instant::now();
            let elapsed = Cell::new(Duration::ZERO);
            let mut first = Some(Event::new(EventKind::Any).add_path(note.clone()));
            let event_after = Duration::from_millis(50);
            let flushed = Cell::new(None);
            debounce(
                root,
                |wait| match wait {
                    None => first.take().map(Ok),
                    Some(wait) => {
                        elapsed.set(elapsed.get() + wait.min(event_after));
                        (wait >= event_after && elapsed.get() < Duration::from_secs(2)).then(|| Ok(noise.clone()))
                    }
                },
                || start + elapsed.get(),
                |event| {
                    assert_eq!(event, VaultEvent::Removed(VaultPath::new("note.md").unwrap()));
                    assert!(flushed.replace(Some(elapsed.get())).is_none());
                },
            );
            assert_eq!(flushed.get(), Some(Duration::from_millis(flush_at)));
        }
    }
}
