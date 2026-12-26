use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::fs;
use std::io::{self, BufReader};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, TryLockError, Weak, mpsc};
use std::thread::{self, JoinHandle, Thread};
use std::time::{Duration, Instant, SystemTime};

use olivin_core::VaultPath;
use serde_json::{Map, Value, json};

use crate::access::{Decision, Profile, refusal, rule_for};
use crate::endpoint::{Endpoint, write_endpoint};
use crate::error::{API_VERSION, ApiError, ErrorCode};
use crate::methods::{EVENT_KINDS, Method, ParamKind, Resource, method as lookup_method, methods_json};
use crate::profiles::Agents;
use crate::wire::{
    LineOutcome, MAX_LINE_BYTES, ParsedRequest, encode_error, encode_line, encode_result, parse_request,
    read_bounded_line, write_frame,
};

const MAX_CONNECTIONS: usize = 16;
const ASK_TIMEOUT: Duration = Duration::from_secs(120);
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const PACE_BURST: u32 = 40;
pub(crate) const PACE_INTERVAL: Duration = Duration::from_millis(1_000 / 20);
const CLIENT_NAME_LIMIT: usize = 64;
const READ_POLL_TIMEOUT: Duration = Duration::from_millis(100);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const WAIT_SLICE: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub kind: &'static str,
    pub paths: Vec<String>,
    pub extra: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Once,
    Always,
    Deny,
}

#[derive(Debug)]
pub enum Incoming {
    Call(Call),
    Ask(Ask),
}

enum SlotState<T> {
    Pending,
    Ready(T),
    Dropped,
}

struct SlotInner<T> {
    state: Mutex<SlotState<T>>,
    waiter: Option<Thread>,
}

type Slot<T> = Arc<SlotInner<T>>;

fn new_slot<T>(waiter: Option<Thread>) -> Slot<T> {
    Arc::new(SlotInner { state: Mutex::new(SlotState::Pending), waiter })
}

enum WaitOutcome<T> {
    Ready(T),
    Dropped,
    TimedOut,
    Stopped,
}

pub struct Call {
    profile: Profile,
    client: String,
    method: &'static Method,
    params: Map<String, Value>,
    slot: Option<Slot<Result<Value, ApiError>>>,
}

impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("profile", &self.profile.name)
            .field("client", &self.client)
            .field("method", &self.method.name)
            .finish()
    }
}

impl Call {
    pub fn profile(&self) -> &str {
        &self.profile.name
    }

    pub fn client(&self) -> &str {
        &self.client
    }

    pub fn method(&self) -> &'static Method {
        self.method
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.params.get(name).and_then(Value::as_str)
    }

    pub fn integer(&self, name: &str) -> Option<i64> {
        self.params.get(name).and_then(Value::as_i64)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.params.get(name).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn list(&self, name: &str) -> Vec<String> {
        self.params
            .get(name)
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(|value| value.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    pub fn json(&self, name: &str) -> Option<&Value> {
        self.params.get(name)
    }

    /// The decision for a resource the host meets while it works: the active file, a file inside a moved folder.
    pub fn decide(&self, method: &str, resource: Option<&str>) -> Decision {
        self.profile.decide(method, resource)
    }

    /// `decide("files.read", Some(path)) == Decision::Allow`: for every path in a result.
    pub fn may_read(&self, path: &str) -> bool {
        self.decide("files.read", Some(path)) == Decision::Allow
    }

    /// `refusal` of the access rules with the profile of this call: the error for a resource `decide` did not allow.
    pub fn refusal(&self, method: &str, resource: Option<&str>) -> ApiError {
        refusal(&self.profile, method, resource)
    }

    /// Sends the answer. A `Call` that is dropped without one answers `internal`.
    pub fn reply(mut self, result: Result<Value, ApiError>) {
        if let Some(slot) = self.slot.take() {
            complete_slot(&slot, SlotState::Ready(result));
        }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        if let Some(slot) = self.slot.take() {
            complete_slot(&slot, SlotState::Dropped);
        }
    }
}

pub struct Answered {
    slot: Slot<Result<Value, ApiError>>,
}

impl fmt::Debug for Answered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answered").finish_non_exhaustive()
    }
}

impl Answered {
    /// The answer, once `reply` was called or the `Call` was dropped; `None` before that.
    pub fn take(&self) -> Option<Result<Value, ApiError>> {
        let mut state = self.slot.state.lock().ok()?;
        match std::mem::replace(&mut *state, SlotState::Pending) {
            SlotState::Pending => None,
            SlotState::Ready(result) => Some(result),
            SlotState::Dropped => Some(Err(ApiError::new(ErrorCode::Internal, "host dropped call without a reply"))),
        }
    }
}

