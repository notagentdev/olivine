//! Notes made from a web page: the article, or the words a person selected, saved into the vault.
//! Contract: `docs/contracts.md`, "Stage 26: the web viewer", saving.

use std::fs;
use std::time::Duration;

use olivin_core::VaultPath;
use olivin_vault::Vault;
use reqwest::{Client, StatusCode, Url, header::CONTENT_TYPE, header::LOCATION, redirect::Policy};

/// The characters a note name cannot hold: a note name is also a link target.
const REFUSED: [char; 13] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|', '#', '^', '[', ']'];
/// The longest name a file of a page takes, in bytes: what the file systems of every system hold.
const LONGEST: usize = 255;
/// The name of a note whose page has no title and no host.
const FALLBACK: &str = "Web page";
/// The name of a picture whose address ends in nothing usable.
const PICTURE: &str = "Picture";
const MAX_REDIRECTS: usize = 5;
const TIMEOUT: Duration = Duration::from_secs(20);

/// The name of the note a page's `title` makes, or its host when the title is empty: a name that is free of the
/// characters a link cannot hold, one line, at most [`LONGEST`] bytes.
pub(crate) fn note_name(title: &str, address: &str) -> String {
    let named = clean(title);
    if !named.is_empty() {
        return named;
    }
    let host = Url::parse(address).ok().and_then(|url| url.host_str().map(str::to_owned));
    let named = host.map(|host| clean(&host)).unwrap_or_default();
    if named.is_empty() { FALLBACK.to_owned() } else { named }
}

/// The folder of the setting, made when the vault has no such folder yet; nothing means the vault's root.
pub(crate) fn folder(vault: &Vault, setting: &str) -> Option<VaultPath> {
    let setting = setting.trim();
    if setting.is_empty() {
        return None;
    }
    let path = VaultPath::new(setting)?;
    let place = path.to_fs(vault.root());
    if place.is_dir() || fs::create_dir_all(&place).is_ok() { Some(path) } else { None }
}

/// The path a new note named `name` takes in `folder`: the first free name, `name`, `name 1`, …, so that no note is
/// overwritten and the note is written once, with all of its text.
pub(crate) fn free_path(vault: &Vault, folder: Option<&VaultPath>, name: &str) -> Option<VaultPath> {
    for suffix in 0.. {
        let file = if suffix == 0 { format!("{name}.md") } else { format!("{name} {suffix}.md") };
        let path = match folder {
            Some(folder) => folder.join(&file),
            None => VaultPath::new(&file),
        }?;
        if !path.to_fs(vault.root()).try_exists().unwrap_or(true) {
            return Some(path);
        }
    }
    None
}

/// The file name a page's picture takes in the vault: the last part of its address, cleaned, with the extension of
/// what arrived.
pub(crate) fn picture_name(source: &str, bytes: &[u8]) -> String {
    let stem = Url::parse(source)
        .ok()
        .and_then(|url| url.path_segments().and_then(|segments| segments.last()).map(str::to_owned))
        .map(|last| {
            let last = percent_encoding::percent_decode_str(&last).decode_utf8_lossy().into_owned();
            let stem = last.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(&last);
            clean(stem)
        })
        .unwrap_or_default();
    let stem = if stem.is_empty() { PICTURE.to_owned() } else { stem };
    let extension = extension(bytes);
    let stem = cut(&stem, LONGEST - extension.len() - 1);
    format!("{stem}.{extension}")
}

/// `text` cut to `longest` bytes, at a boundary of a character.
fn cut(text: &str, longest: usize) -> &str {
    if text.len() <= longest {
        return text;
    }
    let mut end = longest;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or_default()
}

/// The extension of the picture in `bytes`: what the bytes say, never what the address says.
fn extension(bytes: &[u8]) -> &'static str {
    if looks_like_svg(bytes) {
        return "svg";
    }
    match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => "png",
        Ok(image::ImageFormat::Jpeg) => "jpg",
        Ok(image::ImageFormat::Gif) => "gif",
        Ok(image::ImageFormat::WebP) => "webp",
        Ok(image::ImageFormat::Bmp) => "bmp",
        Ok(image::ImageFormat::Tiff) => "tiff",
        _ => "png",
    }
}

