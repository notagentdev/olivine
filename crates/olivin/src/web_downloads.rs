//! Files a page offers: the app loads them itself, with the cookies of the page, into the folder for downloads of the
//! system, so that it can show how far one is and stop it. The web view tells neither.
//! Contract: `docs/contracts.md`, "Web viewer: reader view, saving, ad blocking, history".

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use olivin_web_view::Cookie;
use reqwest::{Client, Response, Url, header, redirect::Policy};

const MAX_REDIRECTS: usize = 20;
/// How often a waiting download looks whether it is to stop.
const LOOK: Duration = Duration::from_millis(100);
/// How long a server may send nothing.
const SILENCE: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Running,
    Done,
    Stopped,
    Failed(String),
}

#[derive(Debug)]
struct Shared {
    done: AtomicU64,
    /// 0 while the server has not said how much comes.
    total: AtomicU64,
    stop: AtomicBool,
    state: Mutex<State>,
}

/// One row: a file that comes, or came.
#[derive(Clone, Debug)]
pub(crate) struct Download {
    /// Opaque identifier shared by all clones of this row.
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    /// The address, when the web view itself writes the file: a `blob:` or `data:` address, which only the page has.
    pub by_view: Option<String>,
    /// Page identity and exact address at the time the transfer was offered.
    pub origin: Option<(gpui::EntityId, String)>,
    shared: Arc<Shared>,
}

/// What a download needs of the page that offered it.
pub(crate) struct Request {
    pub address: String,
    pub page: String,
    pub agent: String,
    pub cookies: Vec<Cookie>,
}

impl Download {
    fn new(name: String, path: PathBuf, by_view: Option<String>, state: State) -> Self {
        let shared = Shared {
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            state: Mutex::new(state),
        };
        Self { id: format!("{:032x}", fastrand::u128(..)), name, path, by_view, origin: None, shared: Arc::new(shared) }
    }

    /// A file the web view writes to `path`.
    pub(crate) fn watched(address: String, path: PathBuf) -> Self {
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        Self::new(name, path, Some(address), State::Running)
    }

    /// Loads the file of `request` into `folder`, under the first free name after `name`.
    pub(crate) fn start(request: Request, folder: &Path, name: &str) -> Self {
        let (path, file) = match free_file(folder, name) {
            Ok(free) => free,
            Err(error) => {
                let state = State::Failed(format!("Cannot write the file: {error}"));
                return Self::new(name.to_owned(), folder.join(name), None, state);
            }
        };
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let download = Self::new(name, path.clone(), None, State::Running);
        let shared = download.shared.clone();
        let failed = download.shared.clone();
        let started = std::thread::Builder::new().name("olivin-download".into()).spawn(move || {
            let end = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| error.to_string())
                .and_then(|runtime| runtime.block_on(load(&request, file, &shared)));
            let state = match end {
                _ if shared.stop.load(Ordering::SeqCst) => State::Stopped,
                Ok(()) => State::Done,
                Err(error) => State::Failed(error),
            };
            // A part of a file is no file, and this one is ours: it was made new above.
            if state != State::Done {
                let _ = fs::remove_file(&path);
            }
            *shared.state.lock().unwrap_or_else(PoisonError::into_inner) = state;
        });
        if let Err(error) = started {
            failed.set(State::Failed(error.to_string()));
            let _ = fs::remove_file(&download.path);
        }
        download
    }

    /// Progress held in memory; unlike the UI progress this never probes the filesystem.
    pub(crate) fn reported_bytes(&self) -> u64 {
        self.shared.done.load(Ordering::SeqCst)
    }

    pub(crate) fn state(&self) -> State {
        self.shared.state.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn running(&self) -> bool {
        self.state() == State::Running
    }

    pub(crate) fn stop(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }

    /// Only app-managed running transfers can accept a new stop request.
    pub(crate) fn cancellable(&self) -> bool {
        self.by_view.is_none() && self.running() && !self.shared.stop.load(Ordering::SeqCst)
    }

    pub(crate) fn request_stop(&self) -> bool {
        if self.by_view.is_some() {
            return false;
        }
        let state = self.shared.state.lock().unwrap_or_else(PoisonError::into_inner);
        *state == State::Running && !self.shared.stop.swap(true, Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn synthetic(state: State) -> Self {
        Self::new("test.txt".into(), PathBuf::from("test.txt"), None, state)
    }

    /// The end the web view reports for a file it writes itself.
    pub(crate) fn finished(&self, success: bool) {
        self.shared.set(if success { State::Done } else { State::Failed("The download failed".to_owned()) });
    }

    pub(crate) fn unconfirmed(&self) {
        self.shared.set(State::Failed("Cannot identify which download finished. Check the files.".to_owned()));
    }

    fn bytes(&self) -> u64 {
        match &self.by_view {
            Some(_) => fs::metadata(&self.path).map(|file| file.len()).unwrap_or_default(),
            None => self.shared.done.load(Ordering::SeqCst),
        }
    }

    /// What the row says after the name.
    pub(crate) fn progress(&self) -> String {
        let done = size(self.bytes());
        let total = self.shared.total.load(Ordering::SeqCst);
        match self.state() {
            State::Running if total > 0 => format!("{done} of {}", size(total)),
            State::Running => done,
            State::Done => format!("{done}, done"),
            State::Stopped => "Stopped".to_owned(),
            State::Failed(error) => error,
        }
    }
}

impl Shared {
    fn set(&self, state: State) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = state;
    }
}

pub(crate) fn size(bytes: u64) -> String {
    let units = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1000.;
    let mut unit = 0;
    while size >= 1000. && unit + 1 < units.len() {
        size /= 1000.;
        unit += 1;
    }
    format!("{size:.1} {}", units.get(unit).copied().unwrap_or_default())
}

/// A new file in `folder` named `name`, or `name (1)`, …: never one that was there.
pub(crate) fn free_file(folder: &Path, name: &str) -> std::io::Result<(PathBuf, File)> {
    // Only the last part: a name must not leave the folder.
    let name = Path::new(name).file_name().and_then(|name| name.to_str()).unwrap_or("download");
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    fs::create_dir_all(folder)?;
    let mut counter = 0u32;
    loop {
        let path = if counter == 0 { folder.join(name) } else { folder.join(format!("{stem} ({counter}){extension}")) };
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => counter += 1,
            Err(error) => return Err(error),
        }
    }
}

