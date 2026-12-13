//! PDF tabs and their reader events.

use gpui::{App, ClipboardItem, Context, Div, Entity, Window, prelude::*};
use olivin_core::VaultPath;
use olivin_pdf::links::Fragment;
use olivin_pdf_view::PdfEvent;
use reqwest::Url;

use super::file_view::{FileView, is_pdf};
use super::{TabKind, Workspace};
use crate::commands::Command;

#[cfg(test)]
#[path = "pdf_tab_tests.rs"]
mod pdf_tab_tests;

pub(crate) static COMMANDS: &[Command] = &[];

impl Workspace {
    fn active_pdf_file(&self) -> Option<&Entity<FileView>> {
        let tab = self.tabs.get(self.active?)?;
        let TabKind::File(file) = &tab.kind else { return None };
        is_pdf(tab.path()?).then_some(file)
    }

    pub(super) fn open_pdf_fragment(&self, path: &VaultPath, heading: Option<&str>, cx: &mut Context<Self>) {
        if let Some(heading) = heading
            && let Some(file) = self.active_pdf_file()
            && &file.read(cx).path == path
        {
            file.update(cx, |file, cx| file.open_fragment(Fragment::parse(heading), cx));
        }
    }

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
