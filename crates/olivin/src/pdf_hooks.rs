//! Live readers inside notes and previews. Only the host keeps the file view alive.

use gpui::{Context, Entity, EntityId, WeakEntity, prelude::*, px};
use olivin_core::{Link, VaultPath};
use olivin_editor::{Embed, HostView};
use olivin_pdf::links::Fragment;
use olivin_pdf_view::Highlight;

use super::file_view::{FileView, is_pdf};
use super::{TabKind, Workspace};
use crate::embeds;

#[derive(Default)]
pub(crate) struct Readers {
    hosted: Vec<Hosted>,
    /// What the app knows about each PDF it changed in this session.
    pub(super) edits: super::pdf_tab::pdf_edit::Edits,
}

struct Hosted {
    host: Option<(EntityId, usize)>,
    heading: Option<String>,
    file: WeakEntity<FileView>,
}

impl Readers {
    pub(super) fn live(&self) -> impl Iterator<Item = Entity<FileView>> + '_ {
        self.hosted.iter().filter_map(|entry| entry.file.upgrade())
    }
}

impl Workspace {
    pub(super) fn open_pdf_fragment(&mut self, path: &VaultPath, heading: Option<&str>, cx: &mut Context<Self>) {
        if let Some(heading) = heading
            && let Some(file) = self.active_pdf_file()
            && &file.read(cx).path == path
        {
            file.update(cx, |file, cx| file.open_fragment(Fragment::parse(heading), cx));
        }
    }

    pub(super) fn hosted_pdf(
        &mut self,
        path: VaultPath,
        heading: Option<&str>,
        host: Option<(EntityId, usize)>,
        cx: &mut Context<Self>,
    ) -> Entity<FileView> {
        self.pdf.hosted.retain(|entry| entry.file.upgrade().is_some());
        if host.is_some()
            && let Some(file) = self
                .pdf
                .hosted
                .iter()
                .filter(|entry| entry.host == host && entry.heading.as_deref() == heading)
                .filter_map(|entry| entry.file.upgrade())
                .find(|file| file.read(cx).path == path)
        {
            return file;
        }
        let file = cx.new(|cx| FileView::new(path, self.session.vault().root().to_owned(), cx));
        file.update(cx, |file, cx| {
            file.options.embedded = true;
            if let Some(heading) = heading {
                file.open_fragment(Fragment::parse(heading), cx);
            }
        });
        self.connect_pdf(&file, cx);
        self.pdf.hosted.push(Hosted { host, heading: heading.map(str::to_owned), file: file.downgrade() });
        file
    }

    pub(super) fn refresh_pdf_embeds(&mut self, index: usize, embeds: &mut [(Link, Embed)], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let (Some(from), TabKind::Note(editor)) = (tab.path().cloned(), &tab.kind) else { return };
        let host = editor.entity_id();
        for (ordinal, (link, answer)) in embeds.iter_mut().enumerate() {
            let Some(path) = self.session.index().resolve(link.target.trim(), &from).filter(|path| is_pdf(path)) else {
                continue;
            };
            let heading = link.heading.as_deref();
            let file = self.hosted_pdf(path.clone(), heading, Some((host, ordinal)), cx);
            *answer = Embed::View(HostView { view: file.into(), height: px(embeds::pdf_height(heading)), fit: None });
        }
    }

    pub(super) fn pdf_files(&self) -> impl Iterator<Item = Entity<FileView>> + '_ {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::File(file) if tab.path().is_some_and(is_pdf) => Some(file.clone()),
                _ => None,
            })
            .chain(self.pdf.live())
    }

    pub(super) fn refresh_pdf_highlights(&mut self, cx: &mut Context<Self>) {
        // A PDF that was renamed or moved is not this entry any more: it starts again, so that a new file with the old
        // name never gets the undo of another one.
        let entries = self.session.entries();
        self.pdf.edits.prune(|path| entries.iter().any(|entry| &entry.path == path));
        for file in self.pdf_files() {
            self.update_pdf_highlights(&file, cx);
        }
    }

    pub(super) fn update_pdf_highlights(&self, file: &Entity<FileView>, cx: &mut Context<Self>) {
        let index = self.session.index();
        let shown = file.read(cx);
        let palette = &shown.options.palette;
        let colored_only = self
            .settings
            .as_ref()
            .and_then(|(_, settings)| settings.pdf.get("colored_only"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or_default();
        let mut highlights = Vec::new();
        for source in index.backlinks(&shown.path) {
            for link in index.links(source) {
                let Some(heading) = link.heading.as_deref() else { continue };
                if index.resolve(link.target.trim(), source) != Some(&shown.path) {
                    continue;
                }
                let fragment = Fragment::parse(heading);
                if fragment.selection.is_none() && fragment.annotation.is_none() {
                    continue;
                }
                let named = fragment
                    .color
                    .as_ref()
                    .and_then(|name| palette.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)));
                if colored_only && named.is_none() {
                    continue;
                }
                let color =
                    named.or_else(|| palette.first()).and_then(|(_, hex)| color(hex)).unwrap_or([1., 0.85, 0.2]);
                highlights.push(Highlight { fragment, color, source: source.as_str().to_owned() });
            }
        }
        if shown.highlights != highlights {
            file.update(cx, |file, cx| {
                if let Some(reader) = file.pdf() {
                    reader.update(cx, |reader, cx| reader.set_highlights(highlights.clone(), cx));
                }
                file.highlights = highlights;
            });
        }
    }
}

pub(crate) fn color(hex: &str) -> Option<[f32; 3]> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = gpui::rgb(u32::from_str_radix(digits, 16).ok()?);
    Some([rgb.r, rgb.g, rgb.b])
}
