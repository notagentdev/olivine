//! PDF tabs and their reader events.

use gpui::{App, ClipboardItem, Context, Div, Entity, Window, prelude::*};
use olivin_pdf_view::{Options, PdfEvent};
use reqwest::Url;
use serde_json::Value;

use super::file_view::{FileView, is_pdf};
use super::{TabKind, Workspace};
use crate::commands::Command;

#[cfg(test)]
#[path = "pdf_tab_tests.rs"]
mod pdf_tab_tests;

pub(crate) static COMMANDS: &[Command] = &[];

pub(crate) const DEFAULT_PALETTE: &str = "Yellow=#FFDC42, Red=#FF6060, Green=#50CE80, Blue=#6699FF";

/// The first name is the default color of unmarked passages.
pub(crate) fn palette(text: &str) -> Option<Vec<(String, String)>> {
    let mut entries = Vec::new();
    for entry in text.split(',') {
        let (name, hex) = entry.split_once('=')?;
        let (name, hex) = (name.trim(), hex.trim());
        if name.is_empty()
            || name.contains(['&', '#', '|'])
            || entries.iter().any(|(key, _): &(String, String)| key.eq_ignore_ascii_case(name))
        {
            return None;
        }
        super::pdf_hooks::color(hex)?;
        entries.push((name.to_owned(), hex.to_owned()));
    }
    Some(entries)
}

impl Workspace {
    pub(super) fn active_pdf_file(&self) -> Option<&Entity<FileView>> {
        let tab = self.tabs.get(self.active?)?;
        let TabKind::File(file) = &tab.kind else { return None };
        is_pdf(tab.path()?).then_some(file)
    }

    pub(super) fn pdf_actions(root: Div, _cx: &Context<Self>) -> Div {
        root
    }

    fn configure_pdf(&self, view: &Entity<FileView>, cx: &mut Context<Self>) {
        let get = |key: &str| self.settings.as_ref().and_then(|(_, settings)| settings.pdf.get(key));
        let flag = |key| get(key).and_then(Value::as_bool).unwrap_or_default();
        let options = Options {
            use_wikilinks: self.use_wikilinks,
            embedded: view.read(cx).options.embedded,
            adapt_to_theme: flag("adapt_to_theme"),
            highlight_all: flag("highlight_all"),
            palette: get("palette")
                .and_then(Value::as_str)
                .and_then(palette)
                .or_else(|| palette(DEFAULT_PALETTE))
                .unwrap_or_default(),
        };
        view.update(cx, |file, cx| {
            if let Some(reader) = file.pdf() {
                reader.update(cx, |reader, cx| reader.set_options(options.clone(), cx));
            }
            file.options = options;
        });
        self.update_pdf_highlights(view, cx);
    }

    pub(super) fn pdf_settings_changed(&mut self, cx: &mut Context<Self>) {
        for file in self.pdf_files() {
            self.configure_pdf(&file, cx);
        }
    }

    pub(super) fn connect_file(&self, view: &Entity<FileView>, _window: &mut Window, cx: &mut Context<Self>) {
        self.connect_pdf(view, cx);
    }

    pub(super) fn connect_pdf(&self, view: &Entity<FileView>, cx: &mut Context<Self>) {
        if !is_pdf(&view.read(cx).path) {
            return;
        }
        self.configure_pdf(view, cx);
        let window = self.window;
        let workspace = cx.weak_entity();
        App::subscribe(cx, view, move |view, event: &PdfEvent, cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |this, cx| match event {
                    PdfEvent::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
                    PdfEvent::OpenLink { target, new_tab } => {
                        let (target, heading) =
                            target.split_once('#').map_or((target.as_str(), None), |(path, part)| (path, Some(part)));
                        if let Some(path) = this.session.index().resolve(target, &view.read(cx).path).cloned() {
                            if *new_tab {
                                this.open_menu_tab(&path, window, cx);
                            } else {
                                this.open_path(&path, window, cx);
                            }
                            this.open_pdf_fragment(&path, heading, cx);
                        }
                    }
                    PdfEvent::OpenExternal(url) => {
                        if Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https" | "mailto")) {
                            this.open_note_url(url, window, cx);
                        }
                    }
                    PdfEvent::PositionChanged(position) => view.update(cx, |file, _| file.position = Some(*position)),
                    PdfEvent::OpenInDefaultApp => view.update(cx, FileView::open_default),
                });
            });
        })
        .detach();
    }
}
