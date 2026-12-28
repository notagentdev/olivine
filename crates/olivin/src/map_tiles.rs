//! Loads what a map asks for: only after the user's consent for the vault, kept on disk as long as the server
//! allows. The rules about hosts are those of pictures from the web.

use std::collections::{HashSet, VecDeque};
use std::fmt::Write as _;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{EntityId, Global, WeakEntity};
use olivin_base_view::BaseView;
use reqwest::header::{CACHE_CONTROL, EXPIRES, HeaderMap, LOCATION};
use reqwest::{Client, redirect::Policy};
use sha2::{Digest, Sha256};

use super::*;
use crate::workspace::web_pictures::Limits;

const MAX_IN_FLIGHT: usize = 6;
const MAX_REDIRECTS: usize = 5;
/// For an answer that says nothing about how long it may be kept.
const UNSAID: u64 = 7 * 24 * 60 * 60;
/// The vaults whose user said yes, one path a line.
const CONSENT: &str = "consent.txt";

type Answer = Result<Arc<[u8]>, String>;

#[derive(Clone)]
pub(crate) struct Folders {
    pub(crate) cache: Option<PathBuf>,
    pub(crate) data: Option<PathBuf>,
    pub(crate) hosts: Limits,
}

impl Default for Folders {
    fn default() -> Self {
        // A test never touches the folders of the user.
        let own = |dir: Option<PathBuf>| if cfg!(test) { None } else { dir.map(|dir| dir.join("olivin")) };
        Self {
            cache: own(dirs::cache_dir()).map(|dir| dir.join("map-tiles")),
            data: own(dirs::data_dir()).map(|dir| dir.join("map")),
            hosts: Limits::default(),
        }
    }
}

#[derive(Default)]
pub(crate) struct MapStore {
    pub(crate) folders: Folders,
    allowed: Option<HashSet<String>>,
    pending: VecDeque<(String, WeakEntity<BaseView>)>,
    in_flight: usize,
}

impl Global for MapStore {}

impl MapStore {
    fn allowed(&mut self) -> &mut HashSet<String> {
        let data = self.folders.data.as_deref();
        self.allowed.get_or_insert_with(|| {
            let text = data.and_then(|data| fs::read_to_string(data.join(CONSENT)).ok()).unwrap_or_default();
            text.lines().map(str::to_owned).collect()
        })
    }

    fn allow(&mut self, vault: String) -> Result<(), String> {
        self.allowed().insert(vault);
        let Some(data) = &self.folders.data else { return Ok(()) };
        let mut lines: Vec<&str> = self.allowed.iter().flatten().map(String::as_str).collect();
        lines.sort_unstable();
        fs::create_dir_all(data)
            .and_then(|()| fs::write(data.join(CONSENT), lines.join("\n")))
            .map_err(|error| format!("cannot remember the answer about map tiles: {error}"))
    }

