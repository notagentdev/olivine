//! What a menu does with a file: its path, the system's explorer, a copy, another
//! folder, and the three ways to delete it.

use std::{fs, io, path::Path};

use gpui::{
    ClipboardItem, Context, Div, EventEmitter, FocusHandle, IntoElement, Render, Stateful, Window, div, prelude::*, px,
};
use olivin_core::{VaultPath, plain_path};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_L, RADIUS_S, Theme, theme};
use olivin_vault::{Trash, VaultEvent};

use super::{Target, Workspace};
use crate::modal::{self, Modal};
use crate::named;
use crate::switcher::{DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};

/// What the status line says when a command that needs a file finds none.
const NO_FILE: &str = "No file is open";

/// Copy without following links or overwriting anything in an existing folder.
fn copy_folder(root: &Path, source: &VaultPath) -> io::Result<VaultPath> {
    let source_dir = source.to_fs(root);
    for ancestor in source_dir.ancestors().take_while(|path| *path != root) {
        if !fs::symlink_metadata(ancestor)?.is_dir() {
            return Err(io::Error::other("the folder path contains a link or a non-directory"));
        }
    }
    let mut counter = 0u64;
    let destination = loop {
        counter = counter.checked_add(1).ok_or_else(|| io::Error::other("no available folder name"))?;
        let name = format!("{} {counter}", source.file_name());
        let next = match source.parent() {
            Some(parent) => parent.join(&name),
            None => VaultPath::new(&name),
        }
        .ok_or_else(|| io::Error::other("invalid folder name"))?;
        match fs::create_dir(next.to_fs(root)) {
            Ok(()) => break next,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let mut pending = vec![(source_dir, destination.to_fs(root))];
    while let Some((from, to)) = pending.pop() {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let target = to.join(entry.file_name());
            if kind.is_dir() {
                fs::create_dir(&target)?;
                pending.push((entry.path(), target));
            } else if kind.is_file() {
                let mut input = fs::File::open(entry.path())?;
                let mut output = fs::File::create_new(target)?;
                io::copy(&mut input, &mut output)?;
            } else {
                return Err(io::Error::other("the folder contains a link or a special file"));
            }
        }
    }
    Ok(destination)
}

impl Workspace {
    /// The file the active tab shows, unless it is the graph or an empty tab.
    pub(super) fn active_file(&self) -> Option<VaultPath> {
        self.active.and_then(|index| self.tabs.get(index)).and_then(|tab| tab.path().cloned())
    }

    /// Where a delete sends a file: what the settings say.
    pub(super) fn deleted_files(&self) -> Trash {
        self.settings.as_ref().map_or(Trash::Vault, |(_, settings)| settings.deleted_files)
    }

    /// The path from the vault folder, or with `full` the path from the root of
    /// the system, on the clipboard.
    pub(super) fn copy_active_path(&mut self, full: bool, cx: &mut Context<Self>) {
        let Some(path) = self.active_file() else { return self.report(NO_FILE, cx) };
        self.copy_path(&path, full, cx);
    }

    /// Puts the path of `path` on the clipboard: from the vault folder, or with
    /// `full` from the root of the system.
    pub(super) fn copy_path(&mut self, path: &VaultPath, full: bool, cx: &mut Context<Self>) {
        let text = if full {
            plain_path(&path.to_fs(self.session.vault().root())).display().to_string()
        } else {
            path.as_str().to_owned()
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.report(format!("Copied {text}"), cx);
    }

    pub(super) fn copy_url(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        let file = plain_path(&path.to_fs(self.session.vault().root()));
        let Ok(url) = reqwest::Url::from_file_path(file) else {
            return self.report(format!("Cannot make a URL for {path}"), cx);
        };
        cx.write_to_clipboard(ClipboardItem::new_string(url.to_string()));
        self.report(format!("Copied {url}"), cx);
    }

    pub(super) fn duplicate_folder(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        for index in 0..self.tabs.len() {
            if self
                .tabs
                .get(index)
                .is_some_and(|tab| tab.save.dirty && tab.target.path().is_some_and(|file| super::below(file, path)))
            {
                self.save(index, cx);
                if self.tabs.get(index).is_some_and(|tab| tab.save.dirty) {
                    return;
                }
            }
        }
        let root = self.session.vault().root().to_owned();
        let source = path.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { copy_folder(&root, &source) }).await;
            this.update(cx, |this, cx| {
                this.apply_events(vec![VaultEvent::Rescan], cx);
                match result {
                    Ok(copy) => {
                        this.sidebar.update(cx, |sidebar, cx| sidebar.reveal(&copy, cx));
                        this.report(format!("Copied folder to {copy}"), cx);
                    }
                    Err(error) => this.report(format!("Folder copy incomplete: {error}"), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Shows the tree and the row of the active file.
    pub(super) fn reveal_active_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active_file() else { return self.report(NO_FILE, cx) };
        self.show_files(window, cx);
        self.sidebar.update(cx, |sidebar, cx| sidebar.reveal(&path, cx));
    }

    /// Shows the active file in the file manager of the system.
    pub(super) fn show_active_in_system(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.active_file() else { return self.report(NO_FILE, cx) };
        self.show_in_system(&path, cx);
    }

    /// Shows `path` in the file manager of the system.
    pub(super) fn show_in_system(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        #[cfg(not(test))]
        cx.reveal_path(&plain_path(&path.to_fs(self.session.vault().root())));
        // A test window has no file manager and no programs to open with.
        #[cfg(test)]
        {
            let _ = cx;
            self.system_requests.push(SystemRequest::Reveal(path.clone()));
        }
    }

    /// Opens the active file with the program the system has for it.
    pub(super) fn open_active_in_default_app(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.active_file() else { return self.report(NO_FILE, cx) };
        self.open_in_default_app(&path, cx);
    }

    /// Opens `path` with the program the system has for it.
    pub(super) fn open_in_default_app(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        #[cfg(not(test))]
        cx.open_with_system(&plain_path(&path.to_fs(self.session.vault().root())));
        #[cfg(test)]
        {
            let _ = cx;
            self.system_requests.push(SystemRequest::Open(path.clone()));
        }
    }

    /// Copies the active file beside itself, under the first free number, and
    /// opens the copy in a new tab.
    pub(super) fn duplicate_active_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active_file() else { return self.report(NO_FILE, cx) };
        self.duplicate_file(&path, window, cx);
    }

    /// Copies `path` beside itself under the first free number, in a new tab.
    pub(crate) fn duplicate_file(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.index_of(&Target::File(path.clone()))
            && self.tabs.get(index).is_some_and(|tab| tab.save.dirty)
        {
            self.save(index, cx);
            if self.tabs.get(index).is_some_and(|tab| tab.save.dirty) {
                return;
            }
        }
        let bytes = match self.session.vault().read_bytes(path) {
            Ok(bytes) => bytes,
            Err(error) => return self.report(format!("cannot copy {path}: {error}"), cx),
        };
        let Some(copy) = self.free_copy(path) else { return self.report(format!("cannot copy {path}"), cx) };
        let created = self.session.vault().create_new_bytes(&copy, &bytes).map_err(|error| error.to_string());
        match created.and_then(|()| self.session.apply(&VaultEvent::Changed(copy.clone())).map_err(|e| e.to_string())) {
            Ok(_) => {
                // Only a text file is a file the agent conversations know: a copy of a picture or a PDF is not.
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    self.wrote_file(&copy, text, cx);
                }
                self.opened(copy, cx, window)
            }
            Err(error) => self.report(format!("cannot copy {path}: {error}"), cx),
        }
    }

    /// The first name beside `path` no file has: "Plan.md" gives "Plan 1.md".
    fn free_copy(&self, path: &VaultPath) -> Option<VaultPath> {
        let (stem, extension) = (path.stem(), path.extension());
        (1..).find_map(|number| {
            let name = match extension {
                Some(extension) => format!("{stem} {number}.{extension}"),
                None => format!("{stem} {number}"),
            };
            let candidate = match path.parent() {
                Some(parent) => parent.join(&name),
                None => VaultPath::new(&name),
            }?;
            (!self.session.entries().iter().any(|entry| entry.path == candidate)).then_some(candidate)
        })
    }

    /// Opens the list of folders the active file can move into.
    pub(super) fn move_active_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active_file() else { return self.report(NO_FILE, cx) };
        self.pick_move(&path, window, cx);
    }

    /// Opens the list of folders `path`, a file or a folder, can move into.
    pub(super) fn pick_move(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        let folders = self.move_folders(path);
        self.dismiss_modal(window, cx);
        let picker = cx.new(|cx| MoveFile::new(path.clone(), folders, cx));
        cx.subscribe_in(&picker, window, |this, _, event: &MoveEvent, window, cx| {
            this.move_file_event(event, window, cx);
        })
        .detach();
        window.focus(&picker.read(cx).modal.focus_handle(cx));
        self.move_file = Some(picker);
        cx.notify();
    }

    /// The folders a file or folder can move into: the vault folder as `None`
    /// first, and never the file itself or a folder inside it.
    fn move_folders(&self, path: &VaultPath) -> Vec<Option<VaultPath>> {
        let inside = format!("{}/", path.as_str());
        let folders = self
            .session
            .entries()
            .iter()
            .filter(|entry| entry.is_dir && entry.path != *path && !entry.path.as_str().starts_with(inside.as_str()))
            .map(|entry| Some(entry.path.clone()));
        std::iter::once(None).chain(folders).collect()
    }

    fn move_file_event(&mut self, event: &MoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let moving = self.move_file.as_ref().map(|picker| picker.read(cx).moving.clone());
        match event {
            MoveEvent::Query => {}
            MoveEvent::Dismiss => self.dismiss_modal(window, cx),
            MoveEvent::Move(into) => {
                let Some(moving) = moving else { return };
                self.dismiss_modal(window, cx);
                self.move_path(&moving, into.as_ref(), cx);
            }
        }
    }

    /// Whether a delete asks first: a delete for good always does, another
    /// only when the setting says so.
    fn asks_before_delete(&self, trash: Trash) -> bool {
        trash == Trash::Permanent || self.settings.as_ref().is_some_and(|(_, settings)| settings.confirm_delete)
    }

    /// Deletes the file or folder `path`, the way the settings say: to the trash
    /// of the vault, to the system's, or for good, after a question if they ask
    /// for one.
    pub(super) fn delete_path(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        let trash = self.deleted_files();
        if self.asks_before_delete(trash) {
            self.confirm_delete(path, trash, window, cx);
        } else {
            self.delete_with(path, trash, window, cx);
        }
    }

    /// Deletes the active file, which is what the command "Delete current file" runs.
    pub(super) fn delete_active_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active_file() else { return self.report(NO_FILE, cx) };
        self.delete_path(&path, window, cx);
    }

    /// Asks before a delete the user started.
    fn confirm_delete(&mut self, path: &VaultPath, trash: Trash, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_modal(window, cx);
        let dialog = cx.new(|cx| DeleteFileDialog::new(path.clone(), trash, cx));
        cx.subscribe_in(&dialog, window, |this, _, event: &DeleteEvent, window, cx| {
            this.delete_file_event(event, window, cx);
        })
        .detach();
        window.focus(&dialog.read(cx).focus);
        self.delete_file = Some(dialog);
        cx.notify();
    }

    fn delete_file_event(&mut self, event: &DeleteEvent, window: &mut Window, cx: &mut Context<Self>) {
        let choice = self.delete_file.as_ref().map(|dialog| {
            let dialog = dialog.read(cx);
            (dialog.path.clone(), dialog.trash)
        });
        match event {
            DeleteEvent::Dismiss => self.dismiss_modal(window, cx),
            DeleteEvent::Delete => {
                let Some((path, trash)) = choice else { return };
                self.dismiss_modal(window, cx);
                self.delete_with(&path, trash, window, cx);
            }
        }
    }

    /// Deletes `path` now, closing the tabs it holds and keeping the rest in step.
    pub(super) fn delete_with(&mut self, path: &VaultPath, trash: Trash, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.delete_with_result(path, trash, window, cx) {
            self.report(error, cx);
        }
    }

    pub(super) fn delete_with_result(
        &mut self,
        path: &VaultPath,
        trash: Trash,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !self.save_before_leaving(cx) {
            return Err(format!("cannot save pending edits before deleting {path}"));
        }
        self.close_path_tabs(path, window, cx);
        self.closed.forget(path);
        let name = path.file_name().to_string();
        let mut change =
            self.session.delete_as(path, trash).map_err(|error| format!("cannot delete {path}: {error}"))?;
        self.delete_widget_state(path, trash, &mut change, cx);
        let deleted = change.paths.clone();
        self.bookmarks_forget(path, cx);
        self.folds_removed(path, cx);
        self.changed(change, cx);
        for removed in &deleted {
            self.emit_file_event("file.deleted", removed);
        }
        if trash == Trash::Permanent {
            self.report(format!("Deleted {name}"), cx);
        } else {
            self.report(format!("Moved {name} to the trash"), cx);
        }
        Ok(())
    }
}

/// What the app asked the system to do with a file. A test window has neither a
/// file manager nor a program to open with, so the request is only recorded.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SystemRequest {
    Reveal(VaultPath),
    Open(VaultPath),
}

