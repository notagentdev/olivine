//! Changes made on disk by other programs, delivered on the UI thread. Contract: `docs/contracts.md`.

use std::collections::HashSet;
use std::time::Duration;

use gpui::{App, Task};
use olivin_core::VaultPath;
use olivin_vault::{Vault, VaultError, VaultEvent, Watcher};

/// How long a batch keeps collecting after its first event arrived.
const SETTLE: Duration = Duration::from_millis(50);

/// A running watch on a vault. Dropping it stops the watcher and the task.
pub struct LiveVault {
    /// Declared first: dropping it closes the watcher's channel, so its thread ends.
    _watcher: Watcher,
    _task: Task<()>,
}

/// Starts watching `vault`. `on_events` runs on the UI thread with the events
/// that arrived close together, as one batch, already passed through [`coalesce`].
pub fn watch(
    vault: &Vault,
    cx: &mut App,
    mut on_events: impl FnMut(Vec<VaultEvent>, &mut App) + 'static,
) -> Result<LiveVault, VaultError> {
    let (sender, receiver) = async_channel::unbounded();
    // The callback runs on the watcher thread: hand the event over, nothing more.
    let watcher = vault.watch(move |event| {
        let _ = sender.send_blocking(event);
    })?;
    let task = cx.spawn(async move |cx| {
        while let Ok(first) = receiver.recv().await {
            cx.background_executor().timer(SETTLE).await;
            let mut events = vec![first];
            while let Ok(event) = receiver.try_recv() {
                events.push(event);
            }
            let batch = coalesce(events);
            // Fails only when the app is gone, and then the task goes with it.
            if cx.update(|app| on_events(batch, app)).is_err() {
                return;
            }
        }
    });
    Ok(LiveVault { _watcher: watcher, _task: task })
}

/// For each path only its last event survives, in the order of those last events.
/// A batch that contains [`VaultEvent::Rescan`] becomes `[Rescan]`.
pub fn coalesce(mut events: Vec<VaultEvent>) -> Vec<VaultEvent> {
    if events.iter().any(|event| matches!(event, VaultEvent::Rescan)) {
        return vec![VaultEvent::Rescan];
    }
    let keep: Vec<_> = {
        let mut seen = HashSet::new();
        events.iter().rev().map(|event| path_of(event).is_some_and(|path| seen.insert(path))).collect()
    };
    let mut keep = keep.into_iter().rev();
    events.retain(|_| keep.next().unwrap_or_default());
    events
}

/// The path an event is about, unless it is about the whole vault.
fn path_of(event: &VaultEvent) -> Option<&VaultPath> {
    #[cfg(test)]
    PATH_VISITS.set(PATH_VISITS.get() + 1);
    match event {
        VaultEvent::Changed(path) | VaultEvent::Removed(path) => Some(path),
        VaultEvent::Rescan => None,
    }
}

/// What to do with a document that is open when `disk_text` arrives for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskChange {
    /// Same text: the app's own save came back.
    Ignore,
    /// Different text and no unsaved edits: take the disk text.
    Reload,
    /// Different text and unsaved edits: keep the user's text and tell them.
    Conflict,
}

/// Decides what a change on disk means for a document that is open.
pub fn disk_change(open_text: &str, dirty: bool, disk_text: &str) -> DiskChange {
    if open_text == disk_text {
        DiskChange::Ignore
    } else if dirty {
        DiskChange::Conflict
    } else {
        DiskChange::Reload
    }
}

#[cfg(test)]
thread_local! {
    static PATH_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(name: &str) -> VaultPath {
        VaultPath::new(name).expect(name)
    }

    fn changed(name: &str) -> VaultEvent {
        VaultEvent::Changed(path(name))
    }

    fn removed(name: &str) -> VaultEvent {
        VaultEvent::Removed(path(name))
    }

    #[test]
    fn a_rescan_has_no_specific_path() {
        assert_eq!(path_of(&VaultEvent::Rescan), None);
    }

    #[test]
    fn coalesce_of_nothing_is_nothing() {
        assert_eq!(coalesce(Vec::new()), Vec::new());
    }

    #[test]
    fn coalesce_keeps_one_of_two_equal_events() {
        assert_eq!(coalesce(vec![changed("a.md"), changed("a.md")]), vec![changed("a.md")]);
    }

    #[test]
    fn coalesce_keeps_the_last_event_of_a_path() {
        assert_eq!(coalesce(vec![changed("a.md"), removed("a.md")]), vec![removed("a.md")]);
        assert_eq!(coalesce(vec![removed("a.md"), changed("a.md")]), vec![changed("a.md")]);
    }

    #[test]
    fn coalesce_orders_paths_by_their_last_event() {
        let events = vec![changed("a.md"), changed("b.md"), changed("c.md"), changed("a.md")];
        assert_eq!(coalesce(events), vec![changed("b.md"), changed("c.md"), changed("a.md")]);
    }

    #[test]
    fn coalesce_checks_each_event_path_once_in_a_large_batch() {
        let changes = (0..4096).map(|i| changed(&format!("{i}.md")));
        let removals: Vec<_> = (0..4096).rev().map(|i| removed(&format!("{i}.md"))).collect();
        let batch: Vec<_> = changes.chain(removals.iter().cloned()).collect();
        let count = batch.len();
        PATH_VISITS.set(0);
        assert_eq!(coalesce(batch), removals);
        assert_eq!(PATH_VISITS.get(), count);
    }

    #[test]
    fn coalesce_replaces_a_batch_with_a_rescan() {
        let rescan = vec![VaultEvent::Rescan];
        assert_eq!(coalesce(vec![VaultEvent::Rescan, changed("a.md")]), rescan);
        assert_eq!(coalesce(vec![changed("a.md"), VaultEvent::Rescan, removed("b.md")]), rescan);
        assert_eq!(coalesce(vec![changed("a.md"), VaultEvent::Rescan]), rescan);
    }

    #[test]
    fn disk_change_ignores_the_apps_own_save() {
        assert_eq!(disk_change("text", true, "text"), DiskChange::Ignore);
        assert_eq!(disk_change("text", false, "text"), DiskChange::Ignore);
    }

    #[test]
    fn disk_change_reloads_or_conflicts() {
        assert_eq!(disk_change("mine", false, "theirs"), DiskChange::Reload);
        assert_eq!(disk_change("mine", true, "theirs"), DiskChange::Conflict);
    }
}
