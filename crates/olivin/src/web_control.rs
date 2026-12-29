//! The agent API on the pages of the web viewer: a call is kept until its script is done.
//! Contract: `docs/contracts.md`, "The pages of the web viewer".

use std::future::poll_fn;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use gpui::{App, AsyncApp, Context, Task, WeakEntity};
use olivin_agent_api::{ApiError, Call, ErrorCode};
use olivin_web_view::WebView;
use olivin_web_view::automation::{self, RefEntry, Refusal};
use reqwest::Url;
use serde_json::{Value, json};

use super::super::web_tab::WebTab;
use super::super::{Tab, TabKind, Target, Workspace};

const SCRIPT_LIMIT: Duration = Duration::from_secs(10);
const WAIT_DEFAULT: u64 = 5_000;
const WAIT_MAX: u64 = 25_000;
const WAIT_POLL: Duration = Duration::from_millis(100);
const CLOSED: &str = "the tab of the page was closed";
const NO_ANSWER: &str = "the page gave no answer in 10 seconds";

/// The web methods answered after their page script finishes.
pub(in super::super) fn answers_later(method: &str) -> bool {
    method.starts_with("web.") && !matches!(method, "web.open" | "web.downloads" | "web.cancelDownload")
}

enum Job {
    /// The script and the element it starts with.
    Snapshot(String, usize),
    Act(String),
    Get(String),
    Upload {
        root: PathBuf,
        path: String,
        target: RefEntry,
    },
    Wait {
        url: String,
        script: String,
        timeout: u64,
    },
}

const UPLOAD_LIMIT: u64 = 1024 * 1024;

fn read_upload(root: &Path, path: &str) -> Result<(String, Vec<u8>), ApiError> {
    use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
    use cap_std::fs::{Dir, OpenOptions};

    let relative = Path::new(path);
    let mut parts = relative.components();
    let Some(Component::Normal(filename)) = parts.next_back() else {
        return Err(failed("invalid upload path"));
    };
    let name = filename.to_str().ok_or_else(|| failed("invalid upload filename"))?;
    let denied = || failed("cannot access upload file");
    let mut dir = Dir::open_ambient_dir(root, cap_std::ambient_authority()).map_err(|_| denied())?;
    // Open each component relative to a held directory handle. A concurrent
    // replacement must not redirect a scoped read through a symbolic link.
    for part in parts {
        let Component::Normal(folder) = part else {
            return Err(denied());
        };
        if folder.to_string_lossy().starts_with('.') {
            return Err(denied());
        }
        dir = dir.open_dir_nofollow(folder).map_err(|_| denied())?;
    }
    if name.starts_with('.') || !dir.symlink_metadata(filename).is_ok_and(|meta| meta.is_file()) {
        return Err(denied());
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    let file = dir.open_with(filename, &options).map_err(|_| denied())?;
    let metadata = file.metadata().map_err(|_| failed("cannot read upload file"))?;
    if !metadata.is_file() || metadata.len() > UPLOAD_LIMIT {
        return Err(failed("upload must be a regular file of at most 1 MiB"));
    }
    let mut bytes = Vec::new();
    file.take(UPLOAD_LIMIT + 1).read_to_end(&mut bytes).map_err(|_| failed("cannot read upload file"))?;
    if bytes.len() as u64 > UPLOAD_LIMIT {
        return Err(failed("upload must be a regular file of at most 1 MiB"));
    }
    Ok((name.to_owned(), bytes))
}

fn failed(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::Failed, message)
}

fn text<'a>(call: &'a Call, name: &str) -> Result<&'a str, ApiError> {
    call.text(name).ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, format!("missing param: {name}")))
}

fn refused(refusal: Refusal) -> ApiError {
    match refusal {
        Refusal::Conflict(url) => ApiError::new(ErrorCode::Conflict, format!("the page is at {url}")),
        Refusal::NotFound(message) => ApiError::new(ErrorCode::NotFound, message),
        Refusal::Failed(message) => failed(message),
    }
}

fn web_address<'a>(tab: &'a Tab, cx: &'a App) -> Option<&'a str> {
    match (&tab.kind, &tab.target) {
        (TabKind::Web(web), _) => Some(web.page.read(cx).address()),
        (TabKind::Parked, Target::Web(address)) => Some(address),
        _ => None,
    }
}

impl Workspace {
    fn download_page(&self, call: &Call, cx: &App) -> Result<&gpui::Entity<WebView>, ApiError> {
        if !self.web_links_enabled() {
            return Err(failed("web pages in the app are off (the setting web_viewer_links)"));
        }
        let url = text(call, "url")?;
        let page = &self.web_page(url, cx, false)?.page;
        if page.read(cx).address() != url {
            return Err(ApiError::new(ErrorCode::NotFound, "the page has navigated away"));
        }
        Ok(page)
    }

    pub(in super::super) fn api_web_downloads(&self, call: &Call, cx: &App) -> Result<Value, ApiError> {
        Ok(self.page_downloads(self.download_page(call, cx)?, cx))
    }

