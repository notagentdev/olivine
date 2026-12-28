// Ported from NotTerm (MIT), crates/notterm-terminal/src/backend.rs.

use std::collections::HashMap;
use std::sync::Arc;

use async_channel::Sender;
use parking_lot::Mutex;
use portable_pty::{ChildKiller, MasterPty, PtySize};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub(crate) struct LocalBackend {
    pub(crate) state: Arc<Mutex<PtyState>>,
    pub(crate) input: Sender<Vec<u8>>,
    /// End only the child, not what runs under it: it is the client of a session.
    pub(crate) client_only: bool,
}

pub(crate) struct PtyState {
    pub(crate) master: Option<Box<dyn MasterPty + Send>>,
    pub(crate) child: Option<(Option<u32>, Box<dyn ChildKiller + Send + Sync>)>,
}

impl LocalBackend {
    pub(crate) fn resize(&self, size: PtySize) {
        if let Some(master) = &self.state.lock().master
            && let Err(error) = master.resize(size)
        {
            log::debug!("Unable to resize the terminal PTY: {error}");
        }
    }

    pub(crate) fn kill(&self) {
        let mut state = self.state.lock();
        let Some((pid, mut killer)) = state.child.take() else { return };
        self.input.close();
        if let Some(pid) = pid
            && !self.client_only
        {
            kill_descendants(pid);
            #[cfg(unix)]
            kill_groups(pid, state.master.as_deref());
        }
        if let Err(error) = killer.kill() {
            log::debug!("Unable to signal the terminal child: {error}");
        }
    }
}

impl Drop for LocalBackend {
    fn drop(&mut self) {
        self.kill();
    }
}

/// The session leader's group and any foreground job-control group.
#[cfg(unix)]
fn kill_groups(pid: u32, master: Option<&(dyn MasterPty + Send)>) {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;

    if let Some(group) = master.and_then(|pty| pty.process_group_leader())
        && group > 0
    {
        let _ = killpg(Pid::from_raw(group), Signal::SIGKILL);
    }
    if let Ok(group) = i32::try_from(pid)
        && group > 0
    {
        let _ = killpg(Pid::from_raw(group), Signal::SIGKILL);
    }
}

/// Kill leaf jobs before the shell so the parent links still exist for the
/// snapshot. Also covers Windows (where portable-pty only kills the shell)
/// and background jobs which put themselves in another group on Unix.
fn kill_descendants(root: u32) {
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    let mut children = HashMap::<Pid, Vec<Pid>>::new();
    for (pid, process) in system.processes() {
        if let Some(parent) = process.parent() {
            children.entry(parent).or_default().push(*pid);
        }
    }
    let root = Pid::from_u32(root);
    let mut pending = vec![root];
    let mut descendants = Vec::new();
    while let Some(parent) = pending.pop() {
        if let Some(children) = children.remove(&parent) {
            pending.extend(children);
        }
        if parent != root {
            descendants.push(parent);
        }
    }
    for pid in descendants.into_iter().rev() {
        if let Some(process) = system.process(pid) {
            process.kill();
        }
    }
}
