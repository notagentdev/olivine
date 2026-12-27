//! Opt-in loading for visible editors and bases. Only the host sees the network.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::fs::{self, File, FileTimes};
use std::io::{Cursor, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use gpui::{App, AppContext, Context, Entity, EntityId, Global, WeakEntity};
use image::codecs::webp::WebPDecoder;
use olivin_base_view::BaseView;
use olivin_editor::{Editor, WebPicture};
use olivin_whiteboard::WhiteboardView;
use reqwest::{Client, StatusCode, Url, header::LOCATION, redirect::Policy};
use sha2::{Digest, Sha256};

use super::{TabKind, Workspace};
use crate::large_picture;

const MAX_IN_FLIGHT: usize = 4;
const MAX_REDIRECTS: usize = 5;
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MIB: u64 = 1024 * 1024;
static CACHE_LOCK: Mutex<()> = Mutex::new(());

type LoadResult<T> = Result<T, &'static str>;
const CACHE_ERROR: &str = "Cannot save the picture in the cache";
/// The file in the cache folder that names the address of every picture in it, one `name<TAB>address` a line.
const INDEX: &str = "addresses.tsv";
const NOT_PICTURE: &str = "The response is not a supported picture";
const NO_ROOM: &str = "The memory has no room for this picture";
/// What the frames of an animation may take together, since GPUI keeps all of them: heavier ones are scaled down.
const ANIMATION: u64 = 512 * MIB;

#[derive(Clone)]
pub(crate) struct Limits {
    folder: Option<PathBuf>,
    /// The size above which the pictures not used for the longest time are deleted.
    cache: u64,
    /// How long the server may send nothing.
    timeout: Duration,
    #[cfg(test)]
    loopback: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            folder: dirs::cache_dir().map(|dir| dir.join("olivin").join("web-pictures")),
            cache: 200 * MIB,
            timeout: Duration::from_secs(20),
            #[cfg(test)]
            loopback: false,
        }
    }
}

impl Limits {
    /// What the app uses, in this folder.
    #[cfg(test)]
    pub(crate) fn in_folder_for_test(folder: PathBuf) -> Self {
        Self { folder: Some(folder), loopback: true, ..Self::default() }
    }

    #[cfg(test)]
    pub(crate) fn for_test(folder: PathBuf, cache: u64, timeout: Duration) -> Self {
        Self { folder: Some(folder), cache, timeout, loopback: true }
    }

    pub(crate) fn address(&self, address: &str) -> LoadResult<Url> {
        let url = Url::parse(address).map_err(|_| "Invalid picture address")?;
        self.check_address(&url)?;
        Ok(url)
    }

