//! The process of an agent: one per conversation, open until the session is dropped.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};

use crate::driver::{self, Driver};
use crate::picture::Home;
use crate::snapshot::Snapshot;
use crate::{
    AgentError, AgentKind, Answer, Ask, Change, Event, Image, Model, Request, Rights, StartOptions, StepKind, find,
};

type State = Arc<Mutex<Box<dyn Driver>>>;

pub struct Session {
    kind: AgentKind,
    state: State,
    writer: Sender<String>,
    process: Option<(Child, Arc<AtomicBool>)>,
    /// What commands change; `None` in a scripted session.
    watch: Option<Watch>,
    /// Where pictures go; `None` in a scripted session, which leaves them as the driver gave them.
    home: Option<Home>,
}

/// The models the program names at its start, without a message: it costs nothing. Empty when it names none
/// within 15 s. Blocks: call it off the main thread.
pub fn models(kind: AgentKind, options: StartOptions) -> Vec<Model> {
    let Ok((_session, events)) = Session::start(kind, options) else { return Vec::new() };
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end {
        match events.try_recv() {
            Ok(Event::Models(models)) => return models,
            Ok(Event::Exited { .. }) | Err(async_channel::TryRecvError::Closed) => break,
            Ok(_) => {}
            Err(async_channel::TryRecvError::Empty) => thread::sleep(Duration::from_millis(20)),
        }
    }
    Vec::new()
}

impl Session {
    pub fn start(kind: AgentKind, options: StartOptions) -> Result<(Self, Receiver<Event>), AgentError> {
        if inside(&options.program, &options.folder) {
            return Err(AgentError::NotFound("A program inside the vault is never started".to_owned()));
        }
        let args = driver::args(kind, &options)?;
        let mut command = Command::new(&options.program);
        command
            .args(&args)
            .current_dir(olivin_core::plain_path(&options.folder))
            .env_remove("CLAUDECODE")
            .env("PATH", find::process_path(&options.program))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Its own process group, so that it and its children can be ended together.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        // CREATE_NO_WINDOW: no console window flashes up.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let mut child = command
            .spawn()
            .map_err(|error| AgentError::Start(format!("Cannot start {}: {error}", options.program.display())))?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AgentError::Start("The pipes of the agent are missing".to_owned()));
        };

        let options_folder = options.folder.clone();
        let home = Home { folder: options.folder.clone(), data: options.data.clone() };
        let state = Arc::new(Mutex::new(driver::driver(kind, Some(options))));
        let (writer, lines) = async_channel::unbounded::<String>();
        let (events_out, events) = async_channel::unbounded();
        let closed = Arc::new(AtomicBool::new(false));
        let watch = Watch::start(options_folder, closed.clone()).map_err(|error| AgentError::Start(error.to_string()));
        let watch = match watch {
            Ok(watch) => watch,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        for line in lock(&state).open() {
            let _ = writer.try_send(line);
        }

        let spawned = spawn_threads(
            (stdin, stdout, stderr),
            lines,
            writer.clone(),
            (events_out, home.clone()),
            state.clone(),
            closed.clone(),
            watch.clone(),
        );
        let session =
            Session { kind, state, writer, process: Some((child, closed)), watch: Some(watch), home: Some(home) };
        spawned.map_err(|error| AgentError::Start(error.to_string()))?;
        Ok((session, events))
    }

    /// A session without a process, for tests: the lines it would write to the program come out of the receiver.
    pub fn script(kind: AgentKind) -> (Self, Receiver<String>) {
        let (writer, lines) = async_channel::unbounded();
        let state = Arc::new(Mutex::new(driver::driver(kind, None)));
        (Session { kind, state, writer, process: None, watch: None, home: None }, lines)
    }

    /// A scripted session that keeps pictures as a started one does.
    #[cfg(test)]
    pub(crate) fn script_in(kind: AgentKind, home: Home) -> (Self, Receiver<String>) {
        let (mut session, lines) = Self::script(kind);
        session.home = Some(home);
        (session, lines)
    }

    /// Translates a line as if the program had written it, for a scripted session: the events it means.
    pub fn read_line(&self, line: &str) -> Vec<Event> {
        translate(&self.state, self.home.as_ref(), line).0
    }

    pub fn kind(&self) -> AgentKind {
        self.kind
    }

    pub fn send(&self, text: &str) -> Result<(), AgentError> {
        if let Some(watch) = &self.watch {
            watch.look();
        }
        let lines = lock(&self.state).user(text);
        self.write(lines)
    }

    pub fn answer(&self, request: &str, answer: Answer) -> Result<(), AgentError> {
        let lines = lock(&self.state).answer(request, answer);
        self.write(lines)
    }

    /// Ends the turn, not the process.
    pub fn stop(&self) -> Result<(), AgentError> {
        let lines = lock(&self.state).stop();
        self.write(lines)
    }

    pub fn set_rights(&self, rights: Rights) -> Result<(), AgentError> {
        let lines = lock(&self.state).set_rights(rights);
        self.write(lines)
    }

    pub fn set_model(&self, model: Option<&str>) -> Result<(), AgentError> {
        let lines = lock(&self.state).set_model(model);
        self.write(lines)
    }

    /// A message with pictures.
    pub fn send_with(&self, text: &str, images: &[Image]) -> Result<(), AgentError> {
        if let Some(watch) = &self.watch {
            watch.look();
        }
        let lines = lock(&self.state).user_with(text, images);
        self.write(lines)
    }

    /// A message into the running turn; `false`: the program cannot, nothing was sent.
    pub fn steer(&self, text: &str) -> Result<bool, AgentError> {
        let Some(lines) = lock(&self.state).steer(text) else { return Ok(false) };
        self.write(lines).map(|()| true)
    }

    pub fn set_effort(&self, effort: Option<&str>) -> Result<(), AgentError> {
        let lines = lock(&self.state).set_effort(effort);
        self.write(lines)
    }

    /// Summarizes the conversation, to make room.
    pub fn compact(&self) -> Result<(), AgentError> {
        let lines = lock(&self.state).compact();
        self.write(lines)
    }

    /// Olivine itself wrote a file of the vault: this is no change of the agent.
    pub fn saved(&self, path: &Path, text: &str) {
        if let Some(watch) = &self.watch {
            lock(&watch.saved).push((path.to_owned(), text.to_owned()));
        }
    }

    fn write(&self, lines: Vec<String>) -> Result<(), AgentError> {
        if self.writer.is_closed() {
            return Err(AgentError::Closed);
        }
        lines.into_iter().try_for_each(|line| self.writer.try_send(line).map_err(|_| AgentError::Closed))
    }

    #[cfg(all(test, unix))]
    pub(crate) fn pid(&self) -> Option<u32> {
        self.process.as_ref().map(|(child, _)| child.id())
    }
}

