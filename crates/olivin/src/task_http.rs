//! The local HTTP server for programs that know TaskNotes (F51, X04): off until switched on, `127.0.0.1` only, a bearer
//! token of this device from the credential store, the paths and forms of TaskNotes' HTTP API. Every route is one
//! method `tasks.*`, so it reads and writes the way the agent API does.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use gpui::{ClipboardItem, Context, Task, Window};
use olivin_agent_api::{ApiError, ErrorCode, Otherwise, Profile, local_call};
use percent_encoding::percent_decode_str;
use serde_json::{Map, Value, json};

use super::{Workspace, webhooks::Secrets};

const TOKEN: &str = "http:token";

#[derive(Clone, Debug, Default)]
pub(crate) struct Request {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
    fn query(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
    /// `target` is the second word of the request line.
    pub fn new(method: &str, target: &str) -> Self {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let decode = |s: &str| percent_decode_str(&s.replace('+', " ")).decode_utf8_lossy().into_owned();
        Self {
            method: method.into(),
            path: path.into(),
            query: query
                .split('&')
                .filter(|p| !p.is_empty())
                .map(|p| p.split_once('=').unwrap_or((p, "")))
                .map(|(k, v)| (decode(k), decode(v)))
                .collect(),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
    /// The `Origin` that may read the answer.
    pub origin: Option<String>,
}

impl Response {
    fn json(status: u16, value: &Value) -> Self {
        Self { status, content_type: "application/json", body: value.to_string(), origin: None }
    }
    fn data(status: u16, data: Value) -> Self {
        Self::json(status, &json!({"success": true, "data": data}))
    }
    fn error(status: u16, message: impl Into<String>) -> Self {
        Self::json(status, &json!({"success": false, "error": message.into()}))
    }
}

impl From<ApiError> for Response {
    fn from(error: ApiError) -> Self {
        let status = match error.code {
            ErrorCode::NotFound => 404,
            ErrorCode::PermissionDenied => 403,
            ErrorCode::Internal => 500,
            _ => 400,
        };
        Self::error(status, error.message)
    }
}

pub(crate) type Incoming = (Request, mpsc::Sender<Response>);

/// The listening socket; dropping it stops the server.
pub(crate) struct Server {
    pub port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// Listens on the loopback only. Port 0 takes a free one.
    pub fn start(port: u16, requests: async_channel::Sender<Incoming>) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new().name("olivin-http".into()).spawn(move || {
            for stream in listener.incoming() {
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let requests = requests.clone();
                drop(
                    std::thread::Builder::new().name("olivin-http-call".into()).spawn(move || serve(stream, &requests)),
                );
            }
        })?;
        Ok(Self { port, stop, thread: Some(thread) })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wakes the accept.
        drop(TcpStream::connect(("127.0.0.1", self.port)));
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

fn read_request(reader: &mut impl BufRead) -> Option<Request> {
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let mut request = Request::new(words.next()?, words.next()?);
    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let header = line.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        request.headers.push((name.to_ascii_lowercase(), value.trim().into()));
    }
    let length: u64 = request.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    reader.take(length).read_to_end(&mut request.body).ok()?;
    (request.body.len() as u64 == length).then_some(request)
}

fn serve(stream: TcpStream, requests: &async_channel::Sender<Incoming>) {
    // A silent client does not keep its thread for good.
    drop(stream.set_read_timeout(Some(Duration::from_secs(30))));
    let Some(request) = read_request(&mut BufReader::new(&stream)) else { return };
    let (answer, wait) = mpsc::channel();
    let response = match requests.send_blocking((request, answer)) {
        Ok(()) => wait.recv().unwrap_or_else(|_| Response::error(500, "No answer")),
        Err(_) => Response::error(500, "The app is closing"),
    };
    let reason = match response.status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    };
    let cors = response.origin.map_or_else(String::new, |origin| {
        format!(
            "Access-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\n\
             Access-Control-Allow-Methods: GET, POST, PUT, DELETE, OPTIONS\r\nVary: Origin\r\n"
        )
    });
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n{cors}\r\n",
        response.status,
        response.content_type,
        response.body.len()
    );
    let mut out = &stream;
    // The client may be gone.
    drop(out.write_all(head.as_bytes()).and_then(|()| out.write_all(response.body.as_bytes())));
}

/// Loopback pages and extensions of browsers, as TaskNotes allows them, and what the user listed.
fn origin_allowed(origin: &str, listed: &str) -> bool {
    if listed.split([',', ';', ' ']).any(|o| !o.is_empty() && o.trim_end_matches('/') == origin) {
        return true;
    }
    if let Some(id) = ["chrome-extension://", "moz-extension://"].iter().find_map(|p| origin.strip_prefix(p)) {
        return !id.is_empty() && !id.contains(['/', ':', '@', '?', '#']);
    }
    let Some(host) = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")) else { return false };
    ["localhost", "127.0.0.1", "[::1]"].iter().any(|local| {
        host.strip_prefix(local).is_some_and(|rest| {
            rest.is_empty() || rest.strip_prefix(':').is_some_and(|port| port.parse::<u16>().is_ok())
        })
    })
}

/// Compares without ending at the first wrong byte.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// Every route, for the documentation.
const ROUTES: &[(&str, &str)] = &[
    ("get", "/api/health"),
    ("get", "/api/docs"),
    ("get", "/api/docs/ui"),
    ("post", "/api/nlp/parse"),
    ("post", "/api/nlp/create"),
    ("get", "/api/tasks"),
    ("post", "/api/tasks"),
    ("get", "/api/tasks/{id}"),
    ("put", "/api/tasks/{id}"),
    ("delete", "/api/tasks/{id}"),
    ("post", "/api/tasks/{id}/toggle-status"),
    ("post", "/api/tasks/{id}/archive"),
    ("post", "/api/tasks/{id}/complete-instance"),
    ("post", "/api/tasks/{id}/materialize-occurrence"),
    ("post", "/api/tasks/query"),
    ("get", "/api/filter-options"),
    ("get", "/api/stats"),
    ("post", "/api/bases/default-files/update"),
    ("post", "/api/tasks/{id}/time/start"),
    ("post", "/api/tasks/{id}/time/start-with-description"),
    ("post", "/api/tasks/{id}/time/stop"),
    ("get", "/api/tasks/{id}/time"),
    ("get", "/api/time/active"),
    ("get", "/api/time/summary"),
    ("post", "/api/pomodoro/start"),
    ("post", "/api/pomodoro/stop"),
    ("post", "/api/pomodoro/pause"),
    ("post", "/api/pomodoro/resume"),
    ("get", "/api/pomodoro/status"),
    ("get", "/api/pomodoro/sessions"),
    ("get", "/api/pomodoro/stats"),
    ("get", "/api/calendars"),
    ("get", "/api/calendars/google"),
    ("get", "/api/calendars/microsoft"),
    ("get", "/api/calendars/subscriptions"),
    ("get", "/api/calendars/events"),
    ("get", "/api/webhooks"),
    ("get", "/api/webhooks/deliveries"),
];

fn openapi(port: u16) -> Value {
    let mut paths = Map::new();
    for (method, path) in ROUTES {
        let entry = paths.entry(*path).or_insert_with(|| json!({}));
        if let Some(entry) = entry.as_object_mut() {
            entry.insert((*method).into(), json!({"responses": {"200": {"description": "success and data"}}}));
        }
    }
    json!({"openapi": "3.0.0", "info": {"title": "Olivine task API", "version": "1"},
        "servers": [{"url": format!("http://127.0.0.1:{port}")}],
        "components": {"securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}}},
        "security": [{"bearer": []}], "paths": paths})
}

/// The method of a route and its params; `Err` is the answer when there is none.
fn route(request: &Request) -> Result<(&'static str, Map<String, Value>), Response> {
    let body: Value = if request.body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&request.body).map_err(|_| Response::error(400, "The body is no JSON"))?
    };
    let text = |k: &str| body.get(k).and_then(Value::as_str);
    let mut params = Map::new();
    let put = |params: &mut Map<String, Value>, key: &str, value: Option<&str>| {
        if let Some(value) = value {
            params.insert(key.into(), value.into());
        }
    };
    let number = |params: &mut Map<String, Value>, key: &str, value: Option<&str>| {
        if let Some(value) = value {
            let n: i64 = value.parse().map_err(|_| Response::error(400, format!("{key} is a whole number")))?;
            params.insert(key.into(), n.into());
        }
        Ok::<_, Response>(())
    };
    let parts: Vec<&str> = request.path.trim_matches('/').split('/').collect();
    let id = |raw: &str| percent_decode_str(raw).decode_utf8_lossy().into_owned();
    let method = match (request.method.as_str(), parts.as_slice()) {
        ("POST", ["api", "nlp", kind @ ("parse" | "create")]) => {
            let said =
                text("text").ok_or_else(|| Response::error(400, "Text field is required and must be a string"))?;
            params.insert("text".into(), said.into());
            if *kind == "parse" { "tasks.parse" } else { "tasks.capture" }
        }
        ("GET", ["api", "tasks"]) => {
            const FILTERS: &[&str] = &[
                "status",
                "priority",
                "tag",
                "project",
                "context",
                "due_before",
                "due_after",
                "overdue",
                "completed",
                "archived",
                "sort",
            ];
            if let Some((name, _)) = request.query.iter().find(|(k, _)| FILTERS.contains(&k.as_str())) {
                return Err(Response::error(400, format!("Use POST /api/tasks/query to filter by {name}")));
            }
            number(&mut params, "limit", request.query("limit"))?;
            number(&mut params, "offset", request.query("offset"))?;
            // TaskNotes' page: 50 tasks, at most 200.
            let limit = params.get("limit").and_then(Value::as_i64).unwrap_or(50).clamp(0, 200);
            params.insert("limit".into(), limit.into());
            "tasks.list"
        }
        ("POST", ["api", "tasks"]) => {
            params.insert("task".into(), body.clone());
            "tasks.create"
        }
        ("POST", ["api", "tasks", "query"]) => {
            params.insert("filter".into(), body.clone());
            "tasks.query"
        }
        ("GET", ["api", "filter-options"]) => "tasks.filters",
        ("GET", ["api", "stats"]) => "tasks.stats",
        ("POST", ["api", "bases", "default-files", "update"]) => "tasks.bases",
        (verb, ["api", "tasks", task, rest @ ..]) => {
            params.insert("path".into(), id(task).into());
            match (verb, rest) {
                ("GET", []) => "tasks.get",
                ("PUT", []) => {
                    params.insert("task".into(), body.clone());
                    "tasks.update"
                }
                ("DELETE", []) => "tasks.delete",
                ("POST", ["toggle-status"]) => "tasks.toggle",
                ("POST", ["archive"]) => "tasks.archive",
                ("POST", ["complete-instance"]) => {
                    let (date, alias) = (text("date"), text("instanceDate"));
                    if date.zip(alias).is_some_and(|(a, b)| a != b) {
                        return Err(Response::error(400, "date and instanceDate differ"));
                    }
                    put(&mut params, "date", date.or(alias));
                    "tasks.complete"
                }
                ("POST", ["materialize-occurrence"]) => {
                    put(&mut params, "date", text("date"));
                    "tasks.materialize"
                }
                ("POST", ["time", "start" | "start-with-description"]) => {
                    put(&mut params, "description", text("description"));
                    "tasks.start"
                }
                ("POST", ["time", "stop"]) => "tasks.stop",
                ("GET", ["time"]) => "tasks.status",
                _ => return Err(Response::error(404, "No such route")),
            }
        }
        ("GET", ["api", "time", "active"]) => "tasks.status",
        ("GET", ["api", "time", "summary"]) => {
            for key in ["period", "from", "to"] {
                put(&mut params, key, request.query(key));
            }
            "tasks.summary"
        }
        ("POST", ["api", "pomodoro", "start"]) => {
            let task = text("taskId").map(id);
            put(&mut params, "path", task.as_deref());
            if let Some(n) = body.get("duration").and_then(Value::as_i64) {
                params.insert("duration".into(), n.into());
            }
            "tasks.pomodoro_start"
        }
        ("POST", ["api", "pomodoro", "stop"]) => "tasks.pomodoro_stop",
        ("POST", ["api", "pomodoro", "pause"]) => "tasks.pomodoro_pause",
        ("POST", ["api", "pomodoro", "resume"]) => "tasks.pomodoro_resume",
        ("GET", ["api", "pomodoro", "status"]) => "tasks.pomodoro_status",
        ("GET", ["api", "pomodoro", "sessions"]) => {
            number(&mut params, "limit", request.query("limit"))?;
            put(&mut params, "date", request.query("date"));
            "tasks.pomodoro_sessions"
        }
        ("GET", ["api", "pomodoro", "stats"]) => {
            put(&mut params, "date", request.query("date"));
            "tasks.pomodoro_stats"
        }
        ("GET", ["api", "calendars"] | ["api", "calendars", "google" | "microsoft" | "subscriptions"]) => {
            "tasks.calendars"
        }
        ("GET", ["api", "calendars", "events"]) => {
            put(&mut params, "start", request.query("start"));
            put(&mut params, "end", request.query("end"));
            "tasks.events"
        }
        _ => return Err(Response::error(404, "No such route")),
    };
    Ok((method, params))
}