/// What a folder row of "Move file to…" says: its path, or "/" for the vault folder.
fn folder_label(folder: &Option<VaultPath>) -> String {
    folder.as_ref().map_or_else(|| "/".to_owned(), |folder| folder.as_str().to_owned())
}

pub(super) enum MoveEvent {
    /// The text of the field changed: the rows are filtered again.
    Query,
    /// A folder row was chosen, `None` for the vault folder.
    Move(Option<VaultPath>),
    Dismiss,
}

/// The folders of the vault, typed at to narrow them down.
pub(super) struct MoveFile {
    pub(super) modal: Modal<Option<VaultPath>>,
    /// The file or folder that moves.
    pub(super) moving: VaultPath,
    folders: Vec<Option<VaultPath>>,
}

impl EventEmitter<MoveEvent> for MoveFile {}

impl MoveFile {
    fn new(moving: VaultPath, folders: Vec<Option<VaultPath>>, cx: &mut Context<Self>) -> Self {
        let modal = Modal::with_text(String::new(), "Folder", |_| MoveEvent::Query, cx);
        cx.subscribe(&cx.entity(), |this, _, _: &MoveEvent, cx| this.set_rows(cx)).detach();
        Self { modal, moving, folders }
    }

    fn set_rows(&mut self, cx: &mut Context<Self>) {
        let query = self.modal.query(cx).trim().to_lowercase();
        let rows = self.folders.iter().filter(|folder| folder_label(folder).to_lowercase().contains(&query));
        self.modal.set_rows(rows.cloned().collect(), cx);
    }