/// Closes stdin and kills what is left after 2 s, off the caller's thread.
impl Drop for Session {
    fn drop(&mut self) {
        let Some((child, closed)) = self.process.take() else {
            self.writer.close();
            return;
        };
        closed.store(true, Ordering::SeqCst);
        let writer = self.writer.clone();
        let cell = Arc::new(Mutex::new(Some(child)));
        let taken = cell.clone();
        let spawned = thread::Builder::new().name("agent-end".into()).spawn(move || {
            if let Some(child) = lock(&taken).take() {
                end_process(child, &writer);
            }
        });
        if spawned.is_err()
            && let Some(mut child) = lock(&cell).take()
        {
            self.writer.close();
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn end_process(mut child: Child, writer: &Sender<String>) {
    let pid = child.id();
    // Taken while the process still runs: children it leaves behind lose their parent link when it ends.
    let descendants = descendants(pid);
    writer.close();
    let deadline = Instant::now() + Duration::from_secs(2);
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(pid)
        && group > 0
    {
        let _ = nix::sys::signal::killpg(nix::unistd::Pid::from_raw(group), nix::sys::signal::Signal::SIGKILL);
    }
    kill(&descendants);
}

fn spawn_threads(
    (mut stdin, stdout, stderr): (impl Write + Send + 'static, impl Read + Send + 'static, impl Read + Send + 'static),
    lines: Receiver<String>,
    writer: Sender<String>,
    (events, home): (Sender<Event>, Home),
    state: State,
    closed: Arc<AtomicBool>,
    watch: Watch,
) -> std::io::Result<()> {
    thread::Builder::new().name("agent-stdin".into()).spawn(move || {
        while let Ok(line) = lines.recv_blocking() {
            if stdin
                .write_all(line.as_bytes())
                .and_then(|()| stdin.write_all(b"\n"))
                .and_then(|()| stdin.flush())
                .is_err()
            {
                break;
            }
        }
        lines.close();
    })?;

    let last_error = Arc::new(Mutex::new(String::new()));
    let (stderr_done, stderr_end) = mpsc::channel();
    let last = last_error.clone();
    thread::Builder::new().name("agent-stderr".into()).spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if !line.trim().is_empty() {
                *lock(&last) = line.trim().to_owned();
            }
        }
        let _ = stderr_done.send(());
    })?;

    thread::Builder::new().name("agent-stdout".into()).spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buffer = Vec::new();
        let mut commands = Commands::default();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let line = String::from_utf8_lossy(&buffer);
            let (out, write) = translate(&state, Some(&home), line.trim_end());
            for event in out.into_iter().flat_map(|event| commands.pass(&watch, event)) {
                let _ = events.try_send(event);
            }
            for write in write {
                let _ = writer.try_send(write);
            }
        }
        let _ = stderr_end.recv_timeout(Duration::from_millis(300));
        let message = (!closed.load(Ordering::SeqCst)).then(|| {
            let last = lock(&last_error).clone();
            if last.is_empty() { "The agent ended".to_owned() } else { last }
        });
        writer.close();
        let _ = events.try_send(Event::Exited { message });
    })?;
    Ok(())
}

