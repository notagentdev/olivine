use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A path relative to a vault root.
///
/// Always `/`-separated, on every platform. Never empty, never absolute, and
/// without `.` or `..` segments, so it cannot point outside the vault.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VaultPath(String);

/// What a file in a vault is, judged by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    /// Markdown note (`.md`).
    Note,
    /// Whiteboard in JSON Canvas format (`.canvas`).
    Canvas,
    /// Anything else: images, PDFs, folders.
    Other,
}

/// `path` as other programs and people know it: without the `\\?\` that Windows puts before a canonical path, and so
/// before the root of a vault. `cmd` does not start in such a folder, Node cannot load a file from it. A path on a
/// network share keeps its form.
pub fn plain_path(path: &Path) -> PathBuf {
    let plain = path.to_str().and_then(|text| text.strip_prefix(r"\\?\")).filter(|text| !text.starts_with(r"UNC\"));
    plain.map_or_else(|| path.to_path_buf(), PathBuf::from)
}

impl VaultPath {
    /// Normalizes `path`: accepts `/` and `\`, drops empty and `.` segments.
    /// Returns `None` for an empty path or one containing `..`.
    pub fn new(path: &str) -> Option<Self> {
        let mut out = String::with_capacity(path.len());
        for segment in path.split(['/', '\\']) {
            match segment {
                "" | "." => {}
                ".." => return None,
                segment => {
                    if !out.is_empty() {
                        out.push('/');
                    }
                    out.push_str(segment);
                }
            }
        }
        (!out.is_empty()).then_some(Self(out))
    }

    /// The vault path of `absolute`, a file below `root`. `None` if it is not
    /// below `root`, is `root` itself, or is not valid UTF-8.
    pub fn from_fs(root: &Path, absolute: &Path) -> Option<Self> {
        let mut out = String::new();
        for component in absolute.strip_prefix(root).ok()?.components() {
            let Component::Normal(segment) = component else {
                return None;
            };
            if !out.is_empty() {
                out.push('/');
            }
            out.push_str(segment.to_str()?);
        }
        (!out.is_empty()).then_some(Self(out))
    }

    /// The location of this path on disk for a vault at `root`.
    pub fn to_fs(&self, root: &Path) -> PathBuf {
        self.0.split('/').fold(root.to_path_buf(), |path, segment| path.join(segment))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The last segment, e.g. `b.md` for `a/b.md`.
    pub fn file_name(&self) -> &str {
        self.0.rsplit_once('/').map_or(&self.0, |(_, name)| name)
    }

    /// The file name without its extension, e.g. `b` for `a/b.md`.
    pub fn stem(&self) -> &str {
        let name = self.file_name();
        match name.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem,
            _ => name,
        }
    }

    /// The extension without the dot, e.g. `md`. A leading dot is not an
    /// extension: `.gitignore` has none.
    pub fn extension(&self) -> Option<&str> {
        match self.file_name().rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => Some(extension),
            _ => None,
        }
    }

    /// The containing folder, or `None` for a path at the vault root.
    pub fn parent(&self) -> Option<Self> {
        self.0.rsplit_once('/').map(|(parent, _)| Self(parent.to_string()))
    }

    /// This path extended by `relative`, which may itself contain separators.
    pub fn join(&self, relative: &str) -> Option<Self> {
        Self::new(&format!("{}/{relative}", self.0))
    }

    pub fn kind(&self) -> FileKind {
        match self.extension() {
            Some(extension) if extension.eq_ignore_ascii_case("md") => FileKind::Note,
            Some(extension) if extension.eq_ignore_ascii_case("canvas") => FileKind::Canvas,
            _ => FileKind::Other,
        }
    }
}

impl fmt::Display for VaultPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for VaultPath {
    type Error = String;

    fn try_from(path: String) -> Result<Self, Self::Error> {
        Self::new(&path).ok_or_else(|| format!("not a valid vault path: {path:?}"))
    }
}

impl From<VaultPath> for String {
    fn from(path: VaultPath) -> Self {
        path.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_separators_and_rejects_escapes() {
        assert_eq!(VaultPath::new("a\\b//./c.md").unwrap().as_str(), "a/b/c.md");
        assert_eq!(VaultPath::new("/a.md").unwrap().as_str(), "a.md");
        assert!(VaultPath::new("").is_none());
        assert!(VaultPath::new("./").is_none());
        assert!(VaultPath::new("a/../b").is_none());
    }

    #[test]
    fn name_parts() {
        let path = VaultPath::new("notes/Daily.Log.md").unwrap();
        assert_eq!(path.file_name(), "Daily.Log.md");
        assert_eq!(path.stem(), "Daily.Log");
        assert_eq!(path.extension(), Some("md"));
        assert_eq!(path.parent().unwrap().as_str(), "notes");
        assert_eq!(path.kind(), FileKind::Note);

        let hidden = VaultPath::new(".gitignore").unwrap();
        assert_eq!(hidden.stem(), ".gitignore");
        assert_eq!(hidden.extension(), None);
        assert!(hidden.parent().is_none());

        assert_eq!(VaultPath::new("Board.CANVAS").unwrap().kind(), FileKind::Canvas);
        assert_eq!(VaultPath::new("img/a.png").unwrap().kind(), FileKind::Other);
        assert_eq!(path.parent().unwrap().join("x/y.md").unwrap().as_str(), "notes/x/y.md");
    }

    #[test]
    fn fs_round_trip() {
        let root = Path::new("vault-root");
        let path = VaultPath::new("a/b.md").unwrap();
        let on_disk = path.to_fs(root);
        assert!(VaultPath::from_fs(root, &root.join("..").join("outside.md")).is_none());
        assert_eq!(on_disk, root.join("a").join("b.md"));
        assert_eq!(VaultPath::from_fs(root, &on_disk).unwrap(), path);
        assert!(VaultPath::from_fs(root, root).is_none());
        assert!(VaultPath::from_fs(root, Path::new("elsewhere/b.md")).is_none());
    }

    #[test]
    fn a_plain_path_has_no_prefix_of_windows() {
        for (path, plain) in [
            (r"\\?\C:\notes\a.md", r"C:\notes\a.md"),
            (r"C:\notes", r"C:\notes"),
            (r"\\?\UNC\server\share", r"\\?\UNC\server\share"),
            ("/home/notes", "/home/notes"),
        ] {
            assert_eq!(plain_path(Path::new(path)), Path::new(plain));
        }
    }

    #[test]
    fn serde_validates() {
        let path: VaultPath = serde_json::from_str("\"a\\\\b.md\"").unwrap();
        assert_eq!(path.as_str(), "a/b.md");
        assert_eq!(serde_json::to_string(&path).unwrap(), "\"a/b.md\"");
        assert!(serde_json::from_str::<VaultPath>("\"../x\"").is_err());
    }
}
