//! Unlinked mentions are searched only while their section is on screen.

use std::ops::Range;
use std::rc::Rc;
#[cfg(test)]
use std::time::{Duration, Instant};

use gpui::{Context, Window};
use olivin_core::VaultPath;
use olivin_index::LineHit;

use super::{PanelKind, Workspace};
use crate::embeds::Part;
use crate::links::LinksPanelEvent;

const LIMIT: usize = 200;
const STALE: &str = "The note changed: search again";

#[derive(Default)]
pub(super) struct Unlinked {
    target: Option<VaultPath>,
    job: u64,
    #[cfg(test)]
    delay: Duration,
    #[cfg(test)]
    timing: Option<(Duration, Duration)>,
}

impl Workspace {
    pub(super) fn refresh_unlinked(&mut self, changed: bool, cx: &mut Context<Self>) {
        #[cfg(test)]
        let started = Instant::now();
        let target = if self.panel_shown(PanelKind::Links) && !self.links.read(cx).unlinked_folded() {
            self.panel_note().and_then(super::Tab::path).cloned()
        } else {
            None
        };
        if self.unlinked.target == target && (!changed || target.is_none()) {
            return;
        }
        self.unlinked.target.clone_from(&target);
        self.links.update(cx, |panel, cx| panel.reset_unlinked(target.is_some(), cx));
        #[cfg(test)]
        {
            self.unlinked.timing = None;
        }
        let Some(target) = target else { return };
        self.unlinked.job += 1;
        let job = self.unlinked.job;
        let links = self.session.index();
        let title = links.title(&target).unwrap_or_else(|| target.stem()).to_owned();
        let aliases = links.aliases(&target).to_vec();
        let index = self.session.visible_search_index();
        let of = target.clone();
        #[cfg(test)]
        let delay = std::mem::take(&mut self.unlinked.delay);
        #[cfg(test)]
        let before_spawn = started.elapsed();
        cx.spawn(async move |this, cx| {
            let results = cx
                .background_executor()
                .spawn(async move {
                    let names: Vec<_> =
                        std::iter::once(title.as_str()).chain(aliases.iter().map(String::as_str)).collect();
                    index.unlinked_mentions(&names, &of, LIMIT)
                })
                .await;
            #[cfg(test)]
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            this.update(cx, |this, cx| {
                if this.unlinked.job != job || this.unlinked.target.as_ref() != Some(&target) {
                    return;
                }
                #[cfg(test)]
                let resumed = Instant::now();
                this.links.update(cx, |panel, cx| panel.set_unlinked_results(results, cx));
                #[cfg(test)]
                {
                    this.unlinked.timing = Some((started.elapsed(), before_spawn + resumed.elapsed()));
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn links_event(&mut self, event: &LinksPanelEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            LinksPanelEvent::Open(path) => self.open_path(path, window, cx),
            LinksPanelEvent::ToggleUnlinked => self.refresh_unlinked(false, cx),
            LinksPanelEvent::OpenUnlinked(path, hit) => {
                if !self.links.read(cx).has_unlinked_hit(path, hit) {
                    return;
                }
                self.open_path(path, window, cx);
                if let Ok(source) = self.note_text(path, cx)
                    && let Some(range) = mention_range(&source, hit)
                {
                    self.move_caret(path, range.start, window, cx);
                }
            }
            LinksPanelEvent::LinkUnlinked(path, hit) => self.link_unlinked(path, hit, cx),
        }
    }

    fn link_unlinked(&mut self, path: &VaultPath, hit: &Rc<LineHit>, cx: &mut Context<Self>) {
        let Some(target) = self.unlinked.target.as_ref().filter(|_| self.links.read(cx).has_unlinked_hit(path, hit))
        else {
            return self.report(STALE, cx);
        };
        let Ok(source) = self.note_text(path, cx) else { return self.report(STALE, cx) };
        let Some(range) = mention_range(&source, hit) else { return self.report(STALE, cx) };
        let Some(mention) = source.get(range.clone()) else { return self.report(STALE, cx) };
        let index = self.session.index();
        let mut link = self.new_link();
        if !self.use_wikilinks || mention != index.link_text_as(target, path, link.format) {
            link.alias = Some(mention);
        }
        let link = index.link_markup(target, path, &link);
        let added = link.len() - range.len();
        if self.replace_passage(path, source, &Part::new(range), &link, cx).is_some() {
            self.links.update(cx, |panel, cx| panel.remove_unlinked_hit(path, hit, added, cx));
        }
    }

    #[cfg(test)]
    pub(crate) fn unlinked_jobs_for_test(&self) -> u64 {
        self.unlinked.job
    }

    #[cfg(test)]
    pub(crate) fn delay_next_unlinked_for_test(&mut self, delay: Duration) {
        self.unlinked.delay = delay;
    }

    #[cfg(test)]
    pub(crate) fn unlinked_timing_for_test(&self) -> Option<(Duration, Duration)> {
        self.unlinked.timing
    }
}

fn mention_range(source: &str, hit: &LineHit) -> Option<Range<usize>> {
    let offset = hit.offset;
    if offset != 0 && source.as_bytes().get(offset - 1) != Some(&b'\n') {
        return None;
    }
    let line = source.get(offset..)?.split('\n').next()?;
    let matched = hit.matches.first()?;
    let mention = hit.text.get(matched.clone()).filter(|text| !text.is_empty())?;
    let start = line.find(&hit.text)?;
    // shortcut: the hit has no snippet offset; if the snippet repeats, reject it until the index supplies one.
    if line.get(start + hit.text.chars().next()?.len_utf8()..)?.contains(&hit.text) {
        return None;
    }
    let range = offset + start + matched.start..offset + start + matched.end;
    (source.get(range.clone())? == mention).then_some(range)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mention_needs_a_current_line_start_and_an_unambiguous_snippet() {
        let hit = LineHit { line: 1, offset: 2, text: "é".into(), matches: std::iter::once(0..2).collect() };
        assert_eq!(mention_range("x\né", &hit), Some(2..4));
        assert_eq!(mention_range("xxé", &hit), None);
        assert_eq!(mention_range("x\néé", &hit), None);
    }
}