/// Steps 2 to 4 for `profile`, with an `Ask` counted as `Deny`. `Ok`: the `Call` a host answers, and the place where
/// its answer arrives. The three methods the server answers itself are `method_not_found` here.
pub fn local_call(profile: &Profile, method: &str, params: Map<String, Value>) -> Result<(Call, Answered), ApiError> {
    let Some(method_def) = lookup_method(method).filter(|def| !is_server_method(def.name)) else {
        return Err(ApiError::new(ErrorCode::MethodNotFound, format!("unknown method: {method}")));
    };
    let params = validate_params(method_def, params)?;
    let to_ask = decide_resources(method_def, &params, profile)?;
    if let Some(resource) = to_ask.first() {
        return Err(ApiError::permission_denied(
            format!("permission denied for {}", method_def.name),
            rule_for(method_def.name, resource.as_deref()),
        ));
    }
    let slot = new_slot(None);
    let call = Call {
        profile: profile.clone(),
        client: String::new(),
        method: method_def,
        params,
        slot: Some(Arc::clone(&slot)),
    };
    Ok((call, Answered { slot }))
}

fn is_server_method(name: &str) -> bool {
    matches!(name, "app.methods" | "app.access" | "events.subscribe")
}

pub struct Ask {
    profile: String,
    client: String,
    method: &'static Method,
    resource: Option<String>,
    rule: String,
    slot: Option<Slot<Answer>>,
    deadline: Instant,
    conn: Weak<Connection>,
    stopped: Arc<AtomicBool>,
}

impl fmt::Debug for Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ask")
            .field("profile", &self.profile)
            .field("client", &self.client)
            .field("method", &self.method.name)
            .field("resource", &self.resource)
            .field("rule", &self.rule)
            .finish()
    }
}

impl Ask {
    pub fn profile(&self) -> &str {
        &self.profile
    }

    pub fn client(&self) -> &str {
        &self.client
    }

    pub fn method(&self) -> &'static Method {
        self.method
    }

    pub fn resource(&self) -> Option<&str> {
        self.resource.as_deref()
    }

    /// The rule that `Answer::Always` adds: `rule_for` of this call.
    pub fn rule(&self) -> &str {
        &self.rule
    }

    /// An `Ask` that is dropped without an answer is `Answer::Deny`.
    pub fn answer(mut self, answer: Answer) {
        let waiting = self.waiting();
        if let Some(slot) = self.slot.take()
            && waiting
        {
            complete_slot(&slot, SlotState::Ready(answer));
        }
    }

    /// False once this question times out, the connection closes or the server stops.
    /// Late answers do nothing.
    pub fn waiting(&self) -> bool {
        let Some(slot) = &self.slot else { return false };
        let Ok(state) = slot.state.lock() else { return false };
        matches!(*state, SlotState::Pending)
            && !self.stopped.load(Ordering::Acquire)
            && Instant::now() < self.deadline
            && self.conn.upgrade().is_some_and(|conn| !conn.peer_closed())
    }
}

impl Drop for Ask {
    fn drop(&mut self) {
        if let Some(slot) = self.slot.take() {
            complete_slot(&slot, SlotState::Dropped);
        }
    }
}

fn complete_slot<T>(slot: &Slot<T>, next: SlotState<T>) {
    if let Ok(mut guard) = slot.state.lock() {
        *guard = next;
    }
    if let Some(thread) = &slot.waiter {
        thread.unpark();
    }
}

struct QueueState {
    items: VecDeque<Incoming>,
    closed: bool,
}

struct IncomingQueue {
    state: Mutex<QueueState>,
    ready: Condvar,
}

impl IncomingQueue {
    fn new() -> Self {
        Self { state: Mutex::new(QueueState { items: VecDeque::new(), closed: false }), ready: Condvar::new() }
    }

    fn push(&self, item: Incoming) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        if state.closed {
            return false;
        }
        state.items.push_back(item);
        self.ready.notify_one();
        true
    }

    fn pop(&self) -> Option<Incoming> {
        let mut state = self.state.lock().ok()?;
        loop {
            if let Some(item) = state.items.pop_front() {
                return Some(item);
            }
            if state.closed {
                return None;
            }
            state = self.ready.wait(state).ok()?;
        }
    }

    fn close(&self) {
        let drained = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            state.closed = true;
            std::mem::take(&mut state.items)
        };
        self.ready.notify_all();
        drop(drained);
    }
}

type FileStamp = Option<(Option<SystemTime>, u64)>;

