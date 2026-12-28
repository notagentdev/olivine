//! Importing notes from files of other programs, with a preview first.
//!
//! Contract: `docs/contracts.md` has no section for this yet; the formats are
//! stated here. Three kinds of file are read:
//!
//! - `.md` and `.markdown`: the text is the note, unchanged.
//! - `.txt` and `.text`: the text is the note, with the links and tags of other
//!   programs written the way a vault writes them.
//! - `.html` and `.htm`: the page goes through the same reader a pasted page
//!   uses ([`htmd`], with the options of `olivin-editor`'s paste), then the same
//!   link and tag conversion.
//!
//! A legacy link is `[label](note.md)`: another program's Markdown link to a
//! file of one of these kinds. It becomes the vault's own `[[note]]`, or
//! `[[note|label]]` when the label is not the name. A legacy tag is
//! `[#tag](#tag)`, which exported pages and notes write for a tag; it becomes
//! `#tag`. Anything else is left as it is, so a link to a web page stays a link.
//!
//! Every imported note is a new file at the root of the vault, named after the
//! file it came from: `name.md`, or `name 1.md`, `name 2.md`, … when the name is
//! taken. A file that is already in the vault is never replaced. Files are read
//! and converted on the background executor, the result is shown for the user to
//! confirm, and only then is anything written.

#[path = "import_notes/dialog.rs"]
mod dialog;
#[cfg(test)]
#[path = "import_notes_dialog_tests.rs"]
mod dialog_tests;
#[cfg(test)]
#[path = "import_notes_tests.rs"]
mod tests;

pub(super) use dialog::ImportDialog;
use dialog::ImportEvent;

use std::fs;
use std::path::{Path, PathBuf};

use gpui::{AppContext, Context, PathPromptOptions, Window};
use htmd::HtmlToMarkdown;
use htmd::options::{BulletListMarker, Options};
use olivin_core::VaultPath;
use olivin_vault::{Vault, VaultError, VaultEvent};
use percent_encoding::percent_decode_str;

use super::Workspace;

/// How many notes one name may take before the import gives up on it.
const MAX_SUFFIX: usize = 10_000;

/// The notes an import wrote, then the notes it could not write with the reason.
type Outcome = (Vec<VaultPath>, Vec<(String, String)>);

/// The status line when the file dialog came back without a file.
const NOTHING_CHOSEN: &str = "No file was chosen";

/// The three kinds of file an import reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    Markdown,
    Text,
    Html,
}

impl Format {
    /// The format of a file, from its extension, or `None` for a file of another kind.
    pub(super) fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "md" | "markdown" => Some(Self::Markdown),
            "txt" | "text" => Some(Self::Text),
            "html" | "htm" => Some(Self::Html),
            _ => None,
        }
    }

    /// What the preview calls the format.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Text => "Plain text",
            Self::Html => "HTML",
        }
    }
}

/// A file the import converted, and what the note will hold.
#[derive(Clone)]
pub(super) struct Imported {
    /// The file it came from.
    pub(super) source: PathBuf,
    /// The note name, without the extension.
    pub(super) name: String,
    pub(super) format: Format,
    /// The text of the new note.
    pub(super) text: String,
}

/// Why a file is not imported.
#[derive(Clone, Debug)]
pub(super) enum Skip {
    /// Not Markdown, plain text or HTML.
    Unsupported,
    /// No text left after the conversion.
    Empty,
    /// A name that cannot name a note.
    BadName,
    /// The file could not be read.
    Unreadable(String),
}

impl Skip {
    /// The reason, as the preview and the status line say it.
    pub(super) fn reason(&self) -> String {
        match self {
            Self::Unsupported => "not Markdown, plain text or HTML".to_string(),
            Self::Empty => "no text after the conversion".to_string(),
            Self::BadName => "its name cannot name a note".to_string(),
            Self::Unreadable(why) => why.clone(),
        }
    }
}

/// Reads and converts every file. Files that cannot be imported come back with the reason.
pub(super) fn read(paths: &[PathBuf]) -> (Vec<Imported>, Vec<(PathBuf, Skip)>) {
    let mut imported = Vec::new();
    let mut skipped = Vec::new();
    for path in paths {
        match one(path) {
            Ok(note) => imported.push(note),
            Err(reason) => skipped.push((path.clone(), reason)),
        }
    }
    (imported, skipped)
}