/// The server and the task that answers it.
pub(crate) struct Host {
    server: Server,
    _task: Task<()>,
}

impl Workspace {
    fn http_setting(&self, key: &str) -> Option<&Value> {
        self.settings.as_ref().and_then(|(_, s)| s.task_notes.get(key))
    }

    /// The port the server should listen on; `None` when it is off.
    fn http_wanted(&self) -> Option<u16> {
        if !self.http_setting("http_api").and_then(Value::as_bool).unwrap_or(false) {
            return None;
        }
        let port = self.http_setting("http_port").and_then(Value::as_str).unwrap_or_default().trim();
        if port.is_empty() { Some(8080) } else { port.parse().ok() }
    }

    pub(crate) fn http_port(&self) -> Option<u16> {
        self.tasks.http.as_ref().map(|h| h.server.port)
    }

    /// Starts or stops the server to match the settings.
    pub(super) fn sync_http(&mut self, cx: &mut Context<Self>) {
        let wanted = self.http_wanted();
        let fits = |port: u16| port == 0 || self.http_port() == Some(port);
        if wanted.is_some_and(fits) && self.tasks.http.is_some() || wanted.is_none() && self.tasks.http.is_none() {
            self.tasks.http_failed = None;
            return;
        }
        self.tasks.http = None;
        let Some(port) = wanted else { return };
        if self.tasks.http_failed == Some(port) {
            return;
        }
        let (send, requests) = async_channel::unbounded::<Incoming>();
        let server = match Server::start(port, send) {
            Ok(server) => server,
            Err(e) => {
                self.tasks.http_failed = Some(port);
                return self.report(format!("Cannot start the task API on port {port}: {e}"), cx);
            }
        };
        // A token is there before the first request.
        if let Err(e) = self.http_token(false, cx) {
            self.report(e, cx);
        }
        let window = self.window;
        let task = cx.spawn(async move |this, cx| {
            while let Ok((request, answer)) = requests.recv().await {
                let response = window
                    .update(cx, |_, window, cx| this.update(cx, |this, cx| this.http_answer(&request, window, cx)));
                let Ok(Ok(response)) = response else { break };
                // The client may be gone.
                drop(answer.send(response));
            }
        });
        self.tasks.http = Some(Host { server, _task: task });
    }

