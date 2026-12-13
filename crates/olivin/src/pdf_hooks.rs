//! Live readers inside notes and previews. Only the host keeps the file view alive.

use gpui::{Context, Entity, EntityId, WeakEntity, prelude::*, px};
use olivin_core::{Link, VaultPath};
use olivin_editor::{Embed, HostView};
use olivin_pdf::links::Fragment;

use super::file_view::{FileView, is_pdf};
use super::{TabKind, Workspace};
use crate::embeds;

#[derive(Default)]
pub(crate) struct Readers(Vec<Hosted>);

struct Hosted {
    host: Option<(EntityId, usize)>,
    heading: Option<String>,
    file: WeakEntity<FileView>,
}

impl Readers {
    pub(super) fn live(&self) -> impl Iterator<Item = Entity<FileView>> + '_ {
        self.0.iter().filter_map(|entry| entry.file.upgrade())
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
        self.pdf.0.retain(|entry| entry.file.upgrade().is_some());
        if host.is_some()
            && let Some(file) = self
                .pdf
                .0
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
        self.pdf.0.push(Hosted { host, heading: heading.map(str::to_owned), file: file.downgrade() });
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
            *answer = Embed::View(HostView { view: file.into(), height: px(embeds::pdf_height(heading)) });
        }
    }

    pub(super) fn refresh_pdf_highlights(&mut self, _cx: &mut Context<Self>) {}
}
