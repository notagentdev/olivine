//! The screen shown while no vault is open. Contract: `docs/contracts.md`, "olivin (the app)".

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use gpui::{
    Axis, Context, EventEmitter, Image, ImageFormat, ImageSource, Img, IntoElement, PathPromptOptions, Render,
    ScrollHandle, Stateful, Window, div, img, prelude::*, px,
};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_S, scrollbar, theme};
use olivin_vault::KnownVault;

use crate::named;
use crate::workspace::git::clone::{CloneDialog, CloneEvent};

/// The app icon, built into the program: `assets/app-icon-256.png`, the 256 pixel
/// picture of `assets/app-icon/`.
const APP_ICON: &[u8] = include_bytes!("../assets/app-icon-256.png");

/// The icon above the name of the app, 96 × 96 as `docs/design.md` says.
pub(crate) fn app_icon() -> Stateful<Img> {
    static ICON: LazyLock<Arc<Image>> =
        LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, APP_ICON.to_vec())));
    img(ImageSource::Image(ICON.clone()))
        .id("app-icon")
        .debug_selector(|| "app-icon".to_owned())
        .flex_none()
        .size(px(96.0))
}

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
    scroll: ScrollHandle,
    error: Option<String>,
    /// "Clone a repository", while its dialog is open.
    clone: Option<gpui::Entity<CloneDialog>>,
}

impl EventEmitter<PickerEvent> for VaultPicker {}

impl VaultPicker {
    pub fn new(vaults: Vec<KnownVault>, _cx: &mut Context<Self>) -> Self {
        let mut vaults = vaults;
        by_recent(&mut vaults);
        Self { vaults, scroll: ScrollHandle::new(), error: None, clone: None }
    }