fn read_stamp(file: &Path) -> FileStamp {
    fs::metadata(file).ok().map(|meta| (meta.modified().ok(), meta.len()))
}

struct AgentsCache {
    file: PathBuf,
    stamp: FileStamp,
    agents: Agents,
}

impl AgentsCache {
    fn load(file: PathBuf) -> Self {
        let stamp = read_stamp(&file);
        let agents = Agents::load_from(&file);
        Self { file, stamp, agents }
    }

    fn refresh(&mut self) {
        let current = read_stamp(&self.file);
        if current != self.stamp {
            self.agents = Agents::load_from(&self.file);
            self.stamp = current;
        }
    }

    fn profile_of(&mut self, token: &str) -> Option<Profile> {
        self.refresh();
        self.agents.profile_of(token).cloned()
    }

    fn snapshot(&mut self) -> Agents {
        self.refresh();
        self.agents.clone()
    }

    fn add_allow_rule(&mut self, token: &str, rule: &str) -> Option<Profile> {
        let mut agents = Agents::load_from(&self.file);
        let updated = if let Some(profile) = agents.profile_of_mut(token) {
            if !profile.allow.iter().any(|existing| existing == rule) {
                profile.allow.push(rule.to_string());
            }
            Some(profile.clone())
        } else {
            None
        };
        if updated.is_some() {
            let _ = agents.save_to(&self.file);
            self.stamp = read_stamp(&self.file);
            self.agents = agents;
        }
        updated
    }
}

struct ConnState {
    token: Option<String>,
    subscriptions: HashSet<String>,
}

struct Connection {
    writer: Mutex<TcpStream>,
    /// The same socket: ends a write that waits for the client and holds `writer`.
    closer: Option<TcpStream>,
    state: Mutex<ConnState>,
    closed: AtomicBool,
    worker: OnceLock<Thread>,
}

impl Connection {
    fn new(stream: TcpStream) -> Self {
        Self {
            closer: stream.try_clone().ok(),
            writer: Mutex::new(stream),
            state: Mutex::new(ConnState { token: None, subscriptions: HashSet::new() }),
            closed: AtomicBool::new(false),
            worker: OnceLock::new(),
        }
    }

    fn write_frame(&self, frame: &[u8]) -> io::Result<()> {
        let mut stream = self.writer.lock().map_err(|_| io::Error::other("connection lock poisoned"))?;
        write_frame(&mut *stream, frame)
    }

    fn shutdown(&self) {
        self.mark_closed();
        if let Some(stream) = &self.closer {
            let _ = stream.shutdown(Shutdown::Both);
        } else if let Ok(stream) = self.writer.lock() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn mark_closed(&self) {
        self.closed.store(true, Ordering::Release);
        if let Some(worker) = self.worker.get() {
            worker.unpark();
        }
    }

    // Only probe while no line is being read, and restore blocking mode before any writer runs.
    // shortcut: unread pipelined bytes can hide EOF until read; revisit if the wire supports pipelining.
    fn peer_closed(&self) -> bool {
        if self.closed.load(Ordering::Acquire) {
            return true;
        }
        let stream = match self.writer.try_lock() {
            Ok(stream) => stream,
            Err(TryLockError::WouldBlock) => return self.closed.load(Ordering::Acquire),
            Err(TryLockError::Poisoned(_)) => {
                self.mark_closed();
                return true;
            }
        };
        let alive = if stream.set_nonblocking(true).is_ok() {
            let peek = stream.peek(&mut [0]);
            stream.set_nonblocking(false).is_ok()
                && match peek {
                    Ok(len) => len != 0,
                    Err(err) => matches!(err.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted),
                }
        } else {
            false
        };
        if !alive {
            self.mark_closed();
        }
        !alive
    }
}

struct Pace {
    interval: Duration,
    capacity: Duration,
    budget: Duration,
    updated: Instant,
}

impl Pace {
    fn new((burst, interval): (u32, Duration)) -> Self {
        let capacity = interval * burst;
        Self { interval, capacity, budget: capacity, updated: Instant::now() }
    }

