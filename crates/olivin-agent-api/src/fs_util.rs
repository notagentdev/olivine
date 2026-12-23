use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes `bytes` to `target` through a temporary dot file in the same folder,
/// then renames it over `target`. On Unix, `private` sets mode `0o600`.
pub(crate) fn atomic_write(target: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    let temporary = temporary_beside(target)?;
    let written = write_temp(&temporary, bytes, private).and_then(|()| fs::rename(&temporary, target));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

#[test]
fn a_bare_filename_uses_a_hidden_temporary_in_the_current_directory() {
    let tmp = temporary_beside(Path::new("settings.json")).unwrap();
    assert_eq!(tmp.parent(), Some(Path::new(".")));
    assert!(tmp.file_name().unwrap().to_string_lossy().starts_with(".settings.json."));
}

fn temporary_beside(target: &Path) -> io::Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let parent = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            fs::create_dir_all(parent)?;
            parent
        }
        _ => Path::new("."),
    };
    let name = target.file_name().unwrap_or_else(|| OsStr::new("file"));
    let mut temporary = OsString::from(".");
    temporary.push(name);
    temporary.push(format!(".{}-{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    Ok(parent.join(temporary))
}

fn write_temp(path: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;

    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;

    #[cfg(unix)]
    if private {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
