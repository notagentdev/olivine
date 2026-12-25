//! Pictures that a program gives: base64 text in, `Event::Picture` out; the session turns the bytes into files.

use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{Event, Picture};

/// The most a picture has, in bytes.
pub(crate) const MAX_BYTES: usize = 10 * 1024 * 1024;
/// The most pictures one step has.
pub(crate) const MAX_PER_STEP: usize = 10;

/// The kind of a picture by its first bytes, as file extension and type; `None`: no picture of PNG, JPEG, GIF, WebP.
pub(crate) fn kind(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "image/png"))
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some(("jpg", "image/jpeg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("gif", "image/gif"))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

/// `Event::Picture` of a step for each base64 text (or `data:` address) that is a picture; at most 10, and a text
/// that is none, is wrong or is over 10 MB is left out.
pub(crate) fn events<'a>(id: &str, datas: impl IntoIterator<Item = &'a str>) -> Vec<Event> {
    let found = datas.into_iter().filter_map(|data| {
        let data = data.split_once(";base64,").map_or(data, |(_, data)| data).trim();
        if data.len() > MAX_BYTES / 3 * 4 + 4 {
            return None;
        }
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
        let (_, mime) = kind(&bytes).filter(|_| bytes.len() <= MAX_BYTES)?;
        Some(Picture::Bytes { mime: mime.to_owned(), bytes })
    });
    found.take(MAX_PER_STEP).map(|picture| Event::Picture { id: id.to_owned(), picture }).collect()
}

/// The `data` of the blocks of the type `image` in `content`, the form of MCP and of notagent-lite.
pub(crate) fn blocks(content: Option<&Value>) -> impl Iterator<Item = &str> {
    let items = content.and_then(Value::as_array).into_iter().flatten();
    items
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("image"))
        .filter_map(|item| item.get("data")?.as_str())
}

/// `Event::Picture` of a step for each file.
pub(crate) fn files(id: &str, paths: impl IntoIterator<Item = PathBuf>) -> Vec<Event> {
    let found = paths.into_iter().map(Picture::File).take(MAX_PER_STEP);
    found.map(|picture| Event::Picture { id: id.to_owned(), picture }).collect()
}

/// Where the session puts pictures: its folder, for a relative path, and the folder of the app.
#[derive(Clone)]
pub(crate) struct Home {
    pub folder: PathBuf,
    pub data: PathBuf,
}

impl Home {
    /// The event with a file instead of bytes; `None`: the picture cannot be kept or read, it is left out.
    pub(crate) fn keep(&self, event: Event) -> Option<Event> {
        let Event::Picture { id, picture } = event else { return Some(event) };
        let file = match picture {
            Picture::Bytes { bytes, .. } => self.write(&bytes)?,
            Picture::File(path) => self.checked(&path)?,
        };
        Some(Event::Picture { id, picture: Picture::File(file) })
    }

    /// Below `data/pictures`, named by the hash of the bytes; a file that is there is not written again.
    fn write(&self, bytes: &[u8]) -> Option<PathBuf> {
        let (extension, _) = kind(bytes).filter(|_| bytes.len() <= MAX_BYTES)?;
        let mut name = String::with_capacity(70);
        for byte in Sha256::digest(bytes) {
            let _ = write!(&mut name, "{byte:02x}");
        }
        let dir = self.data.join("pictures");
        let path = dir.join(name).with_extension(extension);
        if path.is_file() {
            return Some(path);
        }
        std::fs::create_dir_all(&dir).ok()?;
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, bytes).ok()?;
        std::fs::rename(&temporary, &path).ok()?;
        Some(path)
    }

    /// A file that is a picture of 10 MB at most.
    fn checked(&self, path: &Path) -> Option<PathBuf> {
        let path = self.folder.join(path);
        let file = std::fs::File::open(&path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
            return None;
        }
        let mut start = Vec::new();
        file.take(12).read_to_end(&mut start).ok()?;
        kind(&start)?;
        Some(path)
    }
}

/// A picture for tests: a PNG signature and a few bytes.
#[cfg(test)]
pub(crate) const TEST_PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