    fn take(&mut self, conn: &Connection, stopped: &AtomicBool) -> bool {
        let mut waited = false;
        loop {
            let now = Instant::now();
            self.budget = (self.budget + now.duration_since(self.updated)).min(self.capacity);
            self.updated = now;
            let delay = self.interval.saturating_sub(self.budget);
            if stopped.load(Ordering::Acquire) || ((waited || !delay.is_zero()) && conn.peer_closed()) {
                return false;
            }
            if delay.is_zero() {
                self.budget -= self.interval;
                return true;
            }
            waited = true;
            thread::park_timeout(delay.min(WAIT_SLICE));
        }
    }
}

struct ThreadEntry {
    done: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

struct Shared {
    stopped: Arc<AtomicBool>,
    ask_timeout: Duration,
    call_timeout: Duration,
    pace: (u32, Duration),
    queue: IncomingQueue,
    agents: Mutex<AgentsCache>,
    connections: Mutex<HashMap<u64, Arc<Connection>>>,
    threads: Mutex<HashMap<u64, ThreadEntry>>,
    next_conn_id: AtomicU64,
}

impl Shared {
    fn prune_finished_threads(&self) {
        let finished: Vec<JoinHandle<()>> = {
            let Ok(mut threads) = self.threads.lock() else {
                return;
            };
            let done_ids: Vec<u64> =
                threads.iter().filter(|(_, entry)| entry.done.load(Ordering::Acquire)).map(|(&id, _)| id).collect();
            done_ids.into_iter().filter_map(|id| threads.remove(&id).map(|entry| entry.handle)).collect()
        };
        for handle in finished {
            let _ = handle.join();
        }
    }
}

pub struct Server {
    port: u16,
    endpoint_file: PathBuf,
    shared: Arc<Shared>,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
    /// Events on their way: `emit` runs on the thread of the window and must not wait for a client.
    events: Mutex<Option<mpsc::Sender<Delivery>>>,
    event_thread: Mutex<Option<JoinHandle<()>>>,
}

/// The frame of one event and who gets it.
type Delivery = (Vec<Arc<Connection>>, Vec<u8>);

/// Writes the events in their order. A client that takes none within `WRITE_TIMEOUT` has a part of a frame, so its
/// connection ends, and it holds up the others only once.
fn deliver(events: &mpsc::Receiver<Delivery>) {
    for (connections, frame) in events {
        for connection in connections {
            if !connection.closed.load(Ordering::Acquire) && connection.write_frame(&frame).is_err() {
                connection.shutdown();
            }
        }
    }
}

impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Server").field("port", &self.port).field("endpoint_file", &self.endpoint_file).finish()
    }
}

impl Server {
    /// Binds `127.0.0.1:0`, writes the endpoint file `<pid>-<port>.json` (one per server, so two
    /// servers of one process do not share it), starts to accept.
    /// Reads `agents_file` now, and again when its modification time or its length changed;
    /// it looks at each `auth` and at each request.
    pub fn start(agents_file: PathBuf, run_dir: &Path, vault: &Path) -> io::Result<Server> {
        Self::start_with_timeouts(agents_file, run_dir, vault, ASK_TIMEOUT, CALL_TIMEOUT, (PACE_BURST, PACE_INTERVAL))
    }

    pub(crate) fn start_with_timeouts(
        agents_file: PathBuf,
        run_dir: &Path,
        vault: &Path,
        ask_timeout: Duration,
        call_timeout: Duration,
        pace: (u32, Duration),
    ) -> io::Result<Server> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let pid = std::process::id();
        let endpoint = Endpoint { pid, port, vault: vault.to_path_buf(), api: API_VERSION };
        let endpoint_file = run_dir.join(format!("{pid}-{port}.json"));
        write_endpoint(&endpoint_file, &endpoint)?;

        let shared = Arc::new(Shared {
            stopped: Arc::new(AtomicBool::new(false)),
            ask_timeout,
            call_timeout,
            pace,
            queue: IncomingQueue::new(),
            agents: Mutex::new(AgentsCache::load(agents_file)),
            connections: Mutex::new(HashMap::new()),
            threads: Mutex::new(HashMap::new()),
            next_conn_id: AtomicU64::new(1),
        });

        let accept_shared = Arc::clone(&shared);
        let accept_handle = thread::Builder::new().name("olivin-api-accept".to_string()).spawn(move || {
            accept_loop(listener, accept_shared);
        })?;

        let (events, waiting) = mpsc::channel();
        let event_handle =
            thread::Builder::new().name("olivin-api-events".to_string()).spawn(move || deliver(&waiting))?;