enum Job {
    /// A look whose changes nobody needs; passed over when a command started since it was asked for.
    Look(u64),
    /// A look whose changes are sent back.
    Compare(mpsc::Sender<Vec<Change>>),
    /// A change a driver reported.
    Taken(Change),
}

/// The thread that looks at the vault. It ends when every `Watch` is gone or the session is closed.
#[derive(Clone)]
struct Watch {
    jobs: mpsc::Sender<Job>,
    /// One more at every command that starts: a look asked for before it is not taken.
    generation: Arc<AtomicU64>,
    /// What Olivine wrote itself: a short lock, never held during a look.
    saved: Arc<Mutex<Vec<(PathBuf, String)>>>,
}

impl Watch {
    fn start(folder: PathBuf, closed: Arc<AtomicBool>) -> std::io::Result<Self> {
        let (jobs, inbox) = mpsc::channel();
        let watch = Watch { jobs, generation: Arc::default(), saved: Arc::default() };
        let (generation, saved) = (watch.generation.clone(), watch.saved.clone());
        thread::Builder::new().name("agent-looks".into()).spawn(move || {
            let mut snapshot = Snapshot::new(folder);
            let look = |snapshot: &mut Snapshot, asked: Option<u64>| {
                let taken = |asked: Option<u64>| asked.is_none_or(|asked| asked == generation.load(Ordering::SeqCst));
                if !taken(asked) {
                    return Vec::new();
                }
                let Some(scan) = snapshot.scan(&closed).filter(|_| taken(asked)) else { return Vec::new() };
                for (path, text) in lock(&saved).drain(..) {
                    snapshot.saved(&path, text);
                }
                snapshot.take(scan)
            };
            look(&mut snapshot, None);
            while let Ok(job) = inbox.recv() {
                if closed.load(Ordering::SeqCst) {
                    break;
                }
                match job {
                    Job::Look(asked) => drop(look(&mut snapshot, Some(asked))),
                    Job::Compare(reply) => drop(reply.send(look(&mut snapshot, None))),
                    Job::Taken(change) => snapshot.taken(&change),
                }
            }
        })?;
        Ok(watch)
    }

    /// A look in the background.
    fn look(&self) {
        let _ = self.jobs.send(Job::Look(self.generation.load(Ordering::SeqCst)));
    }

    /// A look now: waits for it, and for the first look.
    fn compare(&self) -> Vec<Change> {
        let (reply, answer) = mpsc::channel();
        let _ = self.jobs.send(Job::Compare(reply));
        answer.recv().unwrap_or_default()
    }
}

/// What the thread that reads the program's lines knows of the commands of a turn.
#[derive(Default)]
struct Commands {
    running: HashSet<String>,
    /// The turn had a command: from now on no look drops a change, one may come from a command that goes on.
    had: bool,
}

