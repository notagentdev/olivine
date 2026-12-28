//! Choose the page setup before asking where to save a PDF of the open note.

use std::{io::Write, path::Path};

use gpui::{AnyElement, Context, Div, FocusHandle, FontWeight, Window, div, prelude::*, px};
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, RADIUS_L, RADIUS_S, theme};

use super::Workspace;
use crate::{named, switcher};
use pdf::{PageMargins, PageSize, PdfExportOptions};

#[path = "note_export/pdf.rs"]
mod pdf;

pub(super) struct Export {
    origin: VaultPath,
    focus: FocusHandle,
    options: PdfExportOptions,
}

#[derive(Clone, Copy)]
enum Change {
    Title(bool),
    Size(PageSize),
    Landscape(bool),
    Margins(PageMargins),
    Scale(u8),
}

impl Change {
    fn apply(self, options: &mut PdfExportOptions) {
        match self {
            Self::Title(on) => options.include_file_name_title = on,
            Self::Size(size) => options.page_size = size,
            Self::Landscape(on) => options.landscape = on,
            Self::Margins(margins) => options.margins = margins,
            Self::Scale(percent) => options.scale_percent = percent,
        }
    }

    fn selected(self, options: &PdfExportOptions) -> bool {
        match self {
            Self::Title(on) => options.include_file_name_title == on,
            Self::Size(size) => options.page_size == size,
            Self::Landscape(on) => options.landscape == on,
            Self::Margins(margins) => options.margins == margins,
            Self::Scale(percent) => options.scale_percent == percent,
        }
    }
}

fn choices(
    label: &'static str,
    id: &str,
    rows: impl IntoIterator<Item = (String, Change)>,
    options: &PdfExportOptions,
    cx: &Context<Workspace>,
) -> Div {
    let colors = theme(cx);
    let hover = colors.surface_hover;
    let buttons = rows.into_iter().map(|(name, change)| {
        let active = change.selected(options);
        named(div(), format!("export-{id}-{name}"))
            .h(px(28.))
            .px(px(8.))
            .flex()
            .items_center()
            .rounded(RADIUS_S)
            .cursor_pointer()
            .when(active, |button| button.bg(colors.accent).text_color(colors.on_accent))
            .when(!active, |button| button.bg(colors.control).hover(move |style| style.bg(hover)))
            .child(name)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(export) = &mut this.pdf_export {
                    change.apply(&mut export.options);
                    cx.notify();
                }
            }))
    });
    div().flex().gap_1().items_center().child(div().w(px(108.)).child(label)).children(buttons)
}