    fn check_address(&self, url: &Url) -> LoadResult<()> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err("Only HTTP and HTTPS pictures are supported");
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("Picture addresses cannot contain credentials");
        }
        let host = url.host_str().ok_or("The picture address has no host")?;
        let ip = host.trim_matches(['[', ']']).parse::<IpAddr>().ok().map(|ip| ip.to_canonical());
        #[cfg(test)]
        if self.loopback && ip.is_some_and(|ip| ip.is_loopback()) {
            return Ok(());
        }
        // shortcut: the check only sees the host text, resolve and pin DNS answers if that boundary changes.
        let name = host.trim_end_matches('.');
        if name == "localhost"
            || name.ends_with(".localhost")
            || ip.is_some_and(|ip| match ip {
                IpAddr::V4(ip) => {
                    ip.is_loopback()
                        || ip.is_private()
                        || ip.is_link_local()
                        || ip.is_unspecified()
                        || matches!(ip.octets(), [100, 64..=127, ..])
                }
                IpAddr::V6(ip) => {
                    ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local() || ip.is_unspecified()
                }
            })
        {
            return Err("Local and private picture hosts are not allowed");
        }
        Ok(())
    }

    /// Only an explicit request in the link dialog fetches HTML. It never goes in the picture cache.
    pub(super) fn page_head(&self, address: &str) -> Option<Vec<u8>> {
        let url = self.address(address).ok()?;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
        runtime.block_on(async {
            tokio::time::timeout(self.timeout, self.download(url, Some(512 * 1024))).await.ok()?.ok()
        })
    }

    pub(crate) fn load(&self, address: &str) -> WebPicture {
        match self.load_file(address) {
            Ok(path) => WebPicture::File(path),
            Err(reason) => WebPicture::Failed(reason.into()),
        }
    }

    fn load_file(&self, address: &str) -> LoadResult<PathBuf> {
        let url = self.address(address)?;
        let folder = self.folder.as_deref().ok_or(CACHE_ERROR)?;
        let mut name = String::with_capacity(64);
        for byte in Sha256::digest(address.as_bytes()) {
            let _ = write!(&mut name, "{byte:02x}");
        }
        let path = folder.join(name);
        if self.cached_file(folder, &path)? {
            return Ok(path);
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "Cannot start the picture download")?;
        let bytes = drawable(runtime.block_on(self.download(url, None))?)?;
        self.keep(folder, &path, &bytes)?;
        Self::name(folder, &path, address);
        Ok(path)
    }

    async fn in_time<T>(&self, answer: impl Future<Output = T>) -> LoadResult<T> {
        tokio::time::timeout(self.timeout, answer).await.map_err(|_| "Picture download timed out")
    }

    async fn download(&self, mut url: Url, prefix: Option<usize>) -> LoadResult<Vec<u8>> {
        let client = Client::builder()
            .no_proxy()
            .referer(false)
            .redirect_policy(Policy::none())
            .user_agent("Olivine")
            .build()
            .map_err(|_| "Cannot start the picture download")?;
        for hop in 0..=MAX_REDIRECTS {
            let answer = self.in_time(client.get(url.clone()).send()).await?;
            let mut response = answer.map_err(|_| "Cannot reach the picture server")?;
            if matches!(
                response.status(),
                StatusCode::MOVED_PERMANENTLY
                    | StatusCode::FOUND
                    | StatusCode::SEE_OTHER
                    | StatusCode::TEMPORARY_REDIRECT
                    | StatusCode::PERMANENT_REDIRECT
            ) {
                if hop == MAX_REDIRECTS {
                    return Err("Too many picture redirects");
                }
                let target = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or("Invalid picture redirect")?;
                url = url.join(target).map_err(|_| "Invalid picture redirect")?;
                self.check_address(&url)?;
                continue;
            }
            if response.status() == StatusCode::NOT_FOUND {
                return Err("The picture was not found (404)");
            }
            if !response.status().is_success() {
                return Err("The picture server returned an HTTP error");
            }
            let mut bytes = Vec::new();
            while let Some(chunk) =
                self.in_time(response.chunk()).await?.map_err(|_| "The picture download was interrupted")?
            {
                if let Some(limit) = prefix {
                    let room = limit.saturating_sub(bytes.len());
                    bytes.extend_from_slice(chunk.get(..room).unwrap_or(&chunk));
                    if bytes.len() == limit {
                        break;
                    }
                    continue;
                }
                // A server that never stops sending must not fill the memory.
                if (bytes.len() + chunk.len()) as u64 > large_picture::MOST_MEMORY {
                    return Err(NO_ROOM);
                }
                bytes.extend_from_slice(&chunk);
            }
            return Ok(bytes);
        }
        Err("Too many picture redirects")
    }

    fn cached_file(&self, folder: &Path, path: &Path) -> LoadResult<bool> {
        let _lock = CACHE_LOCK.lock().map_err(|_| CACHE_ERROR)?;
        touch(path);
        self.trim(folder, 0).map_err(|_| CACHE_ERROR)?;
        Ok(path.is_file())
    }

    fn keep(&self, folder: &Path, path: &Path, bytes: &[u8]) -> LoadResult<()> {
        let _lock = CACHE_LOCK.lock().map_err(|_| CACHE_ERROR)?;
        let size = bytes.len() as u64;
        fs::create_dir_all(folder).map_err(|_| CACHE_ERROR)?;
        let mut temporary = tempfile::NamedTempFile::new_in(folder).map_err(|_| CACHE_ERROR)?;
        temporary.write_all(bytes).map_err(|_| CACHE_ERROR)?;
        self.trim(folder, size).map_err(|_| CACHE_ERROR)?;
        temporary.persist(path).map_err(|_| CACHE_ERROR)?;
        Ok(())
    }

    /// Notes the address of the picture kept as `path`, for the list of the cache.
    fn name(folder: &Path, path: &Path, address: &str) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else { return };
        if address.contains(['\t', '\n', '\r']) {
            return;
        }
        if let Ok(mut index) = File::options().create(true).append(true).open(folder.join(INDEX)) {
            let _ = writeln!(index, "{name}\t{address}");
        }
    }

    /// The pictures in the cache, the newest first, with their addresses as far as they are known.
    pub(crate) fn cached(&self) -> Vec<Cached> {
        let Some(folder) = self.folder.as_deref() else { return Vec::new() };
        let Ok(_lock) = CACHE_LOCK.lock() else { return Vec::new() };
        let index = fs::read_to_string(folder.join(INDEX)).unwrap_or_default();
        let addresses: HashMap<&str, &str> = index.lines().filter_map(|line| line.split_once('\t')).collect();
        let Ok(dir) = fs::read_dir(folder) else { return Vec::new() };
        let mut pictures: Vec<Cached> = dir
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_str()?.to_owned();
                if name.len() != 64 || !name.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return None;
                }
                let metadata = entry.metadata().ok().filter(fs::Metadata::is_file)?;
                let address = addresses.get(name.as_str()).map_or_else(String::new, |address| (*address).to_owned());
                Some(Cached { address, size: metadata.len(), date: metadata.modified().ok()?, path: entry.path() })
            })
            .collect();
        pictures.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.address.cmp(&b.address)));
        // The index keeps only the pictures that are still there.
        let mut kept = String::new();
        for picture in &pictures {
            if let Some(name) = picture.path.file_name().and_then(|name| name.to_str())
                && !picture.address.is_empty()
            {
                let _ = writeln!(kept, "{name}\t{}", picture.address);
            }
        }
        if kept != index {
            let _ = fs::write(folder.join(INDEX), kept);
        }
        pictures
    }

    /// Deletes the pictures of the cache at `paths`.
    fn delete(&self, paths: &[PathBuf]) {
        let Ok(_lock) = CACHE_LOCK.lock() else { return };
        for path in paths {
            if self.folder.as_deref().is_some_and(|folder| path.parent() == Some(folder)) {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn trim(&self, folder: &Path, incoming: u64) -> std::io::Result<()> {
        let dir = match fs::read_dir(folder) {
            Ok(dir) => dir,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let now = SystemTime::now();
        let mut files = Vec::new();
        let mut remaining = incoming;
        for entry in dir {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.len() != 64 || !name.bytes().all(|byte| byte.is_ascii_hexdigit()) || !entry.file_type()?.is_file() {
                continue;
            }
            let metadata = entry.metadata()?;
            let modified = metadata.modified()?;
            if now.duration_since(modified).is_ok_and(|age| age >= MAX_AGE) {
                fs::remove_file(entry.path())?;
            } else {
                remaining = remaining.saturating_add(metadata.len());
                files.push((metadata.accessed().unwrap_or(modified), metadata.len(), entry.path()));
            }
        }
        if remaining > self.cache {
            files.sort_unstable();
            // The picture used last stays, also when it is larger than the cache.
            if incoming == 0 {
                files.pop();
            }
            for (_, size, path) in files {
                fs::remove_file(path)?;
                remaining -= size;
                if remaining <= self.cache {
                    break;
                }
            }
        }
        Ok(())
    }
}

/// A picture in the cache, as "Files and links" lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cached {
    /// Where it came from; empty for a picture kept before the addresses were noted.
    pub(crate) address: String,
    pub(crate) size: u64,
    /// When it was loaded.
    pub(crate) date: SystemTime,
    pub(crate) path: PathBuf,
}

fn touch(path: &Path) {
    // Windows sets the times only of a file that is open for writing.
    if let Ok(file) = File::options().write(true).open(path) {
        let _ = file.set_times(FileTimes::new().set_accessed(SystemTime::now()));
    }
}

/// The bytes to keep for a picture: its own, or a smaller copy when it is too large to be drawn.
fn drawable(bytes: Vec<u8>) -> LoadResult<Vec<u8>> {
    use image::ImageFormat::{Avif, Bmp, Gif, Jpeg, Png, WebP};
    if let Ok(format) = image::guess_format(&bytes) {
        if !matches!(format, Avif | Bmp | Gif | Jpeg | Png | WebP) {
            return Err(NOT_PICTURE);
        }
        let moves = format == Gif
            || format == WebP && WebPDecoder::new(Cursor::new(&bytes)).map_err(|_| NOT_PICTURE)?.has_animation();
        if moves {
            let lighter = large_picture::lighter(&bytes, format, ANIMATION).ok_or(NOT_PICTURE)?;
            return Ok(lighter.unwrap_or(bytes));
        }
        let picture = large_picture::decode(&bytes, format).ok_or(NOT_PICTURE)?;
        let Some((width, height)) = large_picture::smaller(picture.width(), picture.height()) else {
            return Ok(bytes);
        };
        let mut small = Cursor::new(Vec::new());
        let format = if format == Jpeg { Jpeg } else { Png };
        picture.thumbnail_exact(width, height).write_to(&mut small, format).map_err(|_| NOT_PICTURE)?;
        return Ok(small.into_inner());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| NOT_PICTURE)?;
    let doc = roxmltree::Document::parse(text).map_err(|_| NOT_PICTURE)?;
    if doc.root_element().tag_name().name() != "svg" {
        return Err(NOT_PICTURE);
    }
    // The local SVG renderer can open linked files. Keep only self-contained references.
    if doc
        .descendants()
        .any(|node| node.attributes().any(|attr| attr.name() == "href" && !attr.value().starts_with('#')))
    {
        return Err("An SVG picture must not link to other files");
    }
    let tree = usvg::Tree::from_xmltree(&doc, &usvg::Options::default()).map_err(|_| NOT_PICTURE)?;
    let (width, height) = (tree.size().width(), tree.size().height());
    // GPUI rasterizes SVG pictures of files at twice their intrinsic size.
    let side = large_picture::SIDE as f32 / 2.;
    if width.max(height) > side {
        let small = large_picture::svg(text, (width, height), side).ok_or(NOT_PICTURE)?;
        return Ok(small.into_bytes());
    }
    Ok(bytes)
}

#[test]
fn web_pictures_accept_static_webp_but_not_tiff_or_truncated_webp() {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(2, 1).write_to(&mut bytes, image::ImageFormat::WebP).unwrap();
    let bytes = bytes.into_inner();
    assert_eq!(drawable(bytes.clone()), Ok(bytes.clone()));
    assert_eq!(drawable(bytes[..12].to_vec()), Err(NOT_PICTURE));
    assert_eq!(drawable(b"II*\0".to_vec()), Err(NOT_PICTURE));
}

#[derive(Default)]
pub(super) struct Shown {
    enabled: bool,
    editors: HashSet<EntityId>,
}

#[derive(Clone)]
enum PictureView {
    Editor(WeakEntity<Editor>),
    Base(WeakEntity<BaseView>),
    /// The web pictures of the link cards of a board.
    Board(WeakEntity<WhiteboardView>),
}

impl PictureView {
    fn id(&self) -> EntityId {
        match self {
            Self::Editor(view) => view.entity_id(),
            Self::Base(view) => view.entity_id(),
            Self::Board(view) => view.entity_id(),
        }
    }

    fn addresses(&self, cx: &App) -> Option<Vec<String>> {
        match self {
            Self::Editor(view) => Some(view.upgrade()?.read(cx).web_pictures()),
            Self::Base(view) => Some(view.upgrade()?.read(cx).web_pictures()),
            Self::Board(view) => Some(view.upgrade()?.read(cx).web_pictures()),
        }
    }

    fn is_alive(&self) -> bool {
        match self {
            Self::Editor(view) => view.upgrade().is_some(),
            Self::Base(view) => view.upgrade().is_some(),
            Self::Board(view) => view.upgrade().is_some(),
        }
    }

    fn set(&self, answers: Vec<(String, WebPicture)>, cx: &mut App) {
        match self {
            Self::Editor(view) => {
                let _ = view.update(cx, |view, cx| view.set_web_pictures(answers, cx));
            }
            Self::Base(view) => {
                let _ = view.update(cx, |view, cx| view.set_web_pictures(answers, cx));
            }
            Self::Board(view) => {
                let _ = view.update(cx, |view, cx| view.set_web_pictures(answers, cx));
            }
        }
    }
}

struct Subscriber {
    view: PictureView,
    addresses: Vec<String>,
    #[cfg(test)]
    delivered: Vec<(String, WebPicture)>,
}

/// Shared across vault switches and windows. An entry without an answer is in flight.
#[derive(Default)]
pub(crate) struct Store {
    limits: Limits,
    entries: HashMap<String, Option<WebPicture>>,
    editors: HashMap<EntityId, Subscriber>,
    pending: VecDeque<String>,
    in_flight: usize,
    /// "Load pictures from the web" is on: every picture loads.
    enabled: bool,
    /// The hosts whose pictures load while it is off ("Always from <host>").
    hosts: HashSet<String>,
    /// The pictures asked for one by one while it is off ("Load this picture").
    once: HashSet<String>,
    /// The list of the cache, until a picture is kept or deleted.
    listed: Option<Vec<Cached>>,
}

impl Global for Store {}

impl Store {
    pub(super) fn limits(cx: &mut App) -> Limits {
        cx.default_global::<Self>().limits.clone()
    }

    #[cfg(test)]
    pub(crate) fn for_test(limits: Limits) -> Self {
        Self { limits, ..Self::default() }
    }

    /// Whether the picture at `address` may load now.
    #[cfg(test)]
    pub(crate) fn allows_for_test(&self, address: &str) -> bool {
        self.allowed(address)
    }

    #[cfg(test)]
    pub(crate) fn delivered(&self, id: EntityId) -> &[(String, WebPicture)] {
        self.editors.get(&id).map_or(&[], |subscriber| &subscriber.delivered)
    }

    /// Whether the picture at `address` may load now.
    fn allowed(&self, address: &str) -> bool {
        self.enabled
            || self.once.contains(address)
            || Url::parse(address)
                .ok()
                .and_then(|url| url.host_str().map(str::to_owned))
                .is_some_and(|host| self.hosts.contains(host.trim_matches(['[', ']'])))
    }

    /// The pictures in the cache, newest first.
    pub(crate) fn cache_list(cx: &mut App) -> Vec<Cached> {
        let store = cx.default_global::<Self>();
        if store.listed.is_none() {
            store.listed = Some(store.limits.cached());
        }
        store.listed.clone().unwrap_or_default()
    }

    /// Deletes one picture of the cache, or with `None` all of them. A view that showed one shows its box again.
    pub(crate) fn delete_cached(path: Option<&Path>, cx: &mut App) {
        let pictures = Self::cache_list(cx);
        let gone: Vec<PathBuf> = pictures
            .iter()
            .filter(|picture| path.is_none_or(|path| picture.path == path))
            .map(|picture| picture.path.clone())
            .collect();
        let store = cx.default_global::<Self>();
        store.limits.delete(&gone);
        store.listed = None;
        store.entries.retain(|_, entry| !matches!(entry, Some(WebPicture::File(file)) if gone.contains(file)));
        let views: Vec<_> = store
            .editors
            .values_mut()
            .map(|subscriber| {
                // Shown again, a view asks for its pictures anew.
                subscriber.addresses.clear();
                subscriber.view.clone()
            })
            .collect();
        for view in views {
            Self::apply(&view, cx);
        }
    }

    fn show(view: PictureView, cx: &mut App) {
        let id = view.id();
        let Some(addresses) = view.addresses(cx) else { return };
        let store = cx.default_global::<Self>();
        if store.editors.get(&id).is_some_and(|subscriber| subscriber.addresses == addresses) {
            return;
        }
        let mut touches = Vec::new();
        for address in &addresses {
            if let Some(entry) = store.entries.get(address) {
                if let Some(WebPicture::File(path)) = entry {
                    touches.push(path.clone());
                }
            } else if store.allowed(address) && !store.pending.contains(address) {
                store.pending.push_back(address.clone());
            }
        }
        store.editors.insert(
            id,
            Subscriber {
                view: view.clone(),
                addresses,
                #[cfg(test)]
                delivered: Vec::new(),
            },
        );
        if !touches.is_empty() {
            cx.background_spawn(async move {
                for path in touches {
                    touch(&path);
                }
            })
            .detach();
        }
        Self::apply(&view, cx);
        Self::pump(cx);
    }

    fn hide(id: EntityId, cx: &mut App) {
        if let Some(subscriber) = cx.default_global::<Self>().editors.remove(&id) {
            subscriber.view.set(Vec::new(), cx);
        }
    }

    fn pump(cx: &mut App) {
        let store = cx.default_global::<Self>();
        let mut jobs = Vec::new();
        store.editors.retain(|_, subscriber| subscriber.view.is_alive());
        while store.in_flight < MAX_IN_FLIGHT {
            let Some(address) = store.pending.pop_front() else { break };
            if !store.editors.values().any(|subscriber| subscriber.addresses.contains(&address)) {
                continue;
            }
            store.entries.insert(address.clone(), None);
            store.in_flight += 1;
            jobs.push((address, store.limits.clone()));
        }
        for (address, limits) in jobs {
            let (send, receive) = async_channel::bounded(1);
            let request = address.clone();
            // Tokio's I/O and disk cache never run on GPUI's foreground executor.
            let _ = std::thread::Builder::new().name("olivin-web-picture".into()).spawn(move || {
                let _ = send.send_blocking(limits.load(&request));
            });
            cx.spawn(async move |cx| {
                let answer = receive
                    .recv()
                    .await
                    .unwrap_or_else(|_| WebPicture::Failed("Cannot start the picture download".into()));
                let _ = cx.update(|cx| Self::finish(address, answer, cx));
            })
            .detach();
        }
    }

    fn finish(address: String, answer: WebPicture, cx: &mut App) {
        let store = cx.default_global::<Self>();
        store.in_flight -= 1;
        store.listed = None;
        store.entries.insert(address.clone(), Some(answer));
        let editors: Vec<_> = store
            .editors
            .values()
            .filter(|subscriber| subscriber.addresses.contains(&address))
            .map(|subscriber| subscriber.view.clone())
            .collect();
        for editor in editors {
            Self::apply(&editor, cx);
        }
        Self::pump(cx);
    }

    fn apply(view: &PictureView, cx: &mut App) {
        let Some(addresses) = view.addresses(cx) else { return };
        let store = cx.default_global::<Self>();
        let answers: Vec<_> = addresses
            .into_iter()
            .filter_map(|address| {
                let answer = store.entries.get(&address)?.as_ref()?.clone();
                Some((address, answer))
            })
            .collect();
        #[cfg(test)]
        if let Some(subscriber) = store.editors.get_mut(&view.id()) {
            subscriber.delivered.clone_from(&answers);
        }
        view.set(answers, cx);
    }
}

impl Workspace {
    pub(super) fn set_web_pictures_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.web_pictures.enabled = enabled;
        if let Some((_, settings)) = &mut self.settings {
            settings.load_web_pictures = enabled;
        }
        self.sync_web_pictures(cx);
    }

    pub(super) fn web_pictures_enabled(&self) -> bool {
        self.web_pictures.enabled
    }

    pub(super) fn refresh_web_pictures(&self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        if self.web_pictures.editors.contains(&editor.entity_id()) {
            Store::show(PictureView::Editor(editor.downgrade()), cx);
        }
    }

    /// "Load this picture", or with `always_host` "Always from <host>": the picture loads, and with the host every
    /// picture of its host from now on.
    pub(super) fn load_web_picture(&mut self, address: &str, always_host: bool, cx: &mut Context<Self>) {
        let host = Url::parse(address)
            .ok()
            .and_then(|url| url.host_str().map(|host| host.trim_matches(['[', ']']).to_owned()));
        match host {
            Some(host) if always_host => {
                if let Some((_, settings)) = &mut self.settings
                    && !settings.web_picture_hosts.contains(&host)
                {
                    settings.web_picture_hosts.push(host);
                    self.save_settings(cx);
                }
            }
            _ => {
                cx.default_global::<Store>().once.insert(address.to_owned());
            }
        }
        // The views ask again: what is allowed now loads.
        for subscriber in cx.default_global::<Store>().editors.values_mut() {
            subscriber.addresses.clear();
        }
        self.sync_web_pictures(cx);
    }

    #[cfg(test)]
    pub(super) fn web_pictures_shown_in(&self, view: gpui::EntityId) -> bool {
        self.web_pictures.editors.contains(&view)
    }

    pub(super) fn sync_web_pictures(&mut self, cx: &mut Context<Self>) {
        let hosts: HashSet<String> = self
            .settings
            .as_ref()
            .map(|(_, settings)| settings.web_picture_hosts.iter().cloned().collect())
            .unwrap_or_default();
        let enabled = self.web_pictures.enabled;
        let store = cx.default_global::<Store>();
        store.enabled = enabled;
        store.hosts = hosts;
        let any = enabled || !store.hosts.is_empty() || !store.once.is_empty();
        if !any && self.web_pictures.editors.is_empty() {
            return;
        }
        let mut visible = Vec::new();
        if any {
            if let Some(slides) = &self.slides {
                visible.push(PictureView::Editor(slides.editor.downgrade()));
            } else {
                let mut local_indexes = Vec::new();
                for tab in &self.tabs {
                    let local =
                        if let Some((_, local)) = local_indexes.iter_mut().find(|(group, _)| *group == tab.group) {
                            *local += 1;
                            *local
                        } else {
                            local_indexes.push((tab.group, 0));
                            0
                        };
                    if self.groups.active(tab.group) == Some(local) {
                        // The bases in the text of a note, and in the cards of a board.
                        visible.extend(
                            tab.note_bases
                                .iter()
                                .filter(|host| host.base.current().is_some())
                                .map(|host| PictureView::Base(host.base.view.downgrade())),
                        );
                        match &tab.kind {
                            TabKind::Note(view) => {
                                let mut notes = vec![view.clone()];
                                while let Some(note) = notes.pop() {
                                    visible.push(PictureView::Editor(note.downgrade()));
                                    notes.extend(note.read(cx).embedded_notes().into_iter().map(|(_, child)| child));
                                }
                            }
                            TabKind::Base(base) if base.current().is_some() => {
                                visible.push(PictureView::Base(base.view.downgrade()))
                            }
                            TabKind::Canvas(board) => {
                                visible.push(PictureView::Board(board.downgrade()));
                                visible.extend(
                                    board
                                        .read(cx)
                                        .card_editors()
                                        .into_iter()
                                        .map(|(_, editor)| PictureView::Editor(editor.downgrade())),
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        for tab in &self.tabs {
            if let TabKind::Canvas(board) = &tab.kind {
                board.update(cx, |board, cx| board.set_web_pictures_on(enabled, cx));
            }
        }
        let shown = visible.iter().map(PictureView::id).collect();
        for id in self.web_pictures.editors.difference(&shown) {
            Store::hide(*id, cx);
        }
        self.web_pictures.editors = shown;
        for editor in visible {
            Store::show(editor, cx);
        }
    }
}