    /// The token of this device; a new one when there is none or `renew` is set.
    fn http_token(&self, renew: bool, cx: &mut Context<Self>) -> Result<String, String> {
        let secrets = Secrets::of(cx);
        if !renew && let Some(token) = secrets.get(TOKEN)?.filter(|t| !t.is_empty()) {
            return Ok(token);
        }
        let token = olivin_agent_api::new_token().map_err(|_| "Cannot make a token")?;
        secrets.set(TOKEN, &token)?;
        Ok(token)
    }

    pub(crate) fn copy_http_token(&mut self, renew: bool, cx: &mut Context<Self>) {
        match self.http_token(renew, cx) {
            Ok(token) => {
                cx.write_to_clipboard(ClipboardItem::new_string(token));
                self.report("Task API token copied", cx);
            }
            Err(e) => self.report(e, cx),
        }
    }

    pub(super) fn http_answer(&mut self, request: &Request, window: &mut Window, cx: &mut Context<Self>) -> Response {
        let origin = request.header("origin");
        let listed = self.http_setting("http_origins").and_then(Value::as_str).unwrap_or_default();
        if origin.is_some_and(|o| !origin_allowed(o, listed)) {
            return Response::error(403, "This origin is not allowed");
        }
        let mut response = if request.method == "OPTIONS" {
            Response { status: 204, content_type: "text/plain", body: String::new(), origin: None }
        } else {
            self.http_authorized(request, window, cx)
        };
        response.origin = origin.map(str::to_owned);
        response
    }

