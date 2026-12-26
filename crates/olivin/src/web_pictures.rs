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
use image::{AnimationDecoder, ImageDecoder, codecs::gif::GifDecoder, codecs::webp::WebPDecoder};
use olivin_base_view::BaseView;
use olivin_editor::{Editor, WebPicture};
use reqwest::{Client, StatusCode, Url, header::LOCATION, redirect::Policy};
use sha2::{Digest, Sha256};

use super::{TabKind, Workspace};

const MAX_IN_FLIGHT: usize = 4;
const MAX_REDIRECTS: usize = 5;
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MIB: usize = 1024 * 1024;
static CACHE_LOCK: Mutex<()> = Mutex::new(());

type LoadResult<T> = Result<T, &'static str>;
const CACHE_ERROR: &str = "Cannot save the picture in the cache";
const NOT_PICTURE: &str = "The response is not a supported picture";
const TOO_BIG: &str = "The picture exceeds the download size limit";
const TOO_BIG_TO_DRAW: &str = "The picture is too large to display";
const MAX_DECODED: u64 = 128 * MIB as u64;

#[derive(Clone)]
pub(crate) struct Limits {
    folder: Option<PathBuf>,
    download: usize,
    cache: u64,
    timeout: Duration,
    #[cfg(test)]
    loopback: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            folder: dirs::cache_dir().map(|dir| dir.join("olivin").join("web-pictures")),
            download: 20 * MIB,
            cache: 200 * MIB as u64,
            timeout: Duration::from_secs(20),
            #[cfg(test)]
            loopback: false,
        }
    }
}

impl Limits {
    #[cfg(test)]
    pub(crate) fn for_test(folder: PathBuf, download: usize, cache: u64, timeout: Duration) -> Self {
        Self { folder: Some(folder), download, cache, timeout, loopback: true }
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
        let bytes = runtime.block_on(async {
            tokio::time::timeout(self.timeout, self.download(url)).await.map_err(|_| "Picture download timed out")?
        })?;
        validate_picture(&bytes)?;
        self.keep(folder, &path, &bytes)?;
        Ok(path)
    }