    fn pump(cx: &mut App) {
        loop {
            let store = cx.default_global::<Self>();
            if store.in_flight >= MAX_IN_FLIGHT {
                return;
            }
            let Some((address, view)) = store.pending.pop_front() else { return };
            // A map that was closed needs nothing any more.
            if view.upgrade().is_none() {
                continue;
            }
            store.in_flight += 1;
            let folders = store.folders.clone();
            let (send, receive) = async_channel::bounded(1);
            let request = address.clone();
            // Network and disk never run on the foreground executor.
            let _ = std::thread::Builder::new().name("olivin-map-tile".into()).spawn(move || {
                let _ = send.send_blocking(load(&folders, &request));
            });
            cx.spawn(async move |cx| {
                let answer = receive.recv().await.unwrap_or_else(|_| Err("cannot start the download".into()));
                let _ = cx.update(|cx| {
                    cx.default_global::<Self>().in_flight -= 1;
                    let _ = view.update(cx, |view, cx| view.set_map_resources(vec![(address, answer)], cx));
                    Self::pump(cx);
                });
            })
            .detach();
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

/// How many seconds the server allows an answer to be kept; `None` is not at all.
pub(crate) fn keep_for(headers: &HeaderMap) -> Option<u64> {
    let text = |name| headers.get(name).and_then(|value: &reqwest::header::HeaderValue| value.to_str().ok());
    let control = text(CACHE_CONTROL).unwrap_or_default().to_ascii_lowercase();
    let directives: Vec<&str> = control.split(',').map(str::trim).collect();
    if directives.iter().any(|d| matches!(*d, "no-store" | "no-cache")) {
        return None;
    }
    if let Some(age) = directives.iter().find_map(|d| d.strip_prefix("max-age=")) {
        return age.parse().ok().filter(|age| *age > 0);
    }
    match text(EXPIRES) {
        Some(date) => {
            let at = chrono::DateTime::parse_from_rfc2822(date).ok()?.timestamp();
            u64::try_from(at).ok()?.checked_sub(now()).filter(|age| *age > 0)
        }
        None => Some(UNSAID),
    }
}

fn file_name(address: &str) -> String {
    let mut name = String::with_capacity(64);
    for byte in Sha256::digest(address.as_bytes()) {
        let _ = write!(&mut name, "{byte:02x}");
    }
    name
}

/// A kept answer: the first eight bytes say until when it may be used.
fn kept(folder: &Path, address: &str) -> Option<Vec<u8>> {
    let path = folder.join(file_name(address));
    let mut bytes = fs::read(&path).ok()?;
    let until = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
    if until <= now() {
        let _ = fs::remove_file(path);
        return None;
    }
    Some(bytes.split_off(8))
}

fn keep(folder: &Path, address: &str, seconds: u64, body: &[u8]) {
    // A tile that cannot be kept is loaded again.
    let _ = fs::create_dir_all(folder).and_then(|()| {
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        std::io::Write::write_all(&mut file, &now().saturating_add(seconds).to_le_bytes())?;
        std::io::Write::write_all(&mut file, body)?;
        file.persist(folder.join(file_name(address))).map_err(|error| error.error)?;
        Ok(())
    });
}

fn unpacked(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(bytes);
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes.as_slice())
        .read_to_end(&mut out)
        .map_err(|error| format!("cannot unpack: {error}"))?;
    Ok(out)
}

fn load(folders: &Folders, address: &str) -> Answer {
    // The hosts are checked also for what was kept: the address decides, not the disk.
    let url = folders.hosts.address(address).map_err(|error| error.replace("picture", "map"))?;
    if let Some(body) = folders.cache.as_deref().and_then(|folder| kept(folder, address)) {
        return Ok(body.into());
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("cannot start the download: {error}"))?;
    let (body, seconds) = runtime.block_on(async {
        let client = Client::builder()
            .no_proxy()
            .referer(false)
            .redirect_policy(Policy::none())
            .user_agent("Olivine")
            .build()
            .map_err(|_| "cannot start the download".to_owned())?;
        let mut url = url;
        for _ in 0..=MAX_REDIRECTS {
            let time = Duration::from_secs(20);
            let mut response = tokio::time::timeout(time, client.get(url.clone()).send())
                .await
                .map_err(|_| "the download timed out".to_owned())?
                .map_err(|_| "cannot reach the map server".to_owned())?;
            let status = response.status();
            if status.is_redirection() {
                let target = response.headers().get(LOCATION).and_then(|value| value.to_str().ok());
                let next = target.and_then(|target| url.join(target).ok()).ok_or("invalid redirect")?;
                url = folders.hosts.address(next.as_str()).map_err(|error| error.replace("picture", "map"))?;
                continue;
            }
            // A server has no tile for empty sea.
            if status.as_u16() == 204 || status.as_u16() == 404 {
                return Ok((Vec::new(), keep_for(response.headers())));
            }
            if !status.is_success() {
                return Err(format!("the map server answered {status}"));
            }
            let seconds = keep_for(response.headers());
            let mut body = Vec::new();
            while let Some(chunk) = tokio::time::timeout(time, response.chunk())
                .await
                .map_err(|_| "the download timed out".to_owned())?
                .map_err(|_| "the download was interrupted".to_owned())?
            {
                if (body.len() + chunk.len()) as u64 > crate::large_picture::MOST_MEMORY {
                    return Err("the answer does not fit in the memory".to_owned());
                }
                body.extend_from_slice(&chunk);
            }
            return Ok((body, seconds));
        }
        Err("too many redirects".to_owned())
    })?;
    let body = unpacked(body)?;
    if let (Some(folder), Some(seconds)) = (folders.cache.as_deref(), seconds) {
        keep(folder, address, seconds, &body);
    }
    Ok(body.into())
}

impl Workspace {
    fn map_vault(&self) -> String {
        self.session.vault().root().display().to_string()
    }

    /// Whether the user said yes to map tiles in this vault.
    pub(crate) fn map_allowed(&self, cx: &mut App) -> bool {
        let vault = self.map_vault();
        cx.default_global::<MapStore>().allowed().contains(&vault)
    }

    pub(crate) fn allow_map(&mut self, cx: &mut Context<Self>) {
        let vault = self.map_vault();
        if let Err(error) = cx.default_global::<MapStore>().allow(vault) {
            self.report(error, cx);
        }
        let views: Vec<Entity<BaseView>> = self
            .tabs
            .iter()
            .flat_map(|tab| {
                let own = match &tab.kind {
                    TabKind::Base(base) => Some(base.view.clone()),
                    _ => None,
                };
                own.into_iter().chain(tab.note_bases.iter().map(|host| host.base.view.clone()))
            })
            .collect();
        for view in views {
            view.update(cx, |view, cx| view.set_map_consent(true, cx));
        }
    }

    pub(crate) fn map_fetch(&mut self, id: EntityId, addresses: &[String], cx: &mut Context<Self>) {
        if !self.map_allowed(cx) {
            return;
        }
        let Some(view) = self.base(id).map(|base| base.view.downgrade()) else { return };
        let store = cx.default_global::<MapStore>();
        store.pending.extend(addresses.iter().map(|address| (address.clone(), view.clone())));
        MapStore::pump(cx);
    }
}

#[cfg(test)]
#[path = "map_tiles_tests.rs"]
mod map_tiles_tests;
