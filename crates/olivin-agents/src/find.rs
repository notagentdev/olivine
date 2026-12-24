//! Finding the program of an agent on this computer.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::{AgentError, AgentKind, Program};

/// Looks for the program; `configured` wins when it is not empty. Blocks: call it off the main thread.
pub fn find(kind: AgentKind, configured: &str) -> Result<Program, AgentError> {
    let path = if configured.trim().is_empty() {
        locate(kind, &search_path()).ok_or_else(|| AgentError::NotFound("Not found on this computer".to_owned()))?
    } else {
        let path = PathBuf::from(configured.trim());
        if !path.is_file() {
            return Err(AgentError::NotFound(format!("No program at {}", path.display())));
        }
        path
    };
    let version = version(&path).unwrap_or_default();
    Ok(Program { path, version })
}

fn names(kind: AgentKind) -> &'static [&'static str] {
    match kind {
        AgentKind::ClaudeCode if cfg!(windows) => &["claude.exe", "claude.cmd"],
        AgentKind::ClaudeCode => &["claude"],
        AgentKind::Codex if cfg!(windows) => &["codex.exe", "codex.cmd"],
        AgentKind::Codex => &["codex"],
        AgentKind::NotagentLite if cfg!(windows) => &["notagent-lite.exe", "notagent-lite.cmd"],
        AgentKind::NotagentLite => &["notagent-lite"],
    }
}

/// The first program of `kind` in an absolute folder of `path`; a relative entry would depend on the working folder.
pub(crate) fn locate(kind: AgentKind, path: &OsString) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| names(kind).iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
}

/// The `PATH` of the app, then the one of the user's login shell, then the usual folders. Computed once.
pub(crate) fn search_path() -> OsString {
    static CACHE: OnceLock<OsString> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let mut dirs: Vec<PathBuf> =
                std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
            if let Some(shell) = login_shell_path() {
                dirs.extend(std::env::split_paths(&shell));
            }
            dirs.extend(usual_dirs());
            let mut seen = Vec::new();
            dirs.retain(|dir| {
                let new = !seen.contains(dir);
                seen.push(dir.clone());
                new
            });
            std::env::join_paths(dirs).unwrap_or_default()
        })
        .clone()
}

fn usual_dirs() -> Vec<PathBuf> {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut dirs = Vec::new();
    if cfg!(windows) {
        dirs.extend(env("USERPROFILE").map(|home| home.join(".local").join("bin")));
        dirs.extend(env("APPDATA").map(|data| data.join("npm")));
    } else {
        dirs.extend(env("HOME").map(|home| home.join(".local").join("bin")));
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    dirs
}

/// An app started from the Dock has a `PATH` without the user's folders: ask the login shell, 5 s at most.
fn login_shell_path() -> Option<OsString> {
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var_os("SHELL").filter(|shell| !shell.is_empty())?;
    let mut command = Command::new(shell);
    command.args(["-lc", "printf %s \"$PATH\""]);
    let out = output(command, Duration::from_secs(5))?;
    let path = String::from_utf8(out).ok()?;
    (!path.trim().is_empty()).then(|| OsString::from(path.trim()))
}

fn version(program: &Path) -> Option<String> {
    let mut command = Command::new(program);
    command.arg("--version").env("PATH", process_path(program));
    let out = output(command, Duration::from_secs(10))?;
    let text = String::from_utf8_lossy(&out);
    // "2.1.358 (Claude Code)": the first word that starts with a digit.
    text.split_whitespace().find(|word| word.starts_with(|c: char| c.is_ascii_digit())).map(str::to_owned)
}

/// The `PATH` a program gets: its own folder first (a script finds its interpreter there), then the search path.
pub(crate) fn process_path(program: &Path) -> OsString {
    let mut dirs: Vec<PathBuf> = program.parent().map(Path::to_path_buf).into_iter().collect();
    dirs.extend(std::env::split_paths(&search_path()));
    std::env::join_paths(dirs).unwrap_or_else(|_| search_path())
}

/// The standard output of a command, or `None` when it fails or takes longer than `limit`.
fn output(mut command: Command, limit: Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return reader.join().ok(),
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}