impl Workspace {
    pub(super) fn begin_pdf_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(origin) = self.active_note() else {
            return self.report("Open a note to export it", cx);
        };
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.pdf_export = Some(Export { origin, focus, options: PdfExportOptions::default() });
        cx.notify();
    }

    pub(super) fn pdf_export_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let export = self.pdf_export.as_ref()?;
        let options = &export.options;
        let colors = theme(cx).clone();
        let sizes = PageSize::ALL.into_iter().map(|size| (size.name().to_owned(), Change::Size(size)));
        let margins = PageMargins::ALL.into_iter().map(|size| (size.name().to_owned(), Change::Margins(size)));
        let scales = (pdf::MIN_SCALE_PERCENT..=pdf::MAX_SCALE_PERCENT)
            .rev()
            .step_by(10)
            .map(|n| (format!("{n}%"), Change::Scale(n)));
        let titles = [("Include".to_owned(), Change::Title(true)), ("Omit".to_owned(), Change::Title(false))];
        let layout =
            [("Portrait".to_owned(), Change::Landscape(false)), ("Landscape".to_owned(), Change::Landscape(true))];
        Some(
            named(div(), "note-pdf-export")
                .track_focus(&export.focus)
                .key_context(switcher::CONTEXT)
                .on_action(
                    cx.listener(|this, _: &switcher::DismissSwitcher, window, cx| this.dismiss_modal(window, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &switcher::OpenMarked, window, cx| this.choose_pdf_destination(window, cx)),
                )
                .flex()
                .flex_col()
                .gap_3()
                .w(px(550.))
                .p(px(20.))
                .bg(colors.surface)
                .text_color(colors.text)
                .text_size(FONT_UI_SMALL)
                .rounded(RADIUS_L)
                .border_1()
                .border_color(colors.border)
                .child(div().font_weight(FontWeight::BOLD).text_size(FONT_UI_MEDIUM).child("Export to PDF"))
                .child(div().text_color(colors.text_muted).truncate().child(export.origin.as_str().to_owned()))
                .child(choices("Title", "title", titles, options, cx))
                .child(choices("Paper size", "paper", sizes, options, cx))
                .child(choices("Orientation", "layout", layout, options, cx))
                .child(choices("Margins", "margins", margins, options, cx))
                .child(choices("Scale", "scale", scales, options, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .items_center()
                        .gap_2()
                        .child(
                            named(div(), "export-cancel")
                                .px(px(12.))
                                .py(px(6.))
                                .cursor_pointer()
                                .child("Cancel")
                                .on_click(cx.listener(|this, _, window, cx| this.dismiss_modal(window, cx))),
                        )
                        .child(
                            named(div(), "export-choose")
                                .px(px(12.))
                                .py(px(6.))
                                .rounded(RADIUS_S)
                                .cursor_pointer()
                                .bg(colors.accent)
                                .text_color(colors.on_accent)
                                .child("Export…")
                                .on_click(cx.listener(|this, _, window, cx| this.choose_pdf_destination(window, cx))),
                        ),
                )
                .into_any_element(),
        )
    }

    fn choose_pdf_destination(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Export { origin, mut options, .. }) = self.pdf_export.take() else { return };
        self.focus_active(window, cx);
        cx.notify();
        let Some(view) = self.open_editor(&origin) else {
            return self.report("The note is no longer open", cx);
        };
        let source = view.read(cx).text().to_owned();
        options.colors = print_colors(cx);
        let title = origin.stem().to_owned();
        let root = self.vault_root();
        let folder = origin.parent().map_or_else(|| root.to_path_buf(), |parent| parent.to_fs(root));
        let chosen = cx.prompt_for_new_path(&folder, Some(&format!("{title}.pdf")));
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let path = match chosen.await {
                Ok(Ok(Some(path))) => path,
                Ok(Err(err)) => {
                    let _ = this
                        .update(cx, |this, cx| this.report(format!("Could not choose a PDF destination: {err}"), cx));
                    return;
                }
                _ => return,
            };
            let result = executor.spawn(async move { write_export(&path, &source, &title, &options) }).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.report("PDF exported", cx),
                Err(message) => this.report(format!("Could not export PDF: {message}"), cx),
            });
        })
        .detach();
    }
}

