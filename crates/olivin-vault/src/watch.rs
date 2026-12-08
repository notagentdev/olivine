use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use notify::{Event, EventKind, RecursiveMode, Watcher as _};
use olivin_core::VaultPath;

use crate::error::VaultError;
use crate::vault::is_hidden;

/// A burst of file system events for one path within `DEBOUNCE` becomes one event.
const DEBOUNCE: Duration = Duration::from_millis(100);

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
        .spawn(move || debounce(&root, &receiver, on_event))?;
    Ok(Watcher { _watcher: watcher })
}

fn failure(error: notify::Error) -> VaultError {
    VaultError::Io(io::Error::other(error))
}

fn debounce(root: &Path, receiver: &Receiver<notify::Result<Event>>, on_event: impl Fn(VaultEvent)) {
    let mut paths: Vec<VaultPath> = Vec::new();
    let mut rescan = false;
    loop {
        // Wait for a burst to start; the channel closes when the watcher is dropped.
        let Ok(first) = receiver.recv() else {
            return;
        };
        let mut next = Some(first);
        while let Some(event) = next {
            collect(root, event, &mut paths, &mut rescan);
            next = receiver.recv_timeout(DEBOUNCE).ok();
        }
        flush(root, &mut paths, &mut rescan, &on_event);
    }
}

/// Folds one raw event into the pending burst.
fn collect(root: &Path, event: notify::Result<Event>, paths: &mut Vec<VaultPath>, rescan: &mut bool) {
    let Ok(event) = event else {
        *rescan = true;
        return;
    };
    if event.need_rescan() {
        *rescan = true;
    }
    // Access events are reads, not changes.
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    for path in &event.paths {
        let Some(path) = VaultPath::from_fs(root, path) else {
            continue;
        };
        if is_hidden(&path) || paths.contains(&path) {
            continue;
        }
        paths.push(path);
    }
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
