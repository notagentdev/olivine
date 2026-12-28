// Ported from NotTerm (MIT), crates/notterm-terminal/src/session_backend.rs.

//! Shells that live on when the app ends: dtach, tmux or screen holds the shell, the terminal is a client of it,
//! and a tab connects to it again after a restart. None of the three exists on Windows.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The setting "Keep sessions running".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionProgram {
    #[default]
    Off,
    /// The first installed of dtach, tmux and screen.
    Auto,
    Dtach,
    Tmux,
    Screen,
}

impl SessionProgram {
    /// The value in the settings file; anything else is `Off`.
    pub fn from_name(name: &str) -> Self {
        match name {
            "auto" => Self::Auto,
            "dtach" => Self::Dtach,
            "tmux" => Self::Tmux,
            "screen" => Self::Screen,
            _ => Self::Off,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Dtach => "dtach",
            Self::Tmux => "tmux",
            Self::Screen => "screen",
        }
    }

    /// The choices of the settings row, as name and label: Off, then Automatic and each installed program.
    pub fn choices() -> Vec<(&'static str, &'static str)> {
        let mut choices = vec![(Self::Off.name(), "Off")];
        let installed: Vec<_> = SessionKind::ALL.into_iter().filter(|kind| kind.installed()).collect();
        if !installed.is_empty() {
            choices.push((Self::Auto.name(), "Automatic"));
        }
        choices.extend(installed.into_iter().map(|kind| (kind.program(), kind.program())));
        choices
    }

    /// The program to use; `None` when it is off or not installed.
    pub fn resolve(self) -> Option<SessionKind> {
        let kind = match self {
            Self::Off => return None,
            Self::Auto => return SessionKind::ALL.into_iter().find(|kind| kind.installed()),
            Self::Dtach => SessionKind::Dtach,
            Self::Tmux => SessionKind::Tmux,
            Self::Screen => SessionKind::Screen,
        };
        kind.installed().then_some(kind)
    }
}

/// A program that holds sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    Dtach,
    Tmux,
    Screen,
}

/// One session: its program and its name, which the app makes from the vault and the tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub kind: SessionKind,
    pub name: String,
}

impl SessionKind {
    /// In the order "Automatic" tries them: dtach leaves the scrollback alone.
    pub const ALL: [Self; 3] = [Self::Dtach, Self::Tmux, Self::Screen];

    pub fn program(self) -> &'static str {
        match self {
            Self::Dtach => "dtach",
            Self::Tmux => "tmux",
            Self::Screen => "screen",
        }
    }

    /// Whether the program is installed; looked up once per run.
    pub fn installed(self) -> bool {
        self.path().is_some()
    }

    /// Where the program is. Apps started from a desktop often have a short `PATH`, so the usual folders of
    /// package managers are searched as well.
    pub fn path(self) -> Option<&'static Path> {
        static FOUND: OnceLock<[Option<PathBuf>; 3]> = OnceLock::new();
        let found = FOUND.get_or_init(|| SessionKind::ALL.map(|kind| find_program(kind.program())));
        let index = SessionKind::ALL.iter().position(|kind| *kind == self)?;
        found.get(index)?.as_deref()
    }
}

#[cfg(unix)]
fn find_program(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let mut folders: Vec<PathBuf> =
        std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        folders.extend([home.join(".local/bin"), home.join("bin"), home.join(".nix-profile/bin")]);
    }
    folders.extend(
        ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/usr/bin", "/bin", "/snap/bin"].map(PathBuf::from),
    );
    folders
        .into_iter()
        .map(|folder| folder.join(name))
        .find(|path| path.metadata().is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0))
}

#[cfg(not(unix))]
fn find_program(_: &str) -> Option<PathBuf> {
    None
}

impl Session {
    /// A session named after `stem`. The `_` at the end keeps a name from being the beginning of another one:
    /// screen takes the beginning of a name for the whole.
    pub fn new(kind: SessionKind, stem: &str) -> Self {
        Self { kind, name: format!("{stem}_") }
    }