        Ok(Server {
            port,
            endpoint_file,
            shared,
            accept_thread: Mutex::new(Some(accept_handle)),
            events: Mutex::new(Some(events)),
            event_thread: Mutex::new(Some(event_handle)),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Blocks until the host has something to do. `None` after `stop`.
    pub fn recv(&self) -> Option<Incoming> {
        self.shared.queue.pop()
    }

    /// Sends the event to every connection that subscribed to its kind and whose profile may read every path of it.
    pub fn emit(&self, event: &Event) {
        if self.shared.stopped.load(Ordering::Acquire) {
            return;
        }
        let Ok(frame) = encode_event(event) else {
            return;
        };
        let agents = match self.shared.agents.lock() {
            Ok(mut cache) => cache.snapshot(),
            Err(_) => return,
        };
        let conns: Vec<Arc<Connection>> = match self.shared.connections.lock() {
            Ok(map) => map.values().cloned().collect(),
            Err(_) => return,
        };
        let mut receivers = Vec::new();
        for conn in conns {
            let token = match conn.state.lock() {
                Ok(state) => {
                    if !state.subscriptions.contains(event.kind) {
                        continue;
                    }
                    let Some(token) = state.token.clone() else {
                        continue;
                    };
                    token
                }
                Err(_) => continue,
            };
            let Some(profile) = agents.profile_of(&token) else {
                continue;
            };
            if event.paths.iter().all(|path| profile.decide("files.read", Some(path)) == Decision::Allow) {
                receivers.push(conn);
            }
        }
        if !receivers.is_empty()
            && let Ok(events) = self.events.lock()
            && let Some(events) = events.as_ref()
        {
            let _ = events.send((receivers, frame));
        }
    }

    /// Closes the listener and every connection, deletes the endpoint file, ends `recv`. `Drop` does the same.
    pub fn stop(&self) {
        if self.shared.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = fs::remove_file(&self.endpoint_file);
        self.shared.queue.close();
        // The thread of the events ends after the last one.
        if let Ok(mut events) = self.events.lock() {
            *events = None;
        }

        // Wake the blocking `TcpListener::accept` immediately.
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(200));

        let conns: Vec<Arc<Connection>> = match self.shared.connections.lock() {
            Ok(map) => map.values().cloned().collect(),
            Err(_) => Vec::new(),
        };
        for conn in conns {
            conn.shutdown();
        }

        if let Ok(mut accept) = self.accept_thread.lock()
            && let Some(handle) = accept.take()
        {
            let _ = handle.join();
        }

        // Shutdown any connection that raced in right before accept exited.
        let remaining_conns: Vec<Arc<Connection>> = match self.shared.connections.lock() {
            Ok(map) => map.values().cloned().collect(),
            Err(_) => Vec::new(),
        };
        for conn in remaining_conns {
            conn.shutdown();
        }
        if let Ok(mut events) = self.event_thread.lock()
            && let Some(handle) = events.take()
        {
            let _ = handle.join();
        }

        let handles: Vec<JoinHandle<()>> = match self.shared.threads.lock() {
            Ok(mut threads) => threads.drain().map(|(_, entry)| entry.handle).collect(),
            Err(_) => Vec::new(),
        };
        for handle in handles {
            let _ = handle.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    for incoming in listener.incoming() {
        if shared.stopped.load(Ordering::Acquire) {
            break;
        }
        let Ok(stream) = incoming else {
            continue;
        };
        if shared.stopped.load(Ordering::Acquire) {
            let _ = stream.shutdown(Shutdown::Both);
            break;
        }
        shared.prune_finished_threads();

        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(READ_POLL_TIMEOUT));
        let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));

        let Ok(writer_stream) = stream.try_clone() else {
            let _ = stream.shutdown(Shutdown::Both);
            continue;
        };

        let conn_id = shared.next_conn_id.fetch_add(1, Ordering::Relaxed);
        let conn = Arc::new(Connection::new(writer_stream));
        {
            let Ok(mut conns) = shared.connections.lock() else {
                break;
            };
            if conns.len() >= MAX_CONNECTIONS {
                let _ = stream.shutdown(Shutdown::Both);
                continue;
            }
            conns.insert(conn_id, Arc::clone(&conn));
        }

        let done = Arc::new(AtomicBool::new(false));
        let thread_done = Arc::clone(&done);
        let thread_shared = Arc::clone(&shared);
        let thread_conn = Arc::clone(&conn);
        let spawn = thread::Builder::new().name(format!("olivin-api-conn-{conn_id}")).spawn(move || {
            serve_connection(stream, thread_conn, &thread_shared);
            if let Ok(mut conns) = thread_shared.connections.lock() {
                conns.remove(&conn_id);
            }
            thread_done.store(true, Ordering::Release);
        });

        match spawn {
            Ok(handle) => {
                if let Ok(mut threads) = shared.threads.lock() {
                    threads.insert(conn_id, ThreadEntry { done, handle });
                }
            }
            Err(_) => {
                if let Ok(mut conns) = shared.connections.lock() {
                    conns.remove(&conn_id);
                }
                conn.shutdown();
            }
        }
    }
}

