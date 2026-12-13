//! PDF tabs and their reader events.

use gpui::{App, ClipboardItem, Context, Div, Entity, Window, prelude::*};
use olivin_pdf_view::PdfEvent;
use reqwest::Url;

use super::Workspace;
use super::file_view::{FileView, is_pdf};
use crate::commands::Command;

#[cfg(test)]
#[path = "pdf_tab_tests.rs"]
mod pdf_tab_tests;

pub(crate) static COMMANDS: &[Command] = &[];

impl Workspace {
    pub(super) fn pdf_actions(root: Div, _cx: &Context<Self>) -> Div {
        root
    }

    pub(super) fn pdf_settings_changed(&mut self, _cx: &mut Context<Self>) {}

    pub(super) fn connect_file(&self, view: &Entity<FileView>, _window: &mut Window, cx: &mut Context<Self>) {
        self.connect_pdf(view, cx);
    }

    fn connect_pdf(&self, view: &Entity<FileView>, cx: &mut Context<Self>) {
        if !is_pdf(&view.read(cx).path) {
            return;
        }
        view.update(cx, |file, _| file.options.use_wikilinks = self.use_wikilinks);
        let window = self.window;
        let workspace = cx.weak_entity();
        App::subscribe(cx, view, move |view, event: &PdfEvent, cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |this, cx| match event {
                    PdfEvent::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
                    PdfEvent::OpenLink { target, new_tab } => {
                        if let Some(path) = this.session.index().resolve(target, &view.read(cx).path).cloned() {
                            if *new_tab {
                                this.open_menu_tab(&path, window, cx);
                            } else {
                                this.open_path(&path, window, cx);
                            }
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
