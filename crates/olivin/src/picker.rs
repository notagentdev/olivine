//! The screen shown while no vault is open. Contract: `docs/contracts.md`, "olivin (the app)".

use std::path::{Path, PathBuf};

use gpui::{Context, EventEmitter, IntoElement, PathPromptOptions, Render, Window, div, prelude::*, px};
use olivin_ui::theme;
use olivin_vault::KnownVault;

use crate::named;

/// The name shown for a vault: its folder name, or the whole path when it has none.
pub fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// Sorts the vaults most recently opened first. Equal times keep their order.
pub fn by_recent(vaults: &mut [KnownVault]) {
    vaults.sort_by_key(|vault| std::cmp::Reverse(vault.last_opened));
}

pub enum PickerEvent {
    /// Open the vault in this folder.
    Open(PathBuf),
}

/// The screen with the known vaults and a way to open another folder.
pub struct VaultPicker {
    vaults: Vec<KnownVault>,
    error: Option<String>,
}

impl EventEmitter<PickerEvent> for VaultPicker {}

impl VaultPicker {
    pub fn new(vaults: Vec<KnownVault>, _cx: &mut Context<Self>) -> Self {
        let mut vaults = vaults;
        by_recent(&mut vaults);
        Self { vaults, error: None }
    }

    /// Shows one line of error text, or none.
    pub fn set_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    /// The error line under the list, when there is one.
    #[cfg(test)]
    pub(crate) fn error_for_test(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

impl Render for VaultPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let hover = theme.surface_hover;

        let mut list = div().flex().flex_col().gap_1();
        if self.vaults.is_empty() {
            list = list.child(div().py_1().text_color(theme.text_muted).child("No known vaults yet."));
        }
        for vault in &self.vaults {
            let name = folder_name(&vault.path);
            let path = vault.path.display().to_string();
            let open = vault.path.clone();
            list = list.child(
                named(div(), format!("vault {path}"))
                    .flex()
                    .flex_col()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .child(name)
                    .child(div().text_xs().text_color(theme.text_muted).child(path))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PickerEvent::Open(open.clone())))),
            );
        }

        let button_hover = theme.surface_hover;
        div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .bg(theme.background)
            .text_color(theme.text)
            .text_sm()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .w(px(420.))
                    .child(div().text_xl().child("Olivin"))
                    .child(list)
                    .children(self.error.as_ref().map(|error| div().text_color(theme.accent).child(error.clone())))
                    .child(
                        named(div(), "open folder")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .cursor_pointer()
                            .border_1()
                            .border_color(theme.border)
                            .hover(move |style| style.bg(button_hover))
                            .child("Open folder as vault…")
                            .on_click(cx.listener(|_, _, window, cx| choose_folder(window, cx))),
                    ),
            )
    }
}

/// Opens the folder dialog; the chosen folder is emitted as [`PickerEvent::Open`].
fn choose_folder(window: &mut Window, cx: &mut Context<VaultPicker>) {
    let options = PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Open a folder as a vault".into()),
    };
    let paths = cx.prompt_for_paths(options);
    cx.spawn_in(window, async move |picker, cx| {
        let chosen = match paths.await {
            Ok(Ok(Some(paths))) => paths.into_iter().next(),
            // Cancelled, or the dialog failed: stay on the picker.
            Ok(_) | Err(_) => None,
        };
        if let Some(path) = chosen {
            picker.update_in(cx, |_, _, cx| cx.emit(PickerEvent::Open(path))).ok();
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(path: &str, last_opened: u64) -> KnownVault {
        KnownVault { path: PathBuf::from(path), last_opened }
    }

    #[test]
    fn most_recent_first() {
        let mut vaults = [known("/a", 10), known("/b", 30), known("/c", 20)];
        by_recent(&mut vaults);
        let names: Vec<&str> = vaults.iter().map(|vault| vault.path.to_str().unwrap_or_default()).collect();
        assert_eq!(names, ["/b", "/c", "/a"]);
    }

    #[test]
    fn equal_times_keep_their_order() {
        let mut vaults = [known("/a", 7), known("/b", 7), known("/c", 7)];
        by_recent(&mut vaults);
        let names: Vec<&str> = vaults.iter().map(|vault| vault.path.to_str().unwrap_or_default()).collect();
        assert_eq!(names, ["/a", "/b", "/c"]);
    }

    #[test]
    fn folder_name_of_a_path() {
        assert_eq!(folder_name(Path::new("/home/me/Notes")), "Notes");
        assert_eq!(folder_name(Path::new("/")), "/");
    }
}
