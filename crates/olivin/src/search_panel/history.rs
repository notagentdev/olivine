//! The searches of a vault, kept between launches in the folder of the app and never in the vault: a JSON array of
//! the queries, newest first. The search panel owns the list; this file only reads, changes and writes it.

use std::path::{Path, PathBuf};

const FILE: &str = "search-history";

/// The searches of one vault, newest first, and where they are kept.
pub(super) struct History {
    entries: Vec<String>,
    /// Where the entries go: `None` when nothing may be written, as in a test that names no file.
    file: Option<PathBuf>,
}

/// The file the searches of the vault at `root` are kept in.
///
/// The vault is named by the same fixed FNV-1a hash of its OS path that the recovery snapshots are named by, so no path
/// of the user's is written, and two vaults never share a list.
pub(super) fn file(root: &Path) -> Option<PathBuf> {
    let app = dirs::data_dir()?.join("olivin");
    Some(app.join(FILE).join(format!("{:032x}.json", id(root))))
}

/// The id of the vault at `root`: FNV-1a over its OS path, the bytes that are no Unicode included.
fn id(root: &Path) -> u128 {
    root.as_os_str().as_encoded_bytes().iter().fold(0x6c62272e07bb014262b821756295c58d_u128, |hash, byte| {
        (hash ^ u128::from(*byte)).wrapping_mul(0x0000000001000000000000000000013b)
    })
}

impl History {
    /// The searches kept in `file`; a file that is missing or cannot be read keeps none.
    pub(super) fn new(file: Option<PathBuf>) -> Self {
        let entries = file.as_deref().and_then(read).unwrap_or_default();
        Self { entries, file }
    }

    /// Where the searches are kept from now on: reading that file replaces the list.
    pub(super) fn set_file(&mut self, file: Option<PathBuf>) {
        if self.file == file {
            return;
        }
        self.entries = file.as_deref().and_then(read).unwrap_or_default();
        self.file = file;
    }

    /// The searches, newest first.
    pub(super) fn entries(&self) -> &[String] {
        &self.entries
    }

    /// Where the searches are kept, for a test that asks.
    #[cfg(test)]
    pub(super) fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Keeps `text` as the newest search, once, without the spaces around it; whether that changed the list.
    ///
    /// A blank text is no search; a search that is already the newest one is left where it is, and nothing is written
    /// twice.
    pub(super) fn record(&mut self, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        if self.entries.first().is_some_and(|newest| newest == text) {
            return false;
        }
        self.entries.retain(|entry| entry != text);
        self.entries.insert(0, text.to_owned());
        self.write();
        true
    }

    /// Forgets the search at `index`; whether there was one.
    pub(super) fn remove(&mut self, index: usize) -> bool {
        if index >= self.entries.len() {
            return false;
        }
        self.entries.remove(index);
        self.write();
        true
    }

    /// Forgets every search; whether there was one.
    pub(super) fn clear(&mut self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        self.entries.clear();
        self.write();
        true
    }

    /// Writes the list to its file, through a temporary file of the same folder, so a crash never leaves half of it.
    /// A list that cannot be written is kept in memory and tried again with the next change.
    fn write(&self) {
        let Some(file) = &self.file else { return };
        let Some(folder) = file.parent() else { return };
        let Ok(mut json) = serde_json::to_vec_pretty(&self.entries) else { return };
        json.push(b'\n');
        if std::fs::create_dir_all(folder).is_err() {
            return;
        }
        use std::io::Write;
        let Ok(mut temporary) = tempfile::NamedTempFile::new_in(folder) else { return };
        if temporary.write_all(&json).is_ok() {
            let _ = temporary.persist(file);
        }
    }
}

/// The entries of the file `file`: only the texts that are a search.
fn read(file: &Path) -> Option<Vec<String>> {
    let bytes = std::fs::read(file).ok()?;
    let entries: Vec<String> = serde_json::from_slice(&bytes).ok()?;
    Some(entries.into_iter().filter(|entry| !entry.trim().is_empty()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> (tempfile::TempDir, History) {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let file = folder.path().join("history.json");
        (folder, History::new(Some(file)))
    }

    #[test]
    fn the_newest_search_comes_first_and_is_never_written_twice() {
        let (folder, mut history) = history();
        assert!(history.entries().is_empty());

        assert!(history.record("  harbor  "), "a padded search is a search");
        assert!(history.record("alpha"));
        assert!(!history.record("alpha"), "the newest search stays where it is");
        assert!(history.record("harbor"), "an older search moves to the front");
        assert_eq!(history.entries().to_vec(), ["harbor", "alpha"]);

        let file = folder.path().join("history.json");
        let written = read(&file).expect("the list is on disk");
        assert_eq!(written, ["harbor", "alpha"]);
        assert!(!file.with_extension("json.tmp").exists(), "no half of a list is left");
    }

    #[test]
    fn a_blank_search_is_no_search() {
        let (_folder, mut history) = history();
        for blank in ["", " ", "\t\n "] {
            assert!(!history.record(blank));
        }
        assert!(history.entries().is_empty());
    }

    #[test]
    fn a_search_is_forgotten_and_the_rest_stays() {
        let (_folder, mut history) = history();
        for query in ["a", "b", "c"] {
            history.record(query);
        }
        assert!(history.remove(1));
        assert_eq!(history.entries().to_vec(), ["c", "a"]);
        assert!(!history.remove(9), "there is nothing at that place");

        assert!(history.clear());
        assert!(history.entries().is_empty());
        assert!(!history.clear(), "an empty list has nothing to clear");
    }

    #[test]
    fn the_list_is_read_back_from_its_file() {
        let (folder, mut history) = history();
        history.record("one");
        history.record("two");
        let file = folder.path().join("history.json");

        let read_back = History::new(Some(file.clone()));
        assert_eq!(read_back.entries().to_vec(), ["two", "one"]);

        let broken = folder.path().join("broken.json");
        std::fs::write(&broken, b"not json").expect("a broken file");
        assert!(History::new(Some(broken)).entries().is_empty(), "a broken file is no list");
    }

    #[test]
    fn another_file_holds_another_list() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let mut history = History::new(Some(folder.path().join("a.json")));
        history.record("mine");

        history.set_file(Some(folder.path().join("b.json")));
        assert!(history.entries().is_empty(), "the list of that file is empty");
        history.record("theirs");
        history.set_file(Some(folder.path().join("a.json")));
        assert_eq!(history.entries().to_vec(), ["mine"], "each file keeps its own list");
    }

    #[test]
    fn a_list_with_no_file_is_kept_in_memory_only() {
        let mut history = History::new(None);
        assert!(history.record("harbor"));
        assert_eq!(history.entries().to_vec(), ["harbor"]);
    }

    #[test]
    fn the_file_of_a_vault_is_named_after_the_vault_and_no_path_is_in_it() {
        let (one, two) = (Path::new("/vaults/one"), Path::new("/vaults/two"));
        assert_eq!(format!("{:032x}", id(one)), "dcd7cfd5e2545076fd7e966e9d5cd760", "the id of the recovery snapshots");
        let kept = file(one).expect("a data folder");
        assert_eq!(kept.file_name().and_then(|name| name.to_str()).map(str::len), Some(37), "32 hex digits and .json");
        assert_eq!(kept.parent().and_then(Path::file_name).and_then(|name| name.to_str()), Some(FILE));
        assert!(!kept.to_string_lossy().contains("one"), "no path of the vault is in the name");
        assert_ne!(kept, file(two).expect("a data folder"), "two vaults never share a list");
        assert_eq!(Some(&kept), file(one).as_ref(), "the same vault keeps the same name across launches");
    }
}