    /// Shows one line of error text, or none.
    pub fn set_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    fn open_clone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = cx.new(CloneDialog::new);
        cx.subscribe(&dialog, |this, _, event: &CloneEvent, cx| {
            this.clone = None;
            if let CloneEvent::Done(path) = event {
                cx.emit(PickerEvent::Open(path.clone()));
            }
            cx.notify();
        })
        .detach();
        window.focus(&dialog.read(cx).focus);
        self.clone = Some(dialog);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn clone_dialog_for_test(&self) -> Option<gpui::Entity<CloneDialog>> {
        self.clone.clone()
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
        let button_hover = theme.control_hover;
        let muted = theme.text_muted;

        let mut list =
            div().id("vaults").size_full().overflow_y_scroll().track_scroll(&self.scroll).flex().flex_col().gap_1();
        if self.vaults.is_empty() {
            list = list.child(div().py_1().text_color(muted).child("No known vaults yet."));
        }
        for vault in &self.vaults {
            let name = folder_name(&vault.path);
            let path = vault.path.display().to_string();
            let open = vault.path.clone();
            list = list.child(
                named(div(), format!("vault {path}"))
                    .flex()
                    .flex_col()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .rounded(RADIUS_S)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .child(div().text_color(theme.text).child(name))
                    .child(div().text_size(FONT_UI_SMALLER).text_color(theme.text_faint).child(path))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PickerEvent::Open(open.clone())))),
            );
        }

        let clone = self.clone.clone().map(|dialog| {
            div().absolute().inset_0().flex().items_start().justify_center().pt(px(80.0)).bg(theme.scrim).child(dialog)
        });
        div()
            .relative()
            .flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.text)
            .text_size(FONT_UI_SMALL)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(280.0))
                    .h_full()
                    .p(px(8.0))
                    .bg(theme.surface)
                    .border_r_1()
                    .border_color(theme.border)
                    .child(div().relative().size_full().child(list).child(scrollbar(
                        "vault-scroll",
                        Axis::Vertical,
                        &self.scroll,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p(px(16.0))
                    .child(app_icon())
                    .child(named(div(), "app-title").text_size(px(20.0)).child("Olivine"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div().flex().flex_col().gap_1().child("Open folder as vault").child(
                                    div()
                                        .text_size(FONT_UI_SMALLER)
                                        .text_color(muted)
                                        .child("Olivine keeps the notes of a vault in the folder you pick."),
                                ),
                            )
                            .child(
                                named(div(), "open folder")
                                    .px(px(12.0))
                                    .py(px(4.0))
                                    .rounded(RADIUS_S)
                                    .bg(theme.control)
                                    .cursor_pointer()
                                    .hover(move |style| style.bg(button_hover))
                                    .child("Open")
                                    .on_click(cx.listener(|_, _, window, cx| choose_folder(window, cx))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div().flex().flex_col().gap_1().child("Clone a repository").child(
                                    div()
                                        .text_size(FONT_UI_SMALLER)
                                        .text_color(muted)
                                        .child("Olivine copies a Git repository into a new folder and opens it."),
                                ),
                            )
                            .child(
                                named(div(), "clone-repository")
                                    .px(px(12.0))
                                    .py(px(4.0))
                                    .rounded(RADIUS_S)
                                    .bg(theme.control)
                                    .cursor_pointer()
                                    .hover(move |style| style.bg(button_hover))
                                    .child("Clone")
                                    .on_click(cx.listener(|this, _, window, cx| this.open_clone(window, cx))),
                            ),
                    )
                    .children(
                        self.error
                            .as_ref()
                            .map(|error| div().text_size(FONT_UI_SMALLER).text_color(theme.error).child(error.clone())),
                    ),
            )
            .children(clone)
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

/// The files beside the crate that carry the same icon: the bundle for macOS,
/// the desktop entry for Linux, the program file for Windows.
#[cfg(test)]
mod packaging {
    use std::path::{Path, PathBuf};

    use super::APP_ICON;

    /// A path from the root of the repository, where `packaging/` is.
    fn repo(path: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)
    }

    fn read(path: &str) -> String {
        std::fs::read_to_string(repo(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    /// The text between `<string>` and `</string>` right after `<key>name</key>`.
    fn plist_value(plist: &str, name: &str) -> Option<String> {
        let after_key = plist.split(&format!("<key>{name}</key>")).nth(1)?;
        let value = after_key.split_once("<string>")?.1;
        value.split_once("</string>").map(|(value, _)| value.trim().to_owned())
    }

    #[test]
    fn the_icon_in_the_program_is_a_png() {
        assert!(APP_ICON.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]));
    }

    #[test]
    fn the_macos_bundle_names_the_program_and_the_icon() {
        let plist = read("packaging/macos/Info.plist");

        assert_eq!(plist_value(&plist, "CFBundleName").as_deref(), Some("Olivine"));
        assert_eq!(plist_value(&plist, "CFBundleDisplayName").as_deref(), Some("Olivine"));
        assert_eq!(plist_value(&plist, "CFBundleExecutable").as_deref(), Some("olivin"));
        assert_eq!(plist_value(&plist, "CFBundleIconFile").as_deref(), Some("Olivin"));
        assert_eq!(plist_value(&plist, "CFBundleIdentifier").as_deref(), Some("org.olivin.Olivin"));
        // The version of the workspace, which the crate is built with.
        assert_eq!(plist_value(&plist, "CFBundleShortVersionString").as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert!(repo("assets/app-icon/Olivin.icns").exists());
        // macOS 26 takes the icon from Assets.car by this name; the .icns is for older systems.
        assert_eq!(plist_value(&plist, "CFBundleIconName").as_deref(), Some("Olivin"));
        assert!(repo("assets/app-icon/Assets.car").exists());
        assert!(read("packaging/macos/bundle.sh").contains("assets/app-icon/Assets.car"));
    }

    #[test]
    fn the_linux_entry_names_the_icon_and_a_markdown_file() {
        let entry = read("packaging/linux/olivin.desktop");

        assert!(entry.lines().any(|line| line == "Icon=olivin"));
        assert!(entry.lines().any(|line| line.starts_with("Exec=olivin")));
        assert!(entry.lines().any(|line| line.starts_with("MimeType=") && line.contains("text/markdown")));
    }

    #[test]
    fn the_windows_icon_the_build_script_names_is_there() {
        // The same file `build.rs` gives the resource compiler.
        assert!(repo("assets/app-icon/olivin.ico").exists());
    }
}

#[cfg(test)]
mod ui_tests {
    //! The picker drawn on a real window by gpui's test support.

    use gpui::{AnyView, Bounds, Entity, Pixels, TestAppContext, VisualTestContext, point, px, size};

    use super::*;

    const WIDTH: f32 = 900.0;
    const HEIGHT: f32 = 700.0;

    fn open(cx: &mut TestAppContext) -> (Entity<VaultPicker>, &mut VisualTestContext) {
        cx.update(olivin_ui::init);
        let vaults = [KnownVault { path: PathBuf::from("/notes"), last_opened: 1 }];
        let (view, cx) = cx.add_window_view(|_, cx| VaultPicker::new(vaults.to_vec(), cx));
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        paint(&view, cx);
        (view, cx)
    }

    fn paint(view: &Entity<VaultPicker>, cx: &mut VisualTestContext) {
        cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
        cx.update(|window, _| window.refresh());
    }

    fn bounds(cx: &mut VisualTestContext, key: &str) -> Bounds<Pixels> {
        let selector: &'static str = Box::leak(key.to_owned().into_boxed_str());
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("no element called {key:?}"))
    }

    #[gpui::test]
    fn wheel_reveals_the_last_vault_and_it_opens(cx: &mut TestAppContext) {
        use gpui::{Modifiers, ScrollDelta, ScrollWheelEvent, TouchPhase};
        use std::{cell::RefCell, rc::Rc};

        let (view, cx) = open(cx);
        let opened = Rc::new(RefCell::new(None));
        cx.update(|_, app| {
            let opened = opened.clone();
            app.subscribe(&view, move |_, PickerEvent::Open(path), _| *opened.borrow_mut() = Some(path.clone()))
                .detach();
            view.update(app, |picker, cx| {
                picker.vaults =
                    (0..40).map(|i| KnownVault { path: format!("vault-{i}").into(), last_opened: 0 }).collect();
                cx.notify();
            });
        });
        paint(&view, cx);
        let area = view.read_with(cx, |picker, _| picker.scroll.bounds());
        assert!(bounds(cx, "vault vault-39").top() > area.bottom());
        cx.simulate_event(ScrollWheelEvent {
            position: area.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-10000.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
        paint(&view, cx);
        let last = bounds(cx, "vault vault-39").center();
        assert!(area.contains(&last));
        cx.simulate_click(last, Modifiers::none());
        paint(&view, cx);
        assert_eq!(opened.borrow().as_deref(), Some(Path::new("vault-39")));
    }

    fn click_at(cx: &mut VisualTestContext, key: &str) {
        let center = bounds(cx, key).center();
        cx.simulate_click(center, gpui::Modifiers::none());
    }

    #[gpui::test]
    fn clone_a_repository_opens_its_dialog_and_the_cloned_vault(cx: &mut TestAppContext) {
        use std::{cell::RefCell, process::Command, rc::Rc};

        let (view, cx) = open(cx);
        cx.update(|_, app| olivin_editor::init(app));
        let opened = Rc::new(RefCell::new(None));
        cx.update(|_, app| {
            let opened = opened.clone();
            app.subscribe(&view, move |_, PickerEvent::Open(path), _| *opened.borrow_mut() = Some(path.clone()))
                .detach();
        });
        click_at(cx, "clone-repository");
        paint(&view, cx);
        bounds(cx, "clone-dialog");
        click_at(cx, "clone-cancel");
        paint(&view, cx);
        assert!(view.read_with(cx, |picker, _| picker.clone_dialog_for_test().is_none()));

        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source ä");
        let status = Command::new("git").arg("init").arg("-q").arg("--bare").arg(&source).status().unwrap();
        assert!(status.success());
        click_at(cx, "clone-repository");
        paint(&view, cx);
        let target = dir.path().join("vault");
        for (field, text) in [("clone-url", source.to_str().unwrap()), ("clone-folder", target.to_str().unwrap())] {
            click_at(cx, field);
            cx.simulate_input(text);
        }
        click_at(cx, "clone-start");
        paint(&view, cx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while opened.borrow().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
            cx.executor().advance_clock(std::time::Duration::from_millis(100));
            cx.run_until_parked();
        }
        assert_eq!(opened.borrow().as_deref(), Some(target.as_path()));
        assert!(target.join(".git").exists());
        assert!(view.read_with(cx, |picker, _| picker.clone_dialog_for_test().is_none()));
    }

    #[gpui::test]
    fn the_icon_stands_above_the_name(cx: &mut TestAppContext) {
        let (_view, cx) = open(cx);

        let icon = bounds(cx, "app-icon");
        assert_eq!(icon.size, size(px(96.0), px(96.0)));
        let title = bounds(cx, "app-title");
        assert!(icon.bottom() <= title.top(), "{icon:?} stands above {title:?}");
    }

    #[gpui::test]
    fn the_names_the_contract_gives_still_work(cx: &mut TestAppContext) {
        let (_view, cx) = open(cx);

        assert!(cx.debug_bounds("open folder").is_some());
        assert!(cx.debug_bounds("vault /notes").is_some());
    }

    #[gpui::test]
    fn the_icon_is_a_picture_the_program_can_draw(cx: &mut TestAppContext) {
        let (_view, cx) = open(cx);
        let image = Arc::new(Image::from_bytes(ImageFormat::Png, APP_ICON.to_vec()));

        // Decoding happens off the UI thread; the second look is after it.
        cx.update(|window, app| image.clone().use_render_image(window, app));
        cx.run_until_parked();
        let drawn = cx.update(|window, app| image.clone().get_render_image(window, app));

        let size = drawn.map(|drawn| {
            let size = drawn.size(0);
            (size.width.0, size.height.0)
        });
        assert_eq!(size, Some((256, 256)));
    }
}