    pub(in super::super) fn api_web_cancel_download(&self, call: &Call, cx: &App) -> Result<Value, ApiError> {
        let page = self.download_page(call, cx)?;
        let id = text(call, "id")?;
        if id.trim().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidParams, "download id must not be empty"));
        }
        Ok(json!({"requested": self.cancel_page_download(page, id, cx)?}))
    }

    /// Starts the script of a web call and answers the call when it is done, after 10 seconds at most.
    pub(in super::super) fn handle_web_call(&mut self, call: Call, cx: &mut Context<Self>) {
        let (page, job) = match self.start_web_call(&call, cx) {
            Ok(started) => started,
            Err(error) => return call.reply(Err(error)),
        };
        cx.spawn(async move |this, cx| {
            let result = match job {
                Job::Snapshot(script, from) => match raw(&page, &script, cx).await {
                    Ok(raw) => this
                        .update(cx, |workspace, _| workspace.store_snapshot(&page, &raw, from))
                        .unwrap_or_else(|_| Err(failed(CLOSED))),
                    Err(error) => Err(error),
                },
                Job::Act(script) => run(&page, &script, cx).await.map(|_| json!({})),
                Job::Get(script) => run(&page, &script, cx).await.map(|value| json!({ "value": value })),
                Job::Upload { root, path, target } => {
                    let read = cx.background_executor().spawn(async move { read_upload(&root, &path) }).await;
                    match read {
                        Ok((name, bytes)) => {
                            run(&page, &automation::upload_script(&target, &name, &bytes), cx).await.map(|_| json!({}))
                        }
                        Err(error) => Err(error),
                    }
                }
                Job::Wait { url, script, timeout } => wait(&page, &url, &script, timeout, cx).await,
            };
            call.reply(result);
        })
        .detach();
    }

    fn start_web_call(&self, call: &Call, cx: &App) -> Result<(WeakEntity<WebView>, Job), ApiError> {
        if !self.web_links_enabled() {
            return Err(failed("web pages in the app are off (the setting web_viewer_links)"));
        }
        let url = text(call, "url")?;
        let tab = self.web_page(url, cx, true)?;
        let target = |name: &str| -> Result<RefEntry, ApiError> {
            let id = text(call, name)?;
            tab.refs.resolve(id, url).cloned().ok_or_else(|| {
                ApiError::new(ErrorCode::NotFound, format!("no element {id} on {url}: take a new snapshot"))
            })
        };
        let job = match call.method().name {
            "web.eval" => {
                let script = text(call, "script")?;
                if script.len() > 64 * 1024 {
                    return Err(ApiError::new(ErrorCode::InvalidParams, "JavaScript exceeds 64 KiB"));
                }
                Job::Get(automation::evaluate_script(url, script))
            }
            "web.screenshot" => Job::Get(automation::screenshot_script(url)),
            "web.cookies" => Job::Get(automation::cookies_script(url)),
            "web.deleteCookie" => Job::Get(
                automation::delete_cookie_script(url, text(call, "name")?)
                    .ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, "invalid cookie name"))?,
            ),
            "web.snapshot" => {
                let from = call.integer("from").map_or(0, |from| usize::try_from(from).unwrap_or(0));
                Job::Snapshot(automation::snapshot_script(url, call.flag("full"), from), from)
            }
            "web.click" => Job::Act(automation::click_script(&target("ref")?, call.flag("double"))),
            "web.fill" => Job::Act(automation::fill_script(&target("ref")?, text(call, "text")?)),
            "web.upload" => Job::Upload {
                root: self.vault_root().to_path_buf(),
                path: text(call, "path")?.to_owned(),
                target: target("ref")?,
            },
            "web.press" => Job::Act(automation::press_script(&target("ref")?, text(call, "key")?)),
            "web.select" => Job::Act(automation::select_script(&target("ref")?, &call.list("values"))),
            "web.scroll" => {
                let element = if call.text("ref").is_some() { Some(target("ref")?) } else { None };
                let (dx, dy) = (call.integer("dx").unwrap_or(0), call.integer("dy").unwrap_or(0));
                Job::Act(automation::scroll_script(url, element.as_ref(), dx, dy))
            }
            "web.wait" => Job::Wait {
                url: url.to_owned(),
                script: automation::wait_script(url, call.text("selector")),
                timeout: call
                    .integer("timeout")
                    .map_or(WAIT_DEFAULT, |ms| u64::try_from(ms).unwrap_or(0).min(WAIT_MAX)),
            },
            "web.get" => {
                let element = target("ref")?;
                let what = text(call, "what")?;
                let script = automation::get_script(&element, what, call.text("attribute")).ok_or_else(|| {
                    ApiError::new(
                        ErrorCode::InvalidParams,
                        "what is text, value, attribute (with attribute), visible, enabled or checked",
                    )
                })?;
                Job::Get(script)
            }
            other => return Err(ApiError::new(ErrorCode::MethodNotFound, format!("unknown method: {other}"))),
        };
        Ok((tab.page.downgrade(), job))
    }

    /// Script calls can fall back to the active tab because the script checks its live URL.
    fn web_page(&self, url: &str, cx: &App, allow_active: bool) -> Result<&WebTab, ApiError> {
        let at_url = |index: &usize| self.tabs.get(*index).and_then(|tab| web_address(tab, cx)) == Some(url);
        let index = self
            .active
            .filter(at_url)
            .or_else(|| (0..self.tabs.len()).find(at_url))
            .or_else(|| {
                self.active.filter(|index| {
                    allow_active && self.tabs.get(*index).and_then(|tab| web_address(tab, cx)).is_some()
                })
            })
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no web tab is at {url}")))?;
        match self.tabs.get(index).map(|tab| &tab.kind) {
            Some(TabKind::Web(web)) => match web.page.read(cx).unavailable() {
                Some(reason) => Err(failed(reason)),
                None => Ok(web),
            },
            _ => Err(failed(format!("the tab of {url} is not loaded yet: show it once"))),
        }
    }

    fn store_snapshot(&mut self, page: &WeakEntity<WebView>, raw: &Value, from: usize) -> Result<Value, ApiError> {
        let page = page.upgrade().ok_or_else(|| failed(CLOSED))?;
        let web = self
            .tabs
            .iter_mut()
            .find_map(|tab| match &mut tab.kind {
                TabKind::Web(web) if web.page == page => Some(web),
                _ => None,
            })
            .ok_or_else(|| failed(CLOSED))?;
        automation::snapshot_result(raw, from, &mut web.refs).map_err(refused)
    }
}

