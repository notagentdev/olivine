//! A clone of a repository into a new folder, with its progress and a way to stop it.

use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::{Git, GitError};

/// How far a clone is: the step Git names and its percentage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneProgress {
    /// `Receiving objects`, `Resolving deltas`, …
    pub step: String,
    pub percent: u8,
}

/// The step and percentage of one line of Git's progress, `Receiving objects:  45% (9/20)`. Git has no machine form of
/// its progress; with `LC_ALL=C` the line has this shape.
fn progress(line: &str) -> Option<CloneProgress> {
    let line = line.strip_prefix("remote: ").unwrap_or(line);
    let (step, rest) = line.split_once(':')?;
    let (number, _) = rest.trim_start().split_once('%')?;
    Some(CloneProgress { step: step.trim().to_owned(), percent: number.trim().parse().ok()? })
}

/// Clones `url` into `folder`, which must not exist or be empty. `env` is the environment of the password helper.
/// `cancel` stops the clone and takes away what it wrote.
pub fn clone(
    url: &str,
    folder: &Path,
    env: Vec<(String, String)>,
    mut on_progress: impl FnMut(CloneProgress),
    cancel: &AtomicBool,
) -> Result<(), GitError> {
    let failed = |error: io::Error| GitError::Failed(error.to_string());
    let folder = std::path::absolute(folder).map_err(failed)?;
    let parent = folder.parent().ok_or_else(|| GitError::Failed("Choose a folder for the clone".into()))?;
    let existed = folder.try_exists().map_err(failed)?;
    if existed && (folder.is_symlink() || fs::read_dir(&folder).map_err(failed)?.next().is_some()) {
        return Err(GitError::Failed("Choose an empty folder or a new one".into()));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(GitError::Failed("Clone cancelled".into()));
    }

    // Only the private staging directory belongs to this operation. Files may arrive at the
    // requested destination while Git is running, even if it was empty at the first check.
    fs::create_dir_all(parent).map_err(failed)?;
    let staging = tempfile::Builder::new().prefix(".olivin-clone-").tempdir_in(parent).map_err(failed)?;
    let checkout = staging.path().join("vault");
    let git = Git::new(parent).with_env(env);
    let mut child =
        git.command(&["clone", "--progress", "--", url]).arg(&checkout).spawn().map_err(|_| GitError::Missing)?;
    let (send, receive) = mpsc::channel::<String>();
    let reader = child.stderr.take().map(|mut stderr| {
        std::thread::spawn(move || {
            let mut line = Vec::new();
            let mut byte = [0u8; 1];
            while stderr.read(&mut byte).is_ok_and(|read| read == 1) {
                if matches!(byte, [b'\r' | b'\n']) {
                    if !line.is_empty() {
                        let _ = send.send(String::from_utf8_lossy(&line).into_owned());
                    }
                    line.clear();
                } else {
                    line.extend(byte);
                }
            }
            if !line.is_empty() {
                let _ = send.send(String::from_utf8_lossy(&line).into_owned());
            }
        })
    });
    let mut messages = Vec::new();
    let status = loop {
        match receive.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => match progress(&line) {
                Some(step) => on_progress(step),
                None => messages.push(line),
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break child.wait().map_err(|error| GitError::Failed(error.to_string()))?;
            }
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(reader) = reader {
                let _ = reader.join();
            }
            return Err(GitError::Failed("Clone cancelled".to_owned()));
        }
    };
    if !status.success() {
        let message = messages.join("\n");
        return Err(GitError::Failed(if message.trim().is_empty() {
            format!("git ended with {status}")
        } else {
            message
        }));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(GitError::Failed("Clone cancelled".into()));
    }

    // Renaming a directory cannot replace a nonempty directory. Windows also needs the
    // empty destination out of the way first. Never remove its contents, even on failure.
    if cfg!(windows) && existed {
        fs::remove_dir(&folder).map_err(failed)?;
    }
    if let Err(error) = fs::rename(&checkout, &folder) {
        if cfg!(windows) && existed {
            let _ = fs::create_dir(&folder);
        }
        return Err(failed(error));
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn progress_lines() {
    assert_eq!(
        progress("Receiving objects:  45% (9/20), 1.2 MiB"),
        Some(CloneProgress { step: "Receiving objects".into(), percent: 45 })
    );
    assert_eq!(
        progress("remote: Counting objects: 100% (3/3), done."),
        Some(CloneProgress { step: "Counting objects".into(), percent: 100 })
    );
    assert_eq!(progress("Cloning into 'x'..."), None);
}