    async fn download(&self, mut url: Url) -> LoadResult<Vec<u8>> {
        let client = Client::builder()
            .no_proxy()
            .referer(false)
            .redirect_policy(Policy::none())
            .user_agent("Olivine")
            .build()
            .map_err(|_| "Cannot start the picture download")?;
        for hop in 0..=MAX_REDIRECTS {
            let mut response = client.get(url.clone()).send().await.map_err(|_| "Cannot reach the picture server")?;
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
            if response.content_length().is_some_and(|length| length > self.download as u64) {
                return Err(TOO_BIG);
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| "The picture download was interrupted")? {
                if chunk.len() > self.download - bytes.len() {
                    return Err(TOO_BIG);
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
        if size > self.cache {
            return Err(CACHE_ERROR);
        }
        fs::create_dir_all(folder).map_err(|_| CACHE_ERROR)?;
        let mut temporary = tempfile::NamedTempFile::new_in(folder).map_err(|_| CACHE_ERROR)?;
        temporary.write_all(bytes).map_err(|_| CACHE_ERROR)?;
        self.trim(folder, size).map_err(|_| CACHE_ERROR)?;
        temporary.persist(path).map_err(|_| CACHE_ERROR)?;
        Ok(())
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

fn touch(path: &Path) {
    // Windows sets the times only of a file that is open for writing.
    if let Ok(file) = File::options().write(true).open(path) {
        let _ = file.set_times(FileTimes::new().set_accessed(SystemTime::now()));
    }
}

fn validate_picture(bytes: &[u8]) -> LoadResult<()> {
    use image::ImageFormat::{Avif, Bmp, Gif, Jpeg, Png, WebP};
    if let Ok(format) = image::guess_format(bytes) {
        if !matches!(format, Avif | Bmp | Gif | Jpeg | Png | WebP) {
            return Err(NOT_PICTURE);
        }
        if format == Gif {
            return validate_frames(GifDecoder::new(Cursor::new(bytes)).map_err(|_| NOT_PICTURE)?);
        }
        if format == WebP {
            let decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(|_| NOT_PICTURE)?;
            if decoder.has_animation() {
                return validate_frames(decoder);
            }
        }
        let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(decoded_limits());
        reader.decode().map_err(|_| NOT_PICTURE)?;
        return Ok(());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| NOT_PICTURE)?;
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
    let size = tree.size();
    // GPUI rasterizes SVG pictures at twice their intrinsic size.
    let scale = 2.;
    if size.width() * size.height() * scale * scale * 4. > MAX_DECODED as f32
        || size.width() * scale > 8192.
        || size.height() * scale > 8192.
    {
        return Err(TOO_BIG_TO_DRAW);
    }
    Ok(())
}

#[test]
fn svg_limits_apply_to_both_rasterized_dimensions() {
    for (width, height, expected) in
        [(4096, 1, Ok(())), (4097, 1, Err(TOO_BIG_TO_DRAW)), (1, 4097, Err(TOO_BIG_TO_DRAW))]
    {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"/>"#);
        assert_eq!(validate_picture(svg.as_bytes()), expected);
    }
}

#[test]
fn web_pictures_accept_static_webp_but_not_tiff_or_truncated_webp() {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(2, 1).write_to(&mut bytes, image::ImageFormat::WebP).unwrap();
    assert_eq!(validate_picture(bytes.get_ref()), Ok(()));
    assert_eq!(validate_picture(&bytes.get_ref()[..12]), Err(NOT_PICTURE));
    assert_eq!(validate_picture(b"II*\0"), Err(NOT_PICTURE));
}

fn decoded_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(MAX_DECODED);
    limits
}

fn validate_frames<'a>(mut decoder: impl ImageDecoder + AnimationDecoder<'a>) -> LoadResult<()> {
    decoder.set_limits(decoded_limits()).map_err(|_| TOO_BIG_TO_DRAW)?;
    let (width, height) = decoder.dimensions();
    // GPUI retains every frame, so the total decoded size matters, not just the first frame.
    let per_frame = u64::from(width) * u64::from(height) * 4;
    if per_frame > MAX_DECODED {
        return Err(TOO_BIG_TO_DRAW);
    }
    let mut budget = MAX_DECODED;
    for frame in decoder.into_frames() {
        budget = budget.checked_sub(per_frame).ok_or(TOO_BIG_TO_DRAW)?;
        frame.map_err(|_| NOT_PICTURE)?;
    }
    if budget == MAX_DECODED { Err(NOT_PICTURE) } else { Ok(()) }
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
}

impl PictureView {
    fn id(&self) -> EntityId {
        match self {
            Self::Editor(view) => view.entity_id(),
            Self::Base(view) => view.entity_id(),
        }
    }

    fn addresses(&self, cx: &App) -> Option<Vec<String>> {
        match self {
            Self::Editor(view) => Some(view.upgrade()?.read(cx).web_pictures()),
            Self::Base(view) => Some(view.upgrade()?.read(cx).web_pictures()),
        }
    }

    fn is_alive(&self) -> bool {
        match self {
            Self::Editor(view) => view.upgrade().is_some(),
            Self::Base(view) => view.upgrade().is_some(),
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
}

impl Global for Store {}

impl Store {
    #[cfg(test)]
    pub(crate) fn for_test(limits: Limits) -> Self {
        Self { limits, ..Self::default() }
    }

    #[cfg(test)]
    pub(crate) fn delivered(&self, id: EntityId) -> &[(String, WebPicture)] {
        self.editors.get(&id).map_or(&[], |subscriber| &subscriber.delivered)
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
            } else if !store.pending.contains(address) {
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

    pub(super) fn sync_web_pictures(&mut self, cx: &mut Context<Self>) {
        if !self.web_pictures.enabled && self.web_pictures.editors.is_empty() {
            return;
        }
        let mut visible = Vec::new();
        if self.web_pictures.enabled {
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
                        match &tab.kind {
                            TabKind::Note(view) => {
                                visible.push(PictureView::Editor(view.downgrade()));
                                visible.extend(
                                    tab.note_bases
                                        .iter()
                                        .filter(|host| host.base.current().is_some())
                                        .map(|host| PictureView::Base(host.base.view.downgrade())),
                                );
                            }
                            TabKind::Base(base) if base.current().is_some() => {
                                visible.push(PictureView::Base(base.view.downgrade()))
                            }
                            _ => {}
                        }
                    }
                }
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