    fn choose_marked(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = self.modal.selected() {
            cx.emit(MoveEvent::Move(folder.clone()));
        }
    }
}

fn folder_row(line: Stateful<Div>, folder: &Option<VaultPath>, _: &Theme) -> Stateful<Div> {
    line.child(folder_label(folder))
}

fn chosen(folder: &Option<VaultPath>) -> MoveEvent {
    MoveEvent::Move(folder.clone())
}

impl Render for MoveFile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.modal.first_query(|_| MoveEvent::Query, cx);
        self.modal
            .render("move-file", "↵ to move", chosen, folder_row, window, cx)
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.modal.navigate(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.modal.navigate(false, cx)))
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| this.choose_marked(cx)))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(MoveEvent::Dismiss)))
    }
}

pub(super) enum DeleteEvent {
    Delete,
    Dismiss,
}

/// The question a delete asks first: where the file goes, and the two rows of the
/// answer. "Cancel" is the row it starts on.
pub(super) struct DeleteFileDialog {
    pub(super) path: VaultPath,
    /// Where a confirmed delete sends the file.
    pub(super) trash: Trash,
    pub(super) focus: FocusHandle,
    marked: usize,
}

const ROWS: [&str; 2] = ["Cancel", "Delete"];
const TRASH_ROWS: [&str; 2] = ["Cancel", "Move to trash"];