/// The raw answer of one script, `None` when there was none within `limit`.
async fn run_within(
    page: &WeakEntity<WebView>,
    script: &str,
    limit: Duration,
    cx: &mut AsyncApp,
) -> Result<Option<Value>, ApiError> {
    let mut task = page.update(cx, |page, cx| page.run(script, cx)).map_err(|_| failed(CLOSED))?;
    let mut timer = cx.background_executor().timer(limit);
    match first(&mut task, &mut timer).await {
        Some(result) => result.map(Some).map_err(failed),
        None => Ok(None),
    }
}

/// The `value` of one script, or why there is none.
async fn run(page: &WeakEntity<WebView>, script: &str, cx: &mut AsyncApp) -> Result<Value, ApiError> {
    automation::answer(&raw(page, script, cx).await?).map_err(refused)
}

/// The whole answer of one script within 10 seconds.
async fn raw(page: &WeakEntity<WebView>, script: &str, cx: &mut AsyncApp) -> Result<Value, ApiError> {
    run_within(page, script, SCRIPT_LIMIT, cx).await?.ok_or_else(|| failed(NO_ANSWER))
}

/// Asks again while the page gives no answer yet or is still at another address, as right after `web.open`; at the
/// deadline the last cause is the error.
async fn wait(
    page: &WeakEntity<WebView>,
    url: &str,
    script: &str,
    timeout: u64,
    cx: &mut AsyncApp,
) -> Result<Value, ApiError> {
    let executor = cx.background_executor().clone();
    let deadline = executor.now() + Duration::from_millis(timeout);
    loop {
        let limit = SCRIPT_LIMIT.min(deadline.saturating_duration_since(executor.now()).max(WAIT_POLL));
        let cause = match run_within(page, script, limit, cx).await {
            // The page drops scripts before its first load; a closed tab ends the wait.
            Err(error) if page.upgrade().is_some() => error,
            Err(_) => return Err(failed(CLOSED)),
            Ok(None) => failed(NO_ANSWER),
            Ok(Some(raw)) => match automation::answer(&raw) {
                Ok(Value::Bool(true)) => return Ok(json!({})),
                Ok(_) => failed(format!("not there after {timeout} ms")),
                // The same address in another spelling never becomes the one of the call.
                Err(Refusal::Conflict(at))
                    if Url::parse(&at).ok().is_some_and(|at| Url::parse(url).ok() == Some(at)) =>
                {
                    return Err(refused(Refusal::Conflict(at)));
                }
                Err(Refusal::Conflict(at)) => refused(Refusal::Conflict(at)),
                Err(other) => return Err(refused(other)),
            },
        };
        if executor.now() >= deadline {
            return Err(cause);
        }
        executor.timer(WAIT_POLL).await;
    }
}

/// The value of `task`, or `None` when `limit` comes first.
pub(in crate::workspace) async fn first<T: Unpin>(task: &mut Task<T>, limit: &mut Task<()>) -> Option<T> {
    poll_fn(|cx| {
        if let Poll::Ready(value) = Pin::new(&mut *task).poll(cx) {
            return Poll::Ready(Some(value));
        }
        if Pin::new(&mut *limit).poll(cx).is_ready() { Poll::Ready(None) } else { Poll::Pending }
    })
    .await
}

#[cfg(test)]
#[path = "web_control_tests.rs"]
mod tests;