impl Commands {
    /// The event, with what commands changed, in the order it goes out.
    fn pass(&mut self, watch: &Watch, event: Event) -> Vec<Event> {
        match &event {
            // The command waits for the answer: the vault as it is now is the state before it.
            Event::Asks(Request { ask: Ask::Run { .. }, .. }) if !self.had => drop(watch.compare()),
            // It may run already: the last look stays the state before it.
            Event::Step { id, step: StepKind::Run(_) } => {
                watch.generation.fetch_add(1, Ordering::SeqCst);
                self.running.insert(id.clone());
                self.had = true;
            }
            Event::StepDone { id, change, .. } => {
                if let Some(change) = change {
                    let _ = watch.jobs.send(Job::Taken(change.clone()));
                }
                if self.running.remove(id) {
                    return with_changes(event, watch.compare(), false);
                }
                if !self.had {
                    watch.look();
                }
            }
            Event::TurnEnded(_) => {
                let had = std::mem::take(self).had;
                if had {
                    return with_changes(event, watch.compare(), true);
                }
            }
            _ => {}
        }
        vec![event]
    }
}

/// `Changed` after the event, or before it; none for no change.
fn with_changes(event: Event, changes: Vec<Change>, before: bool) -> Vec<Event> {
    if changes.is_empty() {
        return vec![event];
    }
    if before { vec![Event::Changed(changes), event] } else { vec![event, Event::Changed(changes)] }
}

/// One line through the translation. The files it names are read first, without the lock that `send` and
/// `answer` on the main thread need; the pictures it gives are written after it.
fn translate(state: &Mutex<Box<dyn Driver>>, home: Option<&Home>, line: &str) -> (Vec<Event>, Vec<String>) {
    let Ok(object) = serde_json::from_str(line) else { return Default::default() };
    let files: Vec<(PathBuf, Option<String>)> =
        lock(state).files(&object).into_iter().map(|path| (path.clone(), read_regular(&path))).collect();
    let read = |path: &Path| files.iter().find(|(known, _)| known == path).and_then(|(_, text)| text.clone());
    let (events, writes) = lock(state).read(&object, &read);
    // Pictures become files here, after the lock: a driver never writes one.
    let events = match home {
        Some(home) => events.into_iter().filter_map(|event| home.keep(event)).collect(),
        None => events,
    };
    (events, writes)
}

/// How much of a file is looked at to tell a film or a disk image from a text before all of it is read.
const PROBE: usize = 8 * 1024;

/// The text of a regular file; a pipe, a device or a file that is no text gives nothing.
pub(crate) fn read_regular(path: &Path) -> Option<String> {
    if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file()) {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok().filter(std::fs::Metadata::is_file)?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file).take(PROBE as u64).read_to_end(&mut bytes).ok()?;
    // A character may be cut at the end of the probe: that is no error of the text.
    if std::str::from_utf8(&bytes).is_err_and(|error| error.error_len().is_some())
        || (meta.len() > 1024 * 1024 && bytes.contains(&0))
    {
        return None;
    }
    // The file may have grown since: what it had is enough.
    file.take(meta.len().saturating_sub(bytes.len() as u64)).read_to_end(&mut bytes).ok()?;
    String::from_utf8(bytes).ok()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A program inside the vault is never taken: a vault can come from somebody else.
pub(crate) fn inside(program: &Path, folder: &Path) -> bool {
    let program = program.canonicalize().unwrap_or_else(|_| program.to_path_buf());
    let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    program.starts_with(folder)
}

fn descendants(root: u32) -> Vec<sysinfo::Pid> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    let mut pending = vec![Pid::from_u32(root)];
    let mut found = Vec::new();
    while let Some(parent) = pending.pop() {
        for (pid, process) in system.processes() {
            if process.parent() == Some(parent) && !found.contains(pid) {
                found.push(*pid);
                pending.push(*pid);
            }
        }
    }
    found
}

fn kill(pids: &[sysinfo::Pid]) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    if pids.is_empty() {
        return;
    }
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(pids), ProcessRefreshKind::new());
    for pid in pids.iter().rev() {
        if let Some(process) = system.process(*pid) {
            process.kill();
        }
    }
}