    fn http_authorized(&mut self, request: &Request, window: &mut Window, cx: &mut Context<Self>) -> Response {
        let token = Secrets::of(cx).get(TOKEN).ok().flatten().filter(|t| !t.is_empty());
        let given = request.header("authorization").and_then(|v| v.strip_prefix("Bearer "));
        if !token.zip(given).is_some_and(|(token, given)| same_secret(&token, given.trim())) {
            return Response::error(401, "Authentication required");
        }
        let root = self.session.vault().root();
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let vault = json!({"name": name, "path": root.to_string_lossy()});
        match (request.method.as_str(), request.path.trim_end_matches('/')) {
            ("GET", "/api/health") => {
                return Response::data(
                    200,
                    json!({"status": "ok", "vault": vault,
                    "timestamp": chrono::Utc::now().to_rfc3339()}),
                );
            }
            ("GET", "/api/docs") => return Response::json(200, &openapi(self.http_port().unwrap_or(8080))),
            ("GET", "/api/docs/ui") => {
                let rows: String =
                    ROUTES.iter().map(|(m, p)| format!("<li><code>{} {p}</code></li>", m.to_uppercase())).collect();
                return Response {
                    status: 200,
                    content_type: "text/html; charset=utf-8",
                    body: format!(
                        "<!doctype html><title>Olivine task API</title><h1>Olivine task API</h1><ul>{rows}</ul>"
                    ),
                    origin: None,
                };
            }
            ("GET", "/api/webhooks") => {
                let hooks: Vec<Value> = self
                    .webhooks()
                    .into_iter()
                    .map(|h| json!({"id": h.id, "url": h.url, "events": h.events, "active": h.active}))
                    .collect();
                return Response::data(200, json!({"webhooks": hooks}));
            }
            ("GET", "/api/webhooks/deliveries") => {
                return Response::data(200, json!({"deliveries": self.tasks.webhooks.deliveries}));
            }
            (_, path) if path == "/api/webhooks" || path.starts_with("/api/webhooks/") => {
                return Response::error(403, "Webhooks are made and changed in Settings only");
            }
            _ => {}
        }
        let (method, params) = match route(request) {
            Ok(found) => found,
            Err(response) => return response,
        };
        // The token is the user's own: it reads and writes tasks as the user does.
        let profile = Profile {
            name: "task-api".into(),
            token: String::new(),
            allow: vec!["*".into()],
            ask: vec![],
            deny: vec![],
            otherwise: Otherwise::Deny,
        };
        let parsing = request.path.ends_with("/nlp/create").then(|| params.get("text").cloned()).flatten();
        let call = match local_call(&profile, method, params) {
            Ok((call, _answered)) => call,
            Err(error) => return error.into(),
        };
        let data = match self.api_task(&call, window, cx) {
            Ok(data) => data,
            Err(error) => return error.into(),
        };
        let data = match (request.path.as_str(), parsing) {
            (_, Some(Value::String(text))) => {
                json!({"task": data, "parsed": self.api_parse(&text).get("parsed")})
            }
            (path, _) if path.starts_with("/api/calendars/") && !path.ends_with("/events") => {
                let part = path.rsplit('/').next().unwrap_or_default();
                data.get(part).cloned().unwrap_or(data)
            }
            _ => data,
        };
        let mut data = data;
        if matches!(method, "tasks.list" | "tasks.query")
            && let Some(map) = data.as_object_mut()
        {
            map.insert("vault".into(), vault);
        }
        let created = matches!(method, "tasks.create" | "tasks.capture");
        Response::data(if created { 201 } else { 200 }, data)
    }
}

#[cfg(test)]
#[path = "task_http_tests.rs"]
mod tests;