fn one(path: &Path) -> Result<Imported, Skip> {
    let format = Format::of(path).ok_or(Skip::Unsupported)?;
    let name = note_name(path).ok_or(Skip::BadName)?;
    let bytes = fs::read(path).map_err(|error| Skip::Unreadable(error.to_string()))?;
    let raw = String::from_utf8(bytes).map_err(|_| Skip::Unreadable("not text in UTF-8".to_string()))?;
    let text = convert(format, &raw).ok_or(Skip::Empty)?;
    Ok(Imported { source: path.to_path_buf(), name, format, text })
}

/// The note text of a file, or `None` when there is no text in it.
pub(super) fn convert(format: Format, raw: &str) -> Option<String> {
    // A byte order mark is not text: it would sit in the first line of the note.
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let text = match format {
        Format::Markdown => raw.to_string(),
        Format::Text => links_and_tags(raw),
        Format::Html => links_and_tags(&html_to_markdown(raw)?),
    };
    // Every note in the vault has `\n` between its lines, whatever wrote the file.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    (!text.trim().is_empty()).then_some(text)
}

/// HTML as Markdown, with the options a pasted page gets: `-` bullets, one space,
/// and no script, style or head.
fn html_to_markdown(html: &str) -> Option<String> {
    let options = Options {
        bullet_list_marker: BulletListMarker::Dash,
        ul_bullet_spacing: 1,
        ol_number_spacing: 1,
        ..Options::default()
    };
    let markdown =
        HtmlToMarkdown::builder().options(options).skip_tags(vec!["script", "style", "head"]).build().convert(html);
    markdown.ok().filter(|markdown| !markdown.trim().is_empty())
}

/// A link written the way another program writes it: `[label](target)`.
struct Legacy<'a> {
    label: &'a str,
    target: &'a str,
    /// The byte just past the closing `)`.
    end: usize,
}

/// The legacy link that starts at the `[` at `open`, when there is one there.
fn legacy_link(text: &str, open: usize) -> Option<Legacy<'_>> {
    let label_start = open + 1;
    let label_end = label_start.checked_add(text.get(label_start..)?.find(']')?)?;
    let label = text.get(label_start..label_end)?;
    if text.get(label_end + 1..)?.chars().next()? != '(' {
        return None;
    }
    let target_start = label_end + 2;
    let target_end = target_start.checked_add(text.get(target_start..)?.find(')')?)?;
    let target = text.get(target_start..target_end)?;
    let end = target_end + 1;
    if label.is_empty()
        || label.contains(['[', '\n', '\r'])
        || target.is_empty()
        || target.contains(['\n', '\r', ' ', '(', ')'])
        || text.get(end..).is_none()
    {
        return None;
    }
    Some(Legacy { label, target, end })
}

/// The vault's own markup for a legacy link or tag, or `None` to keep it as it is.
fn markup(legacy: &Legacy<'_>) -> Option<String> {
    // `[#tag](#tag)`: a tag, as pages and exported notes write one.
    if let Some(tag) = legacy.target.strip_prefix('#') {
        let label = legacy.label.strip_prefix('#').unwrap_or(legacy.label);
        return (label == tag && is_tag(tag)).then(|| format!("#{tag}"));
    }
    // A link that leaves the vault, or one that is not to a file of a note kind.
    if legacy.target.contains("://") || legacy.target.starts_with("mailto:") || legacy.target.starts_with('/') {
        return None;
    }
    let decoded = percent_decode_str(legacy.target).decode_utf8().ok()?;
    if !is_note_file(&decoded) {
        return None;
    }
    let stem = Path::new(decoded.as_ref()).file_stem()?.to_str()?.trim();
    if stem.is_empty() || stem.contains(['[', ']', '|', '#']) {
        return None;
    }
    let label = legacy.label.trim();
    if label.eq_ignore_ascii_case(stem) {
        return Some(format!("[[{stem}]]"));
    }
    if label.is_empty() || label.contains(['[', ']', '|']) {
        return None;
    }
    Some(format!("[[{stem}|{label}]]"))
}

