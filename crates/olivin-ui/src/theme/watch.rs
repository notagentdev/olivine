//! A watch on the folder of theme files.
//!
//! A theme file is meant to be edited while the app runs: when it is saved, the
//! colours change. The watch is the platform's own (FSEvents, inotify, a reader
//! thread on Windows) so a save is heard at once instead of by polling.

use std::path::Path;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

/// Calls `changed` on every change inside `folder`.
///
/// `None` when the folder cannot be watched: the themes still load and still
/// show, they just do not follow a save by themselves.
pub fn watch(folder: &Path, changed: impl Fn() + Send + 'static) -> Option<RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        // A watch that reports trouble has nothing to re-read; a real save comes
        // as an event of its own.
        if event.is_ok() {
            changed();
        }
    })
    .ok()?;
    watcher.watch(folder, RecursiveMode::NonRecursive).ok()?;
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    fn temporary_folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("olivin-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("failed to create the test folder");
        folder
    }

    #[test]
    fn a_save_in_the_folder_is_heard() {
        let folder = temporary_folder("save");
        let (sender, receiver) = mpsc::channel();
        let _watcher = watch(&folder, move || {
            let _ = sender.send(());
        })
        .expect("failed to watch the folder");

        std::fs::write(folder.join("mine.json"), "{}").expect("failed to write the theme file");

        receiver.recv_timeout(Duration::from_secs(5)).expect("the watch never heard the save");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_folder_that_is_not_there_is_not_watched() {
        let folder = std::env::temp_dir().join("olivin-watch-absent").join("never");
        assert!(watch(&folder, || {}).is_none());
    }
}
