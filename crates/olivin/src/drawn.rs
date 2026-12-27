//! A formula or a diagram of a note as a picture: on the clipboard and in a file. Contract: `docs/contracts.md`,
//! "Stage 26".

use std::path::Path;
use std::sync::{Arc, LazyLock};

use gpui::{ClipboardItem, Context, Div, Entity, Image, ImageFormat, Window, prelude::*};
use olivin_core::VaultPath;
use olivin_editor::Editor;
use olivin_ui::IconName;

use super::toolbar::Button;
use super::{TabKind, Workspace};
use crate::commands::Command;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Operation {
    CopyPicture,
    CopySvg,
    Save,
}

#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = olivin, no_json)]
struct DrawnCommand(Operation);

pub(crate) static COMMANDS: &[Command] = &[
    Command {
        id: "editor:copy-drawn-picture",
        title: "Copy as picture",
        key: None,
        action: || Box::new(DrawnCommand(Operation::CopyPicture)),
    },
    Command {
        id: "editor:copy-drawn-svg",
        title: "Copy as SVG",
        key: None,
        action: || Box::new(DrawnCommand(Operation::CopySvg)),
    },
    Command {
        id: "editor:save-drawn-picture",
        title: "Save formula or diagram as…",
        key: None,
        action: || Box::new(DrawnCommand(Operation::Save)),
    },
];

/// The rows for the menu of a note: none unless a formula or a diagram is at the caret.
pub(super) fn menu_items(editor: &Editor) -> Vec<Button> {
    if editor.drawn_at(editor.drawn_target()).is_none() {
        return Vec::new();
    }
    [IconName::FileMedia, IconName::Copy, IconName::Save]
        .into_iter()
        .zip(COMMANDS)
        .map(|(icon, command)| Button::new(command.id, icon))
        .collect()
}

/// The fonts of the system, as the editor draws the text of a diagram with them.
static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

/// The PNG of a picture at twice its size.
fn png(svg: &str) -> Result<Vec<u8>, String> {
    let options = usvg::Options {
        fontdb: FONTS.clone(),
        // A picture of a note reads no file through the addresses of its images.
        image_href_resolver: usvg::ImageHrefResolver { resolve_string: Box::new(|_, _| None), ..Default::default() },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &options).map_err(|error| error.to_string())?;
    let size = tree.size().to_int_size().scale_by(2.).ok_or("The picture has no size")?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("The picture is too large")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(2., 2.), &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|error| error.to_string())
}

/// Whether a path chosen in the save dialog asks for a PNG; every other name gets the SVG.
fn wants_png(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
}

/// Writes `bytes` through a temporary dot file beside `path`, as a note is saved: a write that fails leaves the old
/// file as it was.
fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(".tmp");
    let temporary = path.with_file_name(name);
    let written = std::fs::write(&temporary, bytes).and_then(|()| {
        if let Ok(old) = std::fs::metadata(path) {
            std::fs::set_permissions(&temporary, old.permissions())?;
        }
        std::fs::rename(&temporary, path)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

impl Workspace {
    pub(super) fn drawn_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, action: &DrawnCommand, window, cx| this.drawn_command(action.0, window, cx)))
    }

    fn drawn_editor(&self) -> Option<Entity<Editor>> {
        match &self.tabs.get(self.active?)?.kind {
            TabKind::Note(view) => Some(view.clone()),
            _ => None,
        }
    }

    fn drawn_command(&mut self, operation: Operation, _window: &mut Window, cx: &mut Context<Self>) {
        let Some((svg, note)) = self.drawn_editor().and_then(|view| {
            let editor = view.read(cx);
            editor.drawn_at(editor.drawn_target()).map(|drawn| (drawn.svg, self.active_note()))
        }) else {
            self.report("No formula or diagram at the caret", cx);
            return;
        };
        match operation {
            Operation::CopySvg => cx.write_to_clipboard(ClipboardItem::new_string(svg.to_string())),
            Operation::CopyPicture => {
                let made = cx.background_executor().spawn(async move { png(&svg) });
                cx.spawn(async move |this, cx| {
                    let made = made.await;
                    let _ = this.update(cx, |this, cx| match made {
                        Ok(bytes) => {
                            cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes)))
                        }
                        Err(error) => this.report(format!("Could not make the picture: {error}"), cx),
                    });
                })
                .detach();
            }
            Operation::Save => {
                let root = self.vault_root();
                let folder = note
                    .as_ref()
                    .and_then(VaultPath::parent)
                    .map_or_else(|| root.to_path_buf(), |parent| parent.to_fs(root));
                let name = format!("{}.svg", note.as_ref().map_or("Drawing", VaultPath::stem));
                let chosen = cx.prompt_for_new_path(&folder, Some(&name));
                let executor = cx.background_executor().clone();
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(path))) = chosen.await else { return };
                    let shown = path.display().to_string();
                    let written = executor
                        .spawn(async move {
                            let bytes = if wants_png(&path) { png(&svg)? } else { svg.as_bytes().to_vec() };
                            replace(&path, &bytes).map_err(|error| error.to_string())
                        })
                        .await;
                    if let Err(error) = written {
                        let _ = this.update(cx, |this, cx| this.report(format!("Could not save {shown}: {error}"), cx));
                    }
                })
                .detach();
            }
        }
    }
}

#[cfg(test)]
#[path = "drawn_tests.rs"]
mod tests;