/// The bytes of the picture at `address`.
pub(crate) fn fetch(address: &str) -> Result<Vec<u8>, String> {
    let url = Url::parse(address).map_err(|_| "The picture address is not valid".to_owned())?;
    check(&url)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start the picture download".to_owned())?;
    runtime.block_on(download(url))
}

async fn download(mut url: Url) -> Result<Vec<u8>, String> {
    let client = Client::builder()
        .no_proxy()
        .referer(false)
        .redirect_policy(Policy::none())
        .timeout(TIMEOUT)
        .user_agent("Olivine")
        .build()
        .map_err(|_| "Cannot start the picture download".to_owned())?;
    for hop in 0..=MAX_REDIRECTS {
        let mut response =
            client.get(url.clone()).send().await.map_err(|_| "Cannot reach the picture server".to_owned())?;
        if matches!(
            response.status(),
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        ) {
            if hop == MAX_REDIRECTS {
                return Err("Too many picture redirects".to_owned());
            }
            let target = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| "Invalid picture redirect".to_owned())?;
            url = url.join(target).map_err(|_| "Invalid picture redirect".to_owned())?;
            check(&url)?;
            continue;
        }
        if !response.status().is_success() {
            return Err(format!("The picture server answered {}", response.status().as_u16()));
        }
        let picture = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_none_or(|kind| kind.trim().to_lowercase().starts_with("image/"));
        if !picture {
            return Err("The server sent no picture".to_owned());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "The picture download was interrupted".to_owned())? {
            bytes.extend_from_slice(&chunk);
        }
        if !is_picture(&bytes) {
            return Err("The server sent no picture".to_owned());
        }
        return Ok(bytes);
    }
    Err("Too many picture redirects".to_owned())
}

/// Whether the bytes are a picture the vault can show: a format of `image`, or the SVG the web is full of.
fn is_picture(bytes: &[u8]) -> bool {
    image::guess_format(bytes).is_ok() || looks_like_svg(bytes)
}

/// An SVG is text, and `image` reads no text: it says `svg` in its first element, under the XML declaration.
fn looks_like_svg(bytes: &[u8]) -> bool {
    String::from_utf8_lossy(bytes.get(..4096).unwrap_or(bytes)).contains("<svg")
}

/// Refuses a picture address the vault must not reach: anything but HTTP and HTTPS, credentials, and the machine
/// itself.
fn check(url: &Url) -> Result<(), String> {
    use std::net::IpAddr;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only HTTP and HTTPS pictures are supported".to_owned());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Picture addresses cannot contain credentials".to_owned());
    }
    let host = url.host_str().ok_or_else(|| "The picture address has no host".to_owned())?;
    let ip = host.trim_matches(['[', ']']).parse::<IpAddr>().ok().map(|ip| ip.to_canonical());
    // shortcut: the check only sees the host text, resolve and pin DNS answers if that boundary changes.
    let name = host.trim_end_matches('.');
    let local = match ip {
        Some(IpAddr::V4(ip)) => {
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || matches!(ip.octets(), [100, 64..=127, ..])
        }
        Some(IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local() || ip.is_unspecified()
        }
        None => false,
    };
    if local || name == "localhost" || name.ends_with(".localhost") {
        return Err("Local and private picture hosts are not allowed".to_owned());
    }
    Ok(())
}

/// A page's title as a note name: whitespace runs become one space, a character a name cannot hold becomes a space,
/// and the ends lose their dots and dashes.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(LONGEST));
    let mut space = false;
    for character in text.chars() {
        if character.is_whitespace() || character.is_control() || REFUSED.contains(&character) {
            space = true;
            continue;
        }
        let spacing = usize::from(space && !out.is_empty());
        if out.len() + spacing + character.len_utf8() > LONGEST {
            break;
        }
        if spacing == 1 {
            out.push(' ');
        }
        space = false;
        out.push(character);
    }
    out.trim_matches([' ', '.', '-']).to_owned()
}

#[cfg(test)]
#[path = "web_save_tests.rs"]
mod tests;