/// The `Cookie` header the page would send to `url`.
pub(crate) fn cookie_header(cookies: &[Cookie], url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    let fits = |cookie: &&Cookie| {
        let domain = cookie.domain.strip_prefix('.').map_or_else(
            || host.eq_ignore_ascii_case(&cookie.domain),
            |domain| {
                !domain.is_empty()
                    && host.strip_suffix(domain).is_some_and(|front| front.is_empty() || front.ends_with('.'))
            },
        );
        let path = url.path().strip_prefix(&cookie.path);
        !host.is_empty()
            && domain
            && path.is_some_and(|rest| rest.is_empty() || cookie.path.ends_with('/') || rest.starts_with('/'))
            && (!cookie.secure || url.scheme() == "https")
    };
    let pairs: Vec<String> =
        cookies.iter().filter(fits).map(|cookie| format!("{}={}", cookie.name, cookie.value)).collect();
    pairs.join("; ")
}

/// Waits for `future`, and gives up when the download is to stop or the server is silent too long.
async fn unless_stopped<T>(shared: &Shared, future: impl Future<Output = T>) -> Result<T, String> {
    let mut future = std::pin::pin!(future);
    let mut waited = Duration::ZERO;
    loop {
        if shared.stop.load(Ordering::SeqCst) {
            return Err("Stopped".to_owned());
        }
        if let Ok(value) = tokio::time::timeout(LOOK, &mut future).await {
            return Ok(value);
        }
        waited += LOOK;
        if waited >= SILENCE {
            return Err("The server sends nothing".to_owned());
        }
    }
}

async fn answer(request: &Request, shared: &Shared) -> Result<Response, String> {
    let client = Client::builder().redirect_policy(Policy::none()).build().map_err(|error| error.to_string())?;
    let mut url = Url::parse(&request.address).map_err(|_| "The address is not valid".to_owned())?;
    for _ in 0..=MAX_REDIRECTS {
        let mut get = client.get(url.clone());
        let cookies = cookie_header(&request.cookies, &url);
        if !cookies.is_empty() {
            get = get.header(header::COOKIE, cookies);
        }
        if !request.agent.is_empty() {
            get = get.header(header::USER_AGENT, &request.agent);
        }
        // As browsers do: the origin only, and nothing from HTTPS to HTTP.
        if let Some(page) =
            Url::parse(&request.page).ok().filter(|page| page.scheme() != "https" || url.scheme() == "https")
        {
            get = get.header(header::REFERER, format!("{}/", page.origin().ascii_serialization()));
        }
        let response = unless_stopped(shared, get.send()).await?.map_err(|_| "Cannot reach the server".to_owned())?;
        if !response.status().is_redirection() {
            return Ok(response);
        }
        let target = response.headers().get(header::LOCATION).and_then(|value| value.to_str().ok());
        url = target.and_then(|target| url.join(target).ok()).ok_or_else(|| "Invalid redirect".to_owned())?;
    }
    Err("Too many redirects".to_owned())
}

async fn load(request: &Request, mut file: File, shared: &Shared) -> Result<(), String> {
    let mut response = answer(request, shared).await?;
    if !response.status().is_success() {
        return Err(format!("The server answered {}", response.status().as_u16()));
    }
    shared.total.store(response.content_length().unwrap_or_default(), Ordering::SeqCst);
    while let Some(chunk) =
        unless_stopped(shared, response.chunk()).await?.map_err(|_| "The download was interrupted".to_owned())?
    {
        file.write_all(&chunk).map_err(|error| format!("Cannot write the file: {error}"))?;
        shared.done.fetch_add(chunk.len() as u64, Ordering::SeqCst);
    }
    file.flush().map_err(|error| format!("Cannot write the file: {error}"))
}

#[cfg(test)]
#[path = "web_downloads_tests.rs"]
mod tests;