    /// Whether the session runs.
    pub fn alive(&self) -> bool {
        match self.kind {
            SessionKind::Dtach => self
                .socket()
                .is_some_and(|socket| socket.exists() && crate::processes::any_holds(&socket.to_string_lossy())),
            SessionKind::Tmux => self
                .output(&["has-session", "-t", &format!("={}", self.name)])
                .is_some_and(|output| output.status.success()),
            SessionKind::Screen => self.output(&["-ls"]).is_some_and(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .filter_map(|line| line.split_whitespace().next())
                    .any(|entry| entry.split_once('.').is_some_and(|(_, name)| name == self.name))
            }),
        }
    }

    fn output(&self, args: &[&str]) -> Option<std::process::Output> {
        std::process::Command::new(self.kind.path()?).args(args).output().ok()
    }

    /// The program and arguments that create the session, or join it when it is there. `shell` runs in a new one.
    pub(crate) fn command(&self, cwd: &Path, shell: &str) -> Option<(String, Vec<String>)> {
        let program = self.kind.path()?.to_str()?.to_owned();
        let name = self.name.clone();
        let args = match self.kind {
            // -A: join or create; -E: no detach key; -r winch: a redraw by SIGWINCH, for full screen programs.
            SessionKind::Dtach => {
                let socket = self.socket()?;
                vec!["-A".into(), socket.to_str()?.to_owned(), "-E".into(), "-r".into(), "winch".into(), shell.into()]
            }
            // -A: join or create. Olivine shows no status line of tmux; the wheel goes to tmux's history; the
            // inner TERM keeps 256 and true colours.
            SessionKind::Tmux => {
                let mut args: Vec<String> = ["new-session", "-A", "-s", &name, "-c"].map(Into::into).to_vec();
                args.push(cwd.to_str()?.to_owned());
                args.push(shell_escape(shell));
                for option in [
                    &["set", "status", "off"][..],
                    &["set", "mouse", "on"],
                    // Without the alternate screen what scrolls off stays in Olivine, to be restored and searched.
                    &["set", "-as", "terminal-overrides", ",xterm*:smcup@:rmcup@"],
                    &["set", "default-terminal", "xterm-256color"],
                    &["set", "-as", "terminal-overrides", ",xterm-256color:Tc"],
                ] {
                    args.push(";".into());
                    args.extend(option.iter().map(|part| (*part).to_owned()));
                }
                args
            }
            // -D -R: join the session, detaching another client, or create it with this name.
            SessionKind::Screen => {
                let settings = screen_settings()?.to_str()?.to_owned();
                vec!["-c".into(), settings, "-D".into(), "-R".into(), "-S".into(), name, shell.into()]
            }
        };
        Some((program, args))
    }

    /// Ends the session and the programs in it.
    pub fn end(&self) {
        match self.kind {
            SessionKind::Dtach => {
                if let Some(socket) = self.socket() {
                    crate::processes::kill_holders(&socket.to_string_lossy());
                    let _ = std::fs::remove_file(socket);
                }
            }
            SessionKind::Tmux => drop(self.output(&["kill-session", "-t", &format!("={}", self.name)])),
            SessionKind::Screen => drop(self.output(&["-S", &self.name, "-X", "quit"])),
        }
    }

    /// The program and the argument by which a process of this session is known.
    pub(crate) fn holder(&self) -> Option<(&'static str, String)> {
        match self.kind {
            SessionKind::Dtach => Some(("dtach", self.socket()?.to_string_lossy().into_owned())),
            SessionKind::Screen => Some(("screen", self.name.clone())),
            // tmux has one server for all sessions: the shell is asked for.
            SessionKind::Tmux => None,
        }
    }

    /// The process of the shell of a tmux session.
    pub(crate) fn tmux_pane(&self) -> Option<u32> {
        if self.kind != SessionKind::Tmux {
            return None;
        }
        let target = format!("={}:", self.name);
        let output = self.output(&["display-message", "-p", "-t", &target, "#{pane_pid}"])?;
        String::from_utf8(output.stdout).ok()?.trim().parse().ok()
    }

    fn socket(&self) -> Option<PathBuf> {
        Some(socket_folder()?.join(format!("{}.sock", self.name)))
    }
}

/// The folder of the sockets of dtach and of the settings of screen: private to the user.
fn socket_folder() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        let folder = match std::env::var_os("XDG_RUNTIME_DIR").filter(|dir| !dir.is_empty()) {
            Some(runtime) => PathBuf::from(runtime).join("olivine"),
            None => std::env::temp_dir().join(format!("olivine-{}", nix::unistd::getuid())),
        };
        private_folder(folder)
    }
    #[cfg(not(unix))]
    None
}

/// Makes `folder` with mode 0700. The temporary folder is shared on Linux: a folder of another user, or a link,
/// is refused.
#[cfg(unix)]
fn private_folder(folder: PathBuf) -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder).ok()?;
    let meta = std::fs::symlink_metadata(&folder).ok()?;
    if !meta.is_dir() || meta.uid() != nix::unistd::getuid().as_raw() {
        return None;
    }
    if meta.mode() & 0o077 != 0 {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    Some(folder)
}

/// The user's settings of screen, then ours: no greeting, and no alternate screen around the whole session, so
/// what scrolls off stays in Olivine.
fn screen_settings() -> Option<PathBuf> {
    let file = socket_folder()?.join("screenrc");
    let mut settings = String::new();
    if let Some(user) = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".screenrc"))
        && user.is_file()
    {
        settings.push_str(&format!("source \"{}\"\n", user.to_str()?));
    }
    settings.push_str("startup_message off\naltscreen on\ntermcapinfo xterm* ti@:te@\ndefscrollback 10000\n");
    std::fs::write(&file, settings).ok()?;
    Some(file)
}

/// Looks up the session programs and deletes the sockets that a crash left. Both read the disk and the process
/// table, so this is for a background thread, once, when the app starts.
pub fn prepare_sessions() {
    for kind in SessionKind::ALL {
        let _ = kind.path();
    }
    remove_stale_sockets();
}

/// Deletes the sockets of dtach whose session is gone, as a crash leaves them.
pub fn remove_stale_sockets() {
    let Some(folder) = socket_folder() else { return };
    let Ok(entries) = std::fs::read_dir(&folder) else { return };
    let sockets: Vec<(PathBuf, String)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|socket| socket.extension().is_some_and(|extension| extension == "sock"))
        .filter_map(|socket| Some((socket.clone(), socket.to_str()?.to_owned())))
        .collect();
    let names: Vec<String> = sockets.iter().map(|(_, name)| name.clone()).collect();
    // One look at the process table for all of them.
    let held = crate::processes::held_sockets(&names);
    for (socket, name) in sockets {
        if !held.contains(&name) {
            let _ = std::fs::remove_file(&socket);
        }
    }
}

/// A word for `sh -c`, which tmux uses for the shell of a new session.
fn shell_escape(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod session_tests;