#[cfg(test)]
mod tests {
    use super::TEST_PNG as PNG;
    use super::*;

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn kinds_come_from_the_first_bytes() {
        assert_eq!(kind(PNG), Some(("png", "image/png")));
        assert_eq!(kind(b"\xff\xd8\xff\xe0x"), Some(("jpg", "image/jpeg")));
        assert_eq!(kind(b"GIF89a.."), Some(("gif", "image/gif")));
        assert_eq!(kind(b"RIFF\0\0\0\0WEBPVP8 "), Some(("webp", "image/webp")));
        assert_eq!(kind(b"RIFF\0\0\0\0WAVEfmt "), None);
        assert_eq!(kind(b"<svg></svg>"), None);
        assert_eq!(kind(b""), None);
    }

    #[test]
    fn what_is_no_picture_is_left_out() {
        let good = b64(PNG);
        let text = b64(b"hello");
        let events = events("s", [good.as_str(), "not base64!!", text.as_str(), ""]);
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], Event::Picture { id, picture: Picture::Bytes { mime, .. } } if id == "s" && mime == "image/png")
        );
    }

    #[test]
    fn a_data_address_is_read() {
        let address = format!("data:image/png;base64,{}", b64(PNG));
        assert_eq!(events("s", [address.as_str()]).len(), 1);
    }

    #[test]
    fn ten_pictures_at_most_and_none_over_10_mb() {
        let one = b64(PNG);
        assert_eq!(events("s", std::iter::repeat_n(one.as_str(), 11)).len(), MAX_PER_STEP);
        let mut big = PNG.to_vec();
        big.resize(MAX_BYTES + 1, 0);
        let big = b64(&big);
        assert!(events("s", [big.as_str()]).is_empty());
        let mut limit = PNG.to_vec();
        limit.resize(MAX_BYTES, 0);
        assert_eq!(events("s", [b64(&limit).as_str()]).len(), 1);
    }

    #[test]
    fn the_session_writes_a_file_once_by_its_hash() {
        let dir = tempfile::tempdir().expect("dir");
        let home = Home { folder: dir.path().join("vault"), data: dir.path().join("data") };
        let event = Event::Picture {
            id: "s".into(),
            picture: Picture::Bytes { mime: "image/png".into(), bytes: PNG.to_vec() },
        };
        let Some(Event::Picture { picture: Picture::File(first), .. }) = home.keep(event.clone()) else {
            panic!("file")
        };
        assert!(first.starts_with(dir.path().join("data").join("pictures")));
        assert_eq!(first.extension().and_then(|e| e.to_str()), Some("png"));
        assert_eq!(first.file_stem().map(|s| s.len()), Some(64));
        assert_eq!(std::fs::read(&first).expect("read"), PNG);
        // A file that is there is not written again: a change to it stays.
        std::fs::write(&first, b"changed").expect("change");
        let Some(Event::Picture { picture: Picture::File(second), .. }) = home.keep(event) else { panic!("file") };
        assert_eq!(first, second);
        assert_eq!(std::fs::read(&second).expect("read"), b"changed");
        assert_eq!(std::fs::read_dir(first.parent().expect("dir")).expect("list").count(), 1);
    }

    #[test]
    fn a_file_counts_from_the_folder_and_must_be_a_picture() {
        let dir = tempfile::tempdir().expect("dir");
        std::fs::write(dir.path().join("a.png"), PNG).expect("png");
        std::fs::write(dir.path().join("b.png"), b"text").expect("text");
        let home = Home { folder: dir.path().to_owned(), data: dir.path().join("data") };
        let file = |name: &str| Event::Picture { id: "s".into(), picture: Picture::File(name.into()) };
        assert_eq!(home.keep(file("a.png")), Some(file(&dir.path().join("a.png").to_string_lossy())));
        assert_eq!(home.keep(file("b.png")), None);
        assert_eq!(home.keep(file("missing.png")), None);
        assert_eq!(home.keep(Event::Text("x".into())), Some(Event::Text("x".into())));
    }
}