impl EventEmitter<DeleteEvent> for DeleteFileDialog {}

impl DeleteFileDialog {
    fn new(path: VaultPath, trash: Trash, cx: &mut Context<Self>) -> Self {
        Self { path, trash, focus: cx.focus_handle(), marked: 0 }
    }

    fn rows(&self) -> &'static [&'static str] {
        if self.trash == Trash::Permanent { &ROWS } else { &TRASH_ROWS }
    }

    fn question(&self) -> String {
        let name = self.path.file_name();
        if self.trash == Trash::Permanent {
            format!("Delete {name} for good?")
        } else {
            format!("Move {name} to the trash?")
        }
    }

    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        self.marked = index;
        cx.notify();
        cx.emit(if index == 0 { DeleteEvent::Dismiss } else { DeleteEvent::Delete });
    }

    fn row(&self, index: usize, colors: &Theme) -> Stateful<Div> {
        let marked = index == self.marked;
        let hover = colors.surface_hover;
        named(div().h(px(32.)).px(px(8.)).flex().items_center().rounded(RADIUS_S).cursor_pointer(), {
            format!("delete-file-row-{index}")
        })
        .when(marked, |row| row.bg(hover))
        .hover(move |style| style.bg(hover))
        .child(self.rows().get(index).copied().unwrap_or_default())
    }
}