struct Session {
    token: String,
    client: String,
    denied: HashSet<String>,
}

fn serve_connection(stream: TcpStream, conn: Arc<Connection>, shared: &Shared) {
    let _ = conn.worker.set(thread::current());
    let mut reader = BufReader::new(stream);
    let mut pace = Pace::new(shared.pace);
    let mut session: Option<Session> = None;

    while let Ok(LineOutcome::Line(line)) = read_bounded_line(&mut reader, MAX_LINE_BYTES, &shared.stopped) {
        let (id, method_name, params) = match parse_request(&line) {
            ParsedRequest::Request { id, method, params } => (id, method, params),
            ParsedRequest::Notification => continue,
            ParsedRequest::Error { id, error } => {
                if send_error(&conn, &id, &error).is_err() {
                    break;
                }
                continue;
            }
        };

        if !pace.take(&conn, &shared.stopped) {
            break;
        }

        let Some(session) = session.as_mut() else {
            if method_name != "auth" {
                let _ = send_error(&conn, &id, &ApiError::new(ErrorCode::Unauthorized, "auth must be the first call"));
                break;
            }
            let Some(token) = params.get("token").and_then(Value::as_str) else {
                let _ = send_error(&conn, &id, &ApiError::new(ErrorCode::Unauthorized, "missing token"));
                break;
            };
            let client = params
                .get("client")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(CLIENT_NAME_LIMIT)
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .collect();
            let profile = match shared.agents.lock() {
                Ok(mut cache) => cache.profile_of(token),
                Err(_) => None,
            };
            let Some(profile) = profile else {
                let _ = send_error(&conn, &id, &ApiError::new(ErrorCode::Unauthorized, "invalid token"));
                break;
            };
            if let Ok(mut state) = conn.state.lock() {
                state.token = Some(token.to_string());
            }
            session = Some(Session { token: token.to_string(), client, denied: HashSet::new() });
            let result = json!({
                "profile": profile.name,
                "api": API_VERSION,
            });
            if send_result(&conn, &id, &result).is_err() {
                break;
            }
            continue;
        };

        // Step 2: method lookup.
        let Some(method_def) = lookup_method(&method_name) else {
            let err = ApiError::new(ErrorCode::MethodNotFound, format!("unknown method: {method_name}"));
            if send_error(&conn, &id, &err).is_err() {
                break;
            }
            continue;
        };

        // Step 3: validate params and normalize Path resources.
        let params = match validate_params(method_def, params) {
            Ok(params) => params,
            Err(err) => {
                if send_error(&conn, &id, &err).is_err() {
                    break;
                }
                continue;
            }
        };

        // Refresh the agents file on every request.
        let mut profile = match shared.agents.lock() {
            Ok(mut cache) => cache.profile_of(&session.token),
            Err(_) => None,
        };
        let Some(mut current_profile) = profile.take() else {
            let _ = send_error(&conn, &id, &ApiError::new(ErrorCode::Unauthorized, "profile is no longer valid"));
            break;
        };

        // Step 4: access decision (app.access skips step 4).
        if method_def.name != "app.access" {
            match authorize_call(method_def, &params, &mut current_profile, session, &conn, shared) {
                AuthOutcome::Allow => {}
                AuthOutcome::Deny(err) => {
                    if send_error(&conn, &id, &err).is_err() {
                        break;
                    }
                    continue;
                }
                AuthOutcome::Stopped => break,
            }
        }

        // Step 5: built-in methods or host Call.
        match method_def.name {
            "app.methods" => {
                if send_result(&conn, &id, &methods_json()).is_err() {
                    break;
                }
            }
            "app.access" => {
                let result = json!({
                    "profile": current_profile.name,
                    "allow": current_profile.allow,
                    "ask": current_profile.ask,
                    "deny": current_profile.deny,
                    "otherwise": current_profile.otherwise,
                });
                if send_result(&conn, &id, &result).is_err() {
                    break;
                }
            }
            "events.subscribe" => {
                let kinds = subscribe_kinds(&params);
                if let Ok(mut state) = conn.state.lock() {
                    state.subscriptions = kinds.iter().cloned().collect();
                }
                let result = json!({ "kinds": kinds });
                if send_result(&conn, &id, &result).is_err() {
                    break;
                }
            }
            _ => {
                let slot = new_slot(Some(thread::current()));
                let call = Call {
                    profile: current_profile,
                    client: session.client.clone(),
                    method: method_def,
                    params,
                    slot: Some(Arc::clone(&slot)),
                };
                if !shared.queue.push(Incoming::Call(call)) {
                    break;
                }
                let deadline = Instant::now() + shared.call_timeout;
                match wait_for_slot(&slot, deadline, &conn, &shared.stopped) {
                    WaitOutcome::Ready(Ok(value)) => {
                        if send_result(&conn, &id, &value).is_err() {
                            break;
                        }
                    }
                    WaitOutcome::Ready(Err(err)) => {
                        if send_error(&conn, &id, &err).is_err() {
                            break;
                        }
                    }
                    WaitOutcome::Dropped => {
                        let err = ApiError::new(ErrorCode::Internal, "host dropped call without a reply");
                        if send_error(&conn, &id, &err).is_err() {
                            break;
                        }
                    }
                    WaitOutcome::TimedOut => {
                        let err = ApiError::new(ErrorCode::Failed, "host did not reply in time");
                        if send_error(&conn, &id, &err).is_err() {
                            break;
                        }
                    }
                    WaitOutcome::Stopped => break,
                }
            }
        }
    }

    conn.shutdown();
}

