//! CSS snippets: the `.css` files in the snippets folder beside the settings
//! file and in the vault's `.obsidian/snippets`, which of them are on, and what
//! Olivine reads of them. `docs/contracts.md`, "Themes: code, Markdown, hues,
//! cards, live reload, preview, CSS snippets".

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui::{App, BorrowAppContext as _, Global};
use olivin_ui::css::parse::parse;
use olivin_ui::css::{Note, Sheet};
use olivin_ui::{FolderWatch, Theme, watch_folder};

/// One snippet file: its name, whether the note is drawn with it, and the file
/// read once.
#[derive(Clone, Debug)]
pub struct Snippet {
    /// The name of the file, `.css` included: what its row and its switch say.
    pub file: String,
    /// Whether Olivine draws the note with it. A new snippet starts off, as in
    /// Obsidian, and the switch turns it on.
    pub on: bool,
    /// The file, read: its rules and the ones that had no shape.
    pub sheet: Sheet,
}

impl Snippet {
    /// What the file says about a note, under the theme on screen.
    pub fn note(&self, theme: &Theme) -> Note {
        Note::read(&self.sheet, theme, false)
    }

    /// What the row says: how many of its rules apply, then the ones Olivine
    /// does not read, each with its line.
    pub fn said(&self, theme: &Theme) -> String {
        let note = self.note(theme);
        let applied = note.applied();
        let mut said = match applied {
            1 => "1 rule applies".to_owned(),
            count => format!("{count} rules apply"),
        };
        let mut unread: Vec<String> =
            self.sheet.faults.iter().map(|fault| format!("line {}: {}", fault.line, fault.text)).collect();
        unread.extend(note.unmatched().iter().map(ToString::to_string));
        if !unread.is_empty() {
            said.push_str(&format!(" · {} not read: {}", unread.len(), unread.join(", ")));
        }
        said
    }
}

/// The snippets Olivine knows, where they are and which of them are on.
pub struct Snippets {
    /// The snippets folder beside the settings file.
    folder: PathBuf,
    /// The vault, when one is open: its `.obsidian/snippets` is read too.
    vault: Option<PathBuf>,
    /// Where the switches are kept: `switches.json` in `folder`.
    file: PathBuf,
    switches: BTreeMap<String, bool>,
    list: Vec<Snippet>,
    /// The folders a watch is running on, so that none is started twice.
    watched: Vec<PathBuf>,
    _watches: Vec<FolderWatch>,
}

impl Global for Snippets {}

/// The snippets folder beside the settings file: `<config>/olivin/snippets`.
pub fn folder() -> PathBuf {
    crate::settings::path().parent().map_or_else(|| PathBuf::from("snippets"), |dir| dir.join("snippets"))
}

/// The file the switches are kept in, in `folder`.
pub fn switches_file(folder: &Path) -> PathBuf {
    folder.join("switches.json")
}

impl Snippets {
    /// Reads the snippets of `folder` and of the vault's `.obsidian/snippets`,
    /// with the switches kept in `folder`.
    pub fn load(folder: &Path, vault: Option<&Path>) -> Self {
        let file = switches_file(folder);
        let switches: BTreeMap<String, bool> =
            std::fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        let mut snippets = Self {
            folder: folder.to_path_buf(),
            vault: vault.map(Path::to_path_buf),
            file,
            switches,
            list: Vec::new(),
            watched: Vec::new(),
            _watches: Vec::new(),
        };
        snippets.read();
        snippets
    }

    /// The folders a snippet is read from: the one beside the settings first,
    /// then the vault's.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut folders = vec![self.folder.clone()];
        if let Some(vault) = &self.vault {
            folders.push(vault.join(".obsidian").join("snippets"));
        }
        folders
    }

    /// The snippets, in the order of their folders and then of their names.
    pub fn list(&self) -> &[Snippet] {
        &self.list
    }

    /// The rules of every snippet that is on, in one note: what Olivine draws
    /// a note with.
    pub fn note(&self, theme: &Theme) -> Option<Note> {
        let mut note: Option<Note> = None;
        for snippet in self.list.iter().filter(|snippet| snippet.on) {
            let read = snippet.note(theme);
            match note.as_mut() {
                Some(merged) => merged.merge(&read),
                None => note = Some(read),
            }
        }
        note
    }

    /// Reads both folders again, keeping the switches.
    fn read(&mut self) {
        let mut list = Vec::new();
        for folder in self.folders() {
            let Ok(entries) = std::fs::read_dir(&folder) else { continue };
            let mut files: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("css")))
                .collect();
            files.sort();
            for path in files {
                let Some(file) = path.file_name().and_then(|name| name.to_str()).map(str::to_owned) else {
                    continue;
                };
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                let on = self.switches.get(&file).copied().unwrap_or(false);
                list.push(Snippet { file, on, sheet: parse(&text) });
            }
        }
        self.list = list;
    }
}