impl Render for DeleteFileDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx).clone();
        let width = f32::from(window.viewport_size().width - px(32.)).min(modal::WIDTH);
        let question = self.question();
        let entity = cx.entity();
        let rows = (0..self.rows().len()).map(|index| {
            let entity = entity.clone();
            self.row(index, &colors).on_click(move |_, _, cx| entity.update(cx, |dialog, cx| dialog.pick(index, cx)))
        });
        named(div().flex().flex_col().w(px(width)).overflow_hidden(), "delete-file")
            .track_focus(&self.focus)
            .key_context(crate::switcher::CONTEXT)
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_L)
            .child(named(div().px(px(12.)).py_2().text_size(FONT_UI_MEDIUM).child(question), "delete-file-question"))
            .child(div().px(px(8.)).pb_1().children(rows))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(32.))
                    .px(px(12.))
                    .text_size(FONT_UI_SMALLER)
                    .text_color(colors.text_faint)
                    .children(["↑↓ to move", "↵ to choose", "esc to close"]),
            )
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| {
                let rows = this.rows().len();
                this.marked = (this.marked + 1) % rows;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                let rows = this.rows().len();
                this.marked = (this.marked + rows - 1) % rows;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| {
                if this.marked == 0 {
                    cx.emit(DeleteEvent::Dismiss);
                } else {
                    cx.emit(DeleteEvent::Delete);
                }
            }))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(DeleteEvent::Dismiss)))
    }
}

#[cfg(test)]
impl Workspace {
    pub(crate) fn system_requests_for_test(&self) -> Vec<SystemRequest> {
        self.system_requests.clone()
    }

    pub(crate) fn move_file_open_for_test(&self) -> bool {
        self.move_file.is_some()
    }

    /// The folder rows of "Move file to…", as they are on screen.
    pub(crate) fn move_file_rows_for_test(&self, cx: &gpui::App) -> Option<Vec<String>> {
        let picker = self.move_file.as_ref()?.read(cx);
        Some(picker.modal.rows().iter().map(folder_label).collect())
    }

    /// The question of a delete, and the row it starts on.
    pub(crate) fn delete_file_question_for_test(&self, cx: &gpui::App) -> Option<(String, usize)> {
        let dialog = self.delete_file.as_ref()?.read(cx);
        Some((dialog.question(), dialog.marked))
    }

    /// The rows of the question of a delete, as they are on screen.
    pub(crate) fn delete_file_rows_for_test(&self, cx: &gpui::App) -> Option<&'static [&'static str]> {
        Some(self.delete_file.as_ref()?.read(cx).rows())
    }
}