enum AuthOutcome {
    Allow,
    Deny(ApiError),
    Stopped,
}

fn decide_resources(
    method_def: &'static Method,
    params: &Map<String, Value>,
    profile: &Profile,
) -> Result<Vec<Option<String>>, ApiError> {
    let resources = call_resources(method_def, params);
    let mut to_ask: Vec<Option<String>> = Vec::new();

    for resource in &resources {
        match profile.decide(method_def.name, resource.as_deref()) {
            Decision::Deny => return Err(refusal(profile, method_def.name, resource.as_deref())),
            Decision::Ask => to_ask.push(resource.clone()),
            Decision::Allow => {}
        }
    }

    Ok(to_ask)
}

fn authorize_call(
    method_def: &'static Method,
    params: &Map<String, Value>,
    profile: &mut Profile,
    session: &mut Session,
    conn: &Arc<Connection>,
    shared: &Shared,
) -> AuthOutcome {
    let to_ask = match decide_resources(method_def, params, profile) {
        Ok(to_ask) => to_ask,
        Err(err) => return AuthOutcome::Deny(err),
    };

    let questions: Vec<_> = to_ask
        .into_iter()
        .map(|resource| {
            let rule = rule_for(method_def.name, resource.as_deref());
            (resource, rule)
        })
        .collect();
    let deny = |rule| {
        AuthOutcome::Deny(ApiError::permission_denied(format!("permission denied for {}", method_def.name), rule))
    };
    if let Some((_, rule)) = questions.iter().find(|(_, rule)| session.denied.contains(rule)) {
        return deny(rule.clone());
    }

    for (resource, rule) in questions {
        // Re-check in case an earlier `Answer::Always` already allowed this resource.
        if profile.decide(method_def.name, resource.as_deref()) == Decision::Allow {
            continue;
        }
        let slot = new_slot(Some(thread::current()));
        let deadline = Instant::now() + shared.ask_timeout;
        let ask = Ask {
            profile: profile.name.clone(),
            client: session.client.clone(),
            method: method_def,
            resource,
            rule: rule.clone(),
            slot: Some(Arc::clone(&slot)),
            deadline,
            conn: Arc::downgrade(conn),
            stopped: Arc::clone(&shared.stopped),
        };
        if !shared.queue.push(Incoming::Ask(ask)) {
            return AuthOutcome::Stopped;
        }
        match wait_for_slot(&slot, deadline, conn, &shared.stopped) {
            WaitOutcome::Ready(Answer::Once) => {}
            WaitOutcome::Ready(Answer::Always) => {
                if let Ok(mut cache) = shared.agents.lock()
                    && let Some(updated) = cache.add_allow_rule(&session.token, &rule)
                {
                    *profile = updated;
                }
            }
            WaitOutcome::Ready(Answer::Deny) => {
                session.denied.insert(rule.clone());
                return deny(rule);
            }
            WaitOutcome::Dropped | WaitOutcome::TimedOut => return deny(rule),
            WaitOutcome::Stopped => return AuthOutcome::Stopped,
        }
    }

    AuthOutcome::Allow
}

fn call_resources(method_def: &Method, params: &Map<String, Value>) -> Vec<Option<String>> {
    let mut resources = Vec::new();
    for param in method_def.params {
        if param.resource.is_some()
            && let Some(value) = params.get(param.name).and_then(Value::as_str)
        {
            resources.push(Some(value.to_string()));
        }
    }
    if resources.is_empty() {
        resources.push(None);
    }
    resources
}

