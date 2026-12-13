//! The text of PDF, Word, Excel files and pictures of a vault, read in the background and cached for the
//! search (`docs/contracts.md`, "Stage 11, fourth set", part B).

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use olivin_core::VaultPath;
use olivin_extract::{ExtractError, Kind, Ocr, extract, kind_of};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExtractKinds {
    pub pdf: bool,
    pub office: bool,
    pub images: bool,
}

pub(crate) struct TextCache {
    folder: PathBuf,
    #[cfg(test)]
    reads: std::sync::atomic::AtomicUsize,
}

impl TextCache {
    pub(crate) fn new(vault_root: &Path) -> Self {
        Self {
            folder: vault_root.join(".olivin").join("cache").join("text"),
            #[cfg(test)]
            reads: Default::default(),
        }
    }

    /// Blocking; call from a background task.
    pub(crate) fn read_all(
        &self,
        files: &[(VaultPath, PathBuf)],
        kinds: ExtractKinds,
        ocr: Option<&Ocr>,
        cancel: &AtomicBool,
    ) -> Vec<(VaultPath, String)> {
        if files.is_empty() || kinds == ExtractKinds::default() || cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let mut results = [const { Vec::new() }; 4];
        let chunks = files.chunks(files.len().div_ceil(results.len()));
        std::thread::scope(|scope| {
            for (chunk, output) in chunks.zip(&mut results) {
                scope.spawn(move || {
                    for (path, file) in chunk {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let kind = match kind_of(file) {
                            Some(Kind::Pdf) if kinds.pdf => Kind::Pdf,
                            Some(kind @ (Kind::Docx | Kind::Xlsx)) if kinds.office => kind,
                            Some(Kind::Image) if kinds.images => Kind::Image,
                            _ => continue,
                        };
                        match self.read(path, file, kind, ocr) {
                            Ok(text) => output.push((path.clone(), text)),
                            Err(error) => log::warn!("Cannot index {path}: {error}"),
                        }
                    }
                });
            }
        });
        results.into_iter().flatten().collect()
    }

    fn read(&self, path: &VaultPath, file: &Path, kind: Kind, ocr: Option<&Ocr>) -> Result<String, ExtractError> {
        let metadata = fs::metadata(file)?;
        let size = metadata.len();
        let modified = metadata.modified()?;
        let cache = self.cache_file(path);
        if let Ok(bytes) = fs::read(&cache)
            && let Ok((saved_path, saved_size, saved_time, text)) =
                serde_json::from_slice::<(VaultPath, u64, SystemTime, String)>(&bytes)
            && saved_path == *path
            && saved_size == size
            && saved_time == modified
        {
            return Ok(text);
        }

        #[cfg(test)]
        self.reads.fetch_add(1, Ordering::Relaxed);
        let text = extract(file, kind, ocr)?;
        if let Err(error) = self.save(&cache, path, size, modified, &text) {
            log::warn!("Cannot cache text of {path}: {error}");
        }
        Ok(text)
    }

    fn save(&self, cache: &Path, path: &VaultPath, size: u64, modified: SystemTime, text: &str) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let mut temporary = tempfile::NamedTempFile::new_in(&self.folder)?;
        serde_json::to_writer(&mut temporary, &(path, size, modified, text))?;
        temporary.persist(cache)?;
        Ok(())
    }

    fn cache_file(&self, path: &VaultPath) -> PathBuf {
        let mut name = String::with_capacity(64);
        for byte in Sha256::digest(path.as_str().as_bytes()) {
            let _ = write!(&mut name, "{byte:02x}");
        }
        self.folder.join(name)
    }

    pub(crate) fn forget(&self, path: &VaultPath) {
        if let Err(error) = fs::remove_file(self.cache_file(path))
            && error.kind() != io::ErrorKind::NotFound
        {
            log::warn!("Cannot remove cached text of {path}: {error}");
        }
    }
}

// Removed in part C when the workspace calls this API.
const _: () = {
    let _: fn(&Path) -> TextCache = TextCache::new;
    let _: fn(&TextCache, &VaultPath) = TextCache::forget;
    let _ = TextCache::read_all;
};

#[cfg(test)]
#[path = "extract_index_tests.rs"]
mod tests;