/// Reads the snippets once, and starts watching their folders.
pub fn ensure(cx: &mut App) {
    if cx.has_global::<Snippets>() {
        return;
    }
    cx.set_global(Snippets::load(&folder(), None));
    watch_all(cx);
    push(cx);
}

/// Reads both folders again, as a save in them or the Reload button asks.
pub fn reload(cx: &mut App) {
    if !cx.has_global::<Snippets>() {
        ensure(cx);
        return;
    }
    let (folder, vault) = {
        let snippets = cx.global::<Snippets>();
        (snippets.folder.clone(), snippets.vault.clone())
    };
    let mut read = Snippets::load(&folder, vault.as_deref());
    cx.update_global::<Snippets, _>(|snippets, _| {
        // The watches go on: they are on the folders, not on the files.
        read.watched = std::mem::take(&mut snippets.watched);
        read._watches = std::mem::take(&mut snippets._watches);
        *snippets = read;
    });
    watch_all(cx);
    push(cx);
}

/// Remembers the vault that is open, whose `.obsidian/snippets` holds snippets
/// too, and reads it.
pub fn remember_vault(cx: &mut App, root: PathBuf) {
    ensure(cx);
    if cx.global::<Snippets>().vault.as_ref() == Some(&root) {
        return;
    }
    cx.update_global::<Snippets, _>(|snippets, _| snippets.vault = Some(root));
    reload(cx);
}

/// Turns the snippet of `file` on or off, and keeps the switch.
pub fn set_on(cx: &mut App, file: &str, on: bool) {
    ensure(cx);
    let (path, mut switches) = {
        let snippets = cx.global::<Snippets>();
        (snippets.file.clone(), snippets.switches.clone())
    };
    switches.insert(file.to_owned(), on);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&switches) {
        let _ = std::fs::write(&path, text);
    }
    cx.update_global::<Snippets, _>(|snippets, _| {
        snippets.switches = switches;
        for snippet in snippets.list.iter_mut().filter(|snippet| snippet.file == file) {
            snippet.on = on;
        }
    });
    push(cx);
}

/// The note of a vault drawn with the snippets that are on, under the theme on
/// screen: what the editor asks for.
pub fn note(cx: &App) -> Option<Note> {
    cx.try_global::<Snippets>()?.note(olivin_ui::theme(cx))
}

/// Hands the snippets that are on to the editor: every note of the window draws
/// its next frame with them.
pub fn push(cx: &mut App) {
    let note = note(cx);
    olivin_editor::snippet::set_look(cx, note);
}

/// Shows the snippets folder in the file manager of the system.
pub fn open_folder(cx: &mut App) {
    ensure(cx);
    let folder = cx.global::<Snippets>().folder.clone();
    let _ = std::fs::create_dir_all(&folder);
    cx.reveal_path(&folder);
}

/// Starts a watch on every folder no watch runs on yet.
fn watch_all(cx: &mut App) {
    let Some(missing) = cx.try_global::<Snippets>().map(|snippets| {
        snippets.folders().into_iter().filter(|folder| !snippets.watched.contains(folder)).collect::<Vec<_>>()
    }) else {
        return;
    };
    // Drop watches for vaults that are no longer open before starting new ones.
    cx.update_global::<Snippets, _>(|snippets, _| {
        let current = snippets.folders();
        let watched = std::mem::take(&mut snippets.watched);
        let watches = std::mem::take(&mut snippets._watches);
        for (folder, watch) in watched.into_iter().zip(watches) {
            if current.contains(&folder) {
                snippets.watched.push(folder);
                snippets._watches.push(watch);
            }
        }
    });
    let mut started = Vec::new();
    for folder in missing {
        if let Some(watch) = watch_folder(&folder, cx, reload) {
            started.push((folder, watch));
        }
    }
    if started.is_empty() {
        return;
    }
    cx.update_global::<Snippets, _>(|snippets, _| {
        for (folder, watch) in started {
            snippets.watched.push(folder);
            snippets._watches.push(watch);
        }
    });
}

#[cfg(test)]
#[path = "snippets_tests.rs"]
mod tests;