/// Whether `path` is a file an import reads, from its extension.
fn is_note_file(path: &str) -> bool {
    Path::new(path).extension().and_then(|extension| extension.to_str()).is_some_and(|extension| {
        matches!(extension.to_ascii_lowercase().as_str(), "md" | "markdown" | "txt" | "text" | "html" | "htm")
    })
}

/// Whether `tag` can be a tag of the vault: letters, digits, `-`, `_` and `/` between parts.
fn is_tag(tag: &str) -> bool {
    !tag.is_empty()
        && !tag.starts_with('/')
        && !tag.ends_with('/')
        && tag.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/'))
}

/// The text with every legacy link and tag written the vault's way, and nothing else changed.
fn links_and_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let Some(open) = rest.find('[') else {
            out.push_str(rest);
            return out;
        };
        let Some(legacy) = legacy_link(rest, open) else {
            // Not a link: keep the `[` and read on, so a lone `[[note]]` survives as it is.
            out.push_str(rest.get(..=open).unwrap_or(rest));
            rest = rest.get(open + 1..).unwrap_or_default();
            continue;
        };
        out.push_str(rest.get(..open).unwrap_or_default());
        match markup(&legacy) {
            Some(markup) => out.push_str(&markup),
            None => out.push_str(rest.get(open..legacy.end).unwrap_or_default()),
        }
        rest = rest.get(legacy.end..).unwrap_or_default();
    }
}

/// The name of the note a file becomes: its name without the extension, when that
/// can name a note of the vault.
pub(super) fn note_name(path: &Path) -> Option<String> {
    let name = path.file_stem()?.to_str()?.trim();
    if name.is_empty()
        || name.contains(['/', '\\'])
        || name == "."
        || name == ".."
        || name.chars().any(char::is_control)
    {
        return None;
    }
    VaultPath::new(&format!("{name}.md"))?;
    Some(name.to_string())
}

/// The name of a file on the disk, for the preview and the status line.
pub(super) fn file_label(path: &Path) -> String {
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.display().to_string(),
    }
}

/// Writes every note as a new file at the root of the vault, and never over one
/// that is there: a name taken goes on as `name 1.md`, `name 2.md`, ….
/// Returns the notes written, then the notes that could not be, with the reason.
pub(super) fn write(vault: &Vault, imports: &[Imported]) -> Outcome {
    let mut written = Vec::new();
    let mut failed = Vec::new();
    for import in imports {
        match create(vault, import) {
            Ok(path) => written.push(path),
            Err(reason) => failed.push((import.name.clone(), reason)),
        }
    }
    (written, failed)
}

