//! What runs in a terminal, read from the process table: the folder of its shell and the agent in it.

use std::collections::HashMap;
use std::path::PathBuf;

use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::agent::AgentKind;
use crate::session::Session;

fn system() -> System {
    let mut system = System::new();
    let kind = ProcessRefreshKind::new().with_cmd(UpdateKind::OnlyIfNotSet).with_cwd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, kind);
    system
}

fn command_line(process: &Process) -> String {
    process.cmd().iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join(" ")
}

fn words(process: &Process) -> Vec<String> {
    process.cmd().iter().map(|part| part.to_string_lossy().into_owned()).collect()
}

/// Whether `words` is a command line of `program` with `token` as one whole argument. A command line that only
/// mentions it (an editor, a `grep`, a session with a longer name) is not.
fn is_holder(words: &[String], program: &str, token: &str) -> bool {
    words.split_first().is_some_and(|(first, arguments)| {
        let name = first.rsplit('/').next().unwrap_or(first);
        name.eq_ignore_ascii_case(program) && arguments.iter().any(|argument| argument == token)
    })
}

/// Whether a process of dtach holds `socket`.
pub(crate) fn any_holds(socket: &str) -> bool {
    system().processes().values().any(|process| is_holder(&words(process), "dtach", socket))
}

/// Which of `sockets` a process of dtach holds, from one pass over the process table.
pub(crate) fn held_sockets(sockets: &[String]) -> Vec<String> {
    let system = system();
    system
        .processes()
        .values()
        .filter_map(|process| {
            let words = words(process);
            let (program, arguments) = words.split_first()?;
            if !program.rsplit('/').next().unwrap_or(program).eq_ignore_ascii_case("dtach") {
                return None;
            }
            arguments.iter().find(|argument| sockets.contains(argument)).cloned()
        })
        .collect()
}

/// Kills the processes of dtach that hold `socket`, and what runs under them.
pub(crate) fn kill_holders(socket: &str) {
    let system = system();
    let own = Pid::from_u32(std::process::id());
    let roots: Vec<Pid> = system
        .processes()
        .iter()
        .filter(|(pid, process)| **pid != own && is_holder(&words(process), "dtach", socket))
        .map(|(pid, _)| *pid)
        .collect();
    // Leaves first, so no process is left without its parent and missed.
    for pid in descendants(&system, &roots).into_iter().rev() {
        if pid != own
            && let Some(process) = system.process(pid)
        {
            process.kill();
        }
    }
}

/// `roots` and everything under them, parents before children.
fn descendants(system: &System, roots: &[Pid]) -> Vec<Pid> {
    let mut children = HashMap::<Pid, Vec<Pid>>::new();
    for (pid, process) in system.processes() {
        if let Some(parent) = process.parent() {
            children.entry(parent).or_default().push(*pid);
        }
    }
    let mut found = Vec::new();
    let mut pending: std::collections::VecDeque<Pid> = roots.iter().copied().collect();
    while let Some(pid) = pending.pop_front() {
        if found.contains(&pid) {
            continue;
        }
        found.push(pid);
        if let Some(below) = children.remove(&pid) {
            pending.extend(below);
        }
    }
    found
}

/// The processes the shell of a terminal runs under: the child of the pseudo-terminal, and for a session the
/// processes that hold it (after a restart they are no children of the new client).
fn roots(system: &System, child: Option<u32>, session: Option<&Session>) -> Vec<Pid> {
    let mut roots: Vec<Pid> = child.map(Pid::from_u32).into_iter().collect();
    if let Some(session) = session {
        roots.extend(system.processes().iter().filter(|(_, process)| holds(session, process)).map(|(pid, _)| *pid));
        roots.extend(session.tmux_pane().map(Pid::from_u32));
    }
    roots
}

fn holds(session: &Session, process: &Process) -> bool {
    session.holder().is_some_and(|(program, token)| is_holder(&words(process), program, &token))
}

/// The process of the shell: the child itself, or for a session the shell the session holds.
fn shell(system: &System, child: Option<u32>, session: Option<&Session>) -> Option<Pid> {
    let Some(session) = session else { return child.map(Pid::from_u32) };
    if let Some(pane) = session.tmux_pane() {
        return Some(Pid::from_u32(pane));
    }
    // The shell is the first process whose parent holds the session and that does not hold it itself.
    let held = |pid: Pid| system.process(pid).is_some_and(|process| holds(session, process));
    system
        .processes()
        .iter()
        .filter(|(pid, process)| !held(**pid) && process.parent().is_some_and(held))
        .map(|(pid, _)| *pid)
        .min()
}

/// The folder the shell is in.
pub(crate) fn cwd(child: Option<u32>, session: Option<&Session>) -> Option<PathBuf> {
    let (system, shell) = match session {
        // Only the shell's own entry is read: this runs once a second.
        None => {
            let shell = Pid::from_u32(child?);
            let mut system = System::new();
            let kind = ProcessRefreshKind::new().with_cwd(UpdateKind::Always);
            system.refresh_processes_specifics(ProcessesToUpdate::Some(&[shell]), kind);
            (system, shell)
        }
        Some(_) => {
            let system = self::system();
            let shell = self::shell(&system, child, session)?;
            (system, shell)
        }
    };
    system.process(shell)?.cwd().map(PathBuf::from).filter(|cwd| cwd.is_dir())
}

/// The agent that runs in the terminal: the first process under the shell whose command line names one.
pub(crate) fn agent(child: Option<u32>, session: Option<&Session>) -> Option<AgentKind> {
    let system = system();
    let roots = roots(&system, child, session);
    descendants(&system, &roots)
        .into_iter()
        .filter_map(|pid| system.process(pid))
        .find_map(|process| AgentKind::from_command_line(&command_line(process)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_holder_needs_the_program_and_the_whole_argument() {
        let line = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
        let socket = "/tmp/x/olv-1_.sock";
        assert!(is_holder(&line(&["/usr/bin/dtach", "-A", socket, "sh"]), "dtach", socket));
        assert!(is_holder(&line(&["SCREEN", "-S", "olv-1_"]), "screen", "olv-1_"));
        assert!(!is_holder(&line(&["vim", socket]), "dtach", socket));
        assert!(!is_holder(&line(&["grep", socket]), "dtach", socket));
        assert!(!is_holder(&line(&["dtach", "-A", "/tmp/x/olv-1_.sock.bak"]), "dtach", socket));
        assert!(!is_holder(&line(&["screen", "-S", "olv-1_2"]), "screen", "olv-1_"));
    }

    #[cfg(unix)]
    #[test]
    fn processes_kill_ends_only_the_holder_of_the_socket() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("olv-test.sock").to_string_lossy().into_owned();
        let fake = dir.path().join("dtach");
        std::os::unix::fs::symlink("/bin/sh", &fake).unwrap();
        let start = |program: &std::path::Path| {
            std::process::Command::new(program).args(["-c", "sleep 30; :", "sh", &socket]).spawn().unwrap()
        };
        let mut holder = start(&fake);
        let mut harmless = start(std::path::Path::new("/bin/sh"));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !any_holds(&socket) {
            assert!(std::time::Instant::now() < end, "the holder never showed up");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        kill_holders(&socket);
        assert!(!holder.wait().unwrap().success());
        assert!(harmless.try_wait().unwrap().is_none(), "a program that only mentions the path stays");
        harmless.kill().unwrap();
        harmless.wait().unwrap();
    }
}