fn validate_params(method_def: &Method, mut params: Map<String, Value>) -> Result<Map<String, Value>, ApiError> {
    for key in params.keys() {
        if !method_def.params.iter().any(|param| param.name == key) {
            return Err(ApiError::new(ErrorCode::InvalidParams, format!("unknown param: {key}")));
        }
    }

    for param in method_def.params {
        let Some(value) = params.get_mut(param.name) else {
            if param.required {
                return Err(ApiError::new(ErrorCode::InvalidParams, format!("missing required param: {}", param.name)));
            }
            continue;
        };
        match param.kind {
            ParamKind::Text => {
                let Some(text) = value.as_str() else {
                    return Err(ApiError::new(ErrorCode::InvalidParams, format!("param {} must be text", param.name)));
                };
                if param.resource == Some(Resource::Path) {
                    let Some(normalized) = VaultPath::new(text) else {
                        return Err(ApiError::new(
                            ErrorCode::InvalidParams,
                            format!("param {} is not a valid vault path", param.name),
                        ));
                    };
                    *value = Value::String(normalized.as_str().to_string());
                }
            }
            ParamKind::Integer => {
                if value.as_i64().is_none() {
                    return Err(ApiError::new(
                        ErrorCode::InvalidParams,
                        format!("param {} must be an integer", param.name),
                    ));
                }
            }
            ParamKind::Flag => {
                if !value.is_boolean() {
                    return Err(ApiError::new(
                        ErrorCode::InvalidParams,
                        format!("param {} must be a boolean", param.name),
                    ));
                }
            }
            ParamKind::List => {
                let Some(items) = value.as_array() else {
                    return Err(ApiError::new(
                        ErrorCode::InvalidParams,
                        format!("param {} must be a list of strings", param.name),
                    ));
                };
                if !items.iter().all(Value::is_string) {
                    return Err(ApiError::new(
                        ErrorCode::InvalidParams,
                        format!("param {} must contain only strings", param.name),
                    ));
                }
            }
            ParamKind::Json => {}
        }
    }

    if method_def.name == "events.subscribe"
        && let Some(items) = params.get("kinds").and_then(Value::as_array)
    {
        for item in items {
            if let Some(kind) = item.as_str()
                && !EVENT_KINDS.contains(&kind)
            {
                return Err(ApiError::new(ErrorCode::InvalidParams, format!("unknown event kind: {kind}")));
            }
        }
    }

    Ok(params)
}

fn subscribe_kinds(params: &Map<String, Value>) -> Vec<String> {
    let requested: Vec<String> = params
        .get("kinds")
        .and_then(Value::as_array)
        .map(|items| {
            let mut out = Vec::new();
            for item in items {
                if let Some(kind) = item.as_str()
                    && !out.iter().any(|existing| existing == kind)
                {
                    out.push(kind.to_string());
                }
            }
            out
        })
        .unwrap_or_default();
    if requested.is_empty() { EVENT_KINDS.iter().map(|kind| (*kind).to_string()).collect() } else { requested }
}

fn wait_for_slot<T>(slot: &Slot<T>, deadline: Instant, conn: &Connection, stopped: &AtomicBool) -> WaitOutcome<T> {
    loop {
        let Ok(mut state) = slot.state.lock() else { return WaitOutcome::Dropped };
        if stopped.load(Ordering::Acquire) || conn.peer_closed() {
            return WaitOutcome::Stopped;
        }
        match std::mem::replace(&mut *state, SlotState::Pending) {
            SlotState::Ready(value) => return WaitOutcome::Ready(value),
            SlotState::Dropped => return WaitOutcome::Dropped,
            SlotState::Pending => {}
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return WaitOutcome::TimedOut;
        }
        drop(state);
        thread::park_timeout(remaining.min(WAIT_SLICE));
    }
}

fn send_result(conn: &Connection, id: &Value, result: &Value) -> io::Result<()> {
    let frame = encode_result(id, result)?;
    conn.write_frame(&frame)
}

fn send_error(conn: &Connection, id: &Value, error: &ApiError) -> io::Result<()> {
    let frame = encode_error(id, error)?;
    conn.write_frame(&frame)
}

fn encode_event(event: &Event) -> io::Result<Vec<u8>> {
    let mut params = Map::new();
    params.insert("kind".to_string(), Value::String(event.kind.to_string()));
    params.insert("paths".to_string(), Value::Array(event.paths.iter().cloned().map(Value::String).collect()));
    for (key, value) in &event.extra {
        if key != "kind" && key != "paths" {
            params.insert(key.clone(), value.clone());
        }
    }
    let msg = json!({
        "jsonrpc": "2.0",
        "method": "event",
        "params": Value::Object(params),
    });
    encode_line(&msg)
}