/// Creates the note of `import` under the first free name, or says why it cannot.
fn create(vault: &Vault, import: &Imported) -> Result<VaultPath, String> {
    for suffix in 0..MAX_SUFFIX {
        let file = match suffix {
            0 => format!("{}.md", import.name),
            suffix => format!("{} {suffix}.md", import.name),
        };
        let Some(path) = VaultPath::new(&file) else {
            return Err("its name cannot name a file".to_string());
        };
        match vault.create_new(&path, &import.text) {
            Ok(()) => return Ok(path),
            Err(VaultError::AlreadyExists(_)) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Err(format!("{MAX_SUFFIX} notes with that name are already there"))
}

/// What the status line says when an import is over.
pub(super) fn summary(written: usize, failed: &[(String, String)], skipped: usize) -> String {
    let mut message = match written {
        0 => "No note was imported".to_string(),
        1 => "Imported 1 note".to_string(),
        count => format!("Imported {count} notes"),
    };
    if skipped > 0 {
        let skip = match skipped {
            1 => "1 file was skipped".to_string(),
            count => format!("{count} files were skipped"),
        };
        message.push_str(", ");
        message.push_str(&skip);
    }
    if !failed.is_empty() {
        let note = match failed.len() {
            1 => "1 note could not be written".to_string(),
            count => format!("{count} notes could not be written"),
        };
        message.push_str(", ");
        message.push_str(&note);
        if let Some((name, why)) = failed.first() {
            message.push_str(&format!(" ({name}: {why})"));
        }
    }
    message
}

impl Workspace {
    /// "Import notes…": asks for files, then shows what they would become.
    pub(super) fn import_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options =
            PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Import notes".into()) };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            let paths = match chosen.await {
                Ok(Ok(Some(paths))) => paths,
                // Cancelled, or the dialog failed: nothing to import.
                Ok(_) | Err(_) => return,
            };
            this.update_in(cx, |workspace, window, cx| workspace.import_paths(paths, window, cx)).ok();
        })
        .detach();
    }

    /// Converts `paths` on the background executor, then shows the preview, or
    /// says why nothing can come of the files.
    fn import_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return self.report(NOTHING_CHOSEN, cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            let (imports, skipped) = cx.background_executor().spawn(async move { read(&paths) }).await;
            this.update_in(cx, |workspace, window, cx| workspace.preview_import(imports, skipped, window, cx)).ok();
        })
        .detach();
    }

    /// Shows what the import would write, for the user to confirm.
    fn preview_import(
        &mut self,
        imports: Vec<Imported>,
        skipped: Vec<(PathBuf, Skip)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if imports.is_empty() {
            let message = match skipped.first() {
                Some((path, skip)) => format!("{}: {}", file_label(path), skip.reason()),
                None => NOTHING_CHOSEN.to_string(),
            };
            return self.report(message, cx);
        }
        self.dismiss_modal(window, cx);
        let dialog = cx.new(|cx| ImportDialog::new(imports, skipped, cx));
        cx.subscribe_in(&dialog, window, |this, _, event: &ImportEvent, window, cx| {
            this.import_event(event, window, cx);
        })
        .detach();
        window.focus(&dialog.read(cx).focus);
        self.import_dialog = Some(dialog);
        cx.notify();
    }

    /// The answer of the preview: write the notes, or nothing.
    fn import_event(&mut self, event: &ImportEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.import_dialog.as_ref() else { return };
        let dialog = dialog.read(cx);
        let (imports, skipped) = (dialog.imports().to_vec(), dialog.skipped().len());
        self.dismiss_modal(window, cx);
        if matches!(event, ImportEvent::Dismiss) {
            return;
        }
        let root = self.session.vault().root().to_path_buf();
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<Outcome, String> = cx
                .background_executor()
                .spawn(async move {
                    let vault = Vault::open(root).map_err(|error| error.to_string())?;
                    Ok(write(&vault, &imports))
                })
                .await;
            this.update_in(cx, |workspace, window, cx| workspace.imported(result, skipped, window, cx)).ok();
        })
        .detach();
    }

    /// The notes are written: puts them in the vault, says how it went, and opens the first.
    fn imported(
        &mut self,
        result: Result<Outcome, String>,
        skipped: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (paths, failed) = match result {
            Ok((written, failed)) => (written, failed),
            Err(error) => return self.report(format!("Import: {error}"), cx),
        };
        for path in &paths {
            match self.session.apply(&VaultEvent::Changed(path.clone())) {
                Ok(change) => self.changed(change, cx),
                Err(error) => self.report(format!("{path}: {error}"), cx),
            }
        }
        self.report(summary(paths.len(), &failed, skipped), cx);
        if let Some(first) = paths.first() {
            self.open_file(first, false, window, cx);
        }
    }
}

#[cfg(test)]
impl Workspace {
    /// Runs the import of `paths` the way an answer of the file dialog does.
    pub(crate) fn import_paths_for_test(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.import_paths(paths, window, cx);
    }

    /// What the preview shows, while it is on screen.
    pub(crate) fn import_preview_for_test(&self, cx: &gpui::App) -> Option<ImportPreview> {
        let dialog = self.import_dialog.as_ref()?.read(cx);
        Some(ImportPreview {
            targets: dialog.imports().iter().map(|import| format!("{}.md", import.name)).collect(),
            skipped: dialog
                .skipped()
                .iter()
                .map(|(path, skip)| format!("{}: {}", file_label(path), skip.reason()))
                .collect(),
            marked: dialog.marked(),
            preview: dialog.preview(),
        })
    }
}

/// What a preview shows: the notes it would write, the files it skips with the
/// reason, the note it starts on, and the first lines of that note.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct ImportPreview {
    pub(crate) targets: Vec<String>,
    pub(crate) skipped: Vec<String>,
    pub(crate) marked: usize,
    pub(crate) preview: Vec<String>,
}