fn write_export(path: &Path, source: &str, title: &str, options: &PdfExportOptions) -> Result<(), String> {
    if !path.extension().is_some_and(|suffix| suffix.eq_ignore_ascii_case("pdf")) {
        return Err("Choose a file with the .pdf extension".to_owned());
    }
    let folder = path.parent().ok_or("Choose a destination folder")?;
    let bytes = pdf::export_markdown(source, Some(title), options).map_err(|error| error.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(|error| error.to_string())?;
    file.write_all(&bytes).map_err(|error| error.to_string())?;
    file.persist(path).map_err(|error| error.to_string())?;
    Ok(())
}

fn print_colors(cx: &gpui::App) -> pdf::PdfColors {
    use gpui::BorrowAppContext as _;
    let enabled = cx
        .try_global::<crate::snippets::Snippets>()
        .into_iter()
        .flat_map(|snippets| snippets.list())
        .filter(|snippet| snippet.on)
        .map(|snippet| &snippet.sheet);
    colors_for(enabled)
}

/// The display theme does not affect a printed note. Read enabled sheets again
/// with print rules active and combine them in the same order as in the editor.
fn colors_for<'a>(sheets: impl Iterator<Item = &'a olivin_ui::css::Sheet>) -> pdf::PdfColors {
    use olivin_ui::css::{Node, Note};
    let light = olivin_ui::Theme::light();
    let mut colors = pdf::PdfColors::default();
    let Some(note) = sheets.map(|sheet| Note::read(sheet, &light, true)).reduce(|mut note, next| {
        note.merge(&next);
        note
    }) else {
        return colors;
    };
    let root = Node::new("body").class("theme-light");
    let page = Node::new("div").classes(&["markdown-preview-view", "markdown-rendered"]);
    let body = note.style(std::slice::from_ref(&root));
    let paper = note.style(&[root.clone(), page.clone()]);
    let style = |tag| {
        note.style(&[root.clone(), page.clone(), Node::new("div").class("markdown-preview-sizer"), Node::new(tag)])
    };
    let replace = |target: &mut pdf::Rgb, value: Option<gpui::Hsla>| {
        if let Some(color) = value {
            let rgba = color.to_rgb();
            let blend = |new: f32, old: f32| new * rgba.a + old * (1. - rgba.a);
            *target = pdf::Rgb::new(blend(rgba.r, target.red), blend(rgba.g, target.green), blend(rgba.b, target.blue));
        }
    };
    replace(&mut colors.page_background, paper.background.or(body.background));
    let inherited = paper.colour.or(body.colour);
    replace(&mut colors.text, style("p").colour.or(inherited));
    replace(&mut colors.heading, style("h1").colour.or(inherited));
    replace(&mut colors.link, style("a").colour);
    replace(&mut colors.code, style("code").colour.or(style("pre").colour));
    replace(&mut colors.code_background, style("pre").background.or(style("code").background));
    replace(&mut colors.rule, style("hr").colour);
    replace(&mut colors.quote, style("blockquote").colour);
    colors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::Launch;
    use crate::ui_tests::{Fixture, click, opening, repaint, start, text, workspace};
    use gpui::{TestAppContext, px, size};

    #[test]
    fn print_colors_follow_the_enabled_sheets_in_order() {
        use olivin_ui::css::parse::parse;
        let one = parse("h1 {color:#0000ff} @media print {p {color:#008000}}");
        let two = parse("@media print {h1 {color:#ff0000}}");
        let colors = colors_for([&one, &two].into_iter());
        assert!(colors.heading.red > 0.99 && colors.heading.blue < 0.01);
        assert!((colors.text.green - 128. / 255.).abs() < 0.01);
        let plain = colors_for(std::iter::empty());
        assert!(plain.page_background.red > 0.9 && plain.text.red < 0.3);
    }

    #[gpui::test]
    fn pdf_export_from_the_palette_uses_the_chosen_page_and_leaves_the_note_intact(cx: &mut TestAppContext) {
        let source = "# First\n\nGrüße aus Köln\n";
        let fixture = Fixture::new(&[("Letter.md", source)]);
        let launch = Launch { open: vec!["Letter.md".into()], ..opening(&fixture) };
        let (root, cx) = start(cx, &fixture, launch);
        cx.simulate_resize(size(px(1200.), px(840.)));
        let ws = workspace(cx, &root);
        cx.simulate_keystrokes("secondary-p");
        cx.simulate_input("Export to PDF");
        repaint(cx);
        cx.simulate_keystrokes("enter");
        repaint(cx);
        assert!(!cx.did_prompt_for_new_path());
        for selector in [
            "export-title-Include",
            "export-paper-Letter",
            "export-layout-Landscape",
            "export-margins-Minimal",
            "export-scale-80%",
        ] {
            click(cx, selector);
            repaint(cx);
        }
        ws.read_with(cx, |ws, _| {
            let options = &ws.pdf_export.as_ref().unwrap().options;
            assert!(options.include_file_name_title && options.landscape);
            assert_eq!(options.page_size, PageSize::Letter);
            assert_eq!(options.margins, PageMargins::Minimal);
            assert_eq!(options.scale_percent, 80);
        });
        click(cx, "export-choose");
        assert!(cx.did_prompt_for_new_path());
        let target = fixture.dir.path().join("Letter.pdf");
        let chosen = target.clone();
        cx.simulate_new_path_selection(move |_| Some(chosen));
        repaint(cx);
        let document = lopdf::Document::load(&target).unwrap();
        assert_eq!(document.get_pages().len(), 1);
        assert_eq!(text(cx, &ws).as_deref(), Some(source));
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("Letter.md")).unwrap(), source);
    }

    #[gpui::test]
    fn pdf_export_from_the_note_menu_handles_cancel_escape_and_a_dismissed_save_picker(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&[("Note.md", "Hello")]);
        let launch = Launch { open: vec!["Note.md".into()], ..opening(&fixture) };
        let (root, cx) = start(cx, &fixture, launch);
        cx.simulate_resize(size(px(1200.), px(920.)));
        let ws = workspace(cx, &root);
        for button in ["export-cancel", "escape", "enter"] {
            click(cx, "note-menu");
            repaint(cx);
            click(cx, "note-menu-file:export-pdf");
            repaint(cx);
            assert!(ws.read_with(cx, |ws, _| ws.pdf_export.is_some()));
            if button == "export-cancel" {
                click(cx, button)
            } else {
                cx.simulate_keystrokes(button)
            }
            repaint(cx);
            assert!(ws.read_with(cx, |ws, _| ws.pdf_export.is_none()));
            assert_eq!(cx.did_prompt_for_new_path(), button == "enter");
        }
        cx.simulate_new_path_selection(|_| None);
        repaint(cx);
        assert!(!fixture.dir.path().join("Note.pdf").exists());
    }

    #[test]
    fn export_cannot_replace_the_source_note() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Draft.md");
        std::fs::write(&path, "source").unwrap();
        assert!(write_export(&path, "other", "Draft", &PdfExportOptions::default()).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "source");
    }
}
