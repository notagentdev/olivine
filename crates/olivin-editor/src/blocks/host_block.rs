//! Places app-owned views without making them descendants of the editor's key handlers.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{AnyElement, AnyView, Bounds, Context, ElementId, Pixels, div, px, size};
use olivin_markdown::syntax::{Line, LineKind, Syntax};

use super::{Caret, Own, code};
use crate::passage::{self, LayerItem};
use crate::{Editor, EditorEvent, Mode};

/// A view of the host and the height it gets in the note.
#[derive(Clone, Debug, PartialEq)]
pub struct HostView {
    pub view: AnyView,
    pub height: Pixels,
}

/// A fenced code block the host draws.
///
/// `text` and `range` are the lines between the two fences, without the line break before the closing fence.
/// An empty block has an empty range at the start of its closing fence: a text written there ends with a line break.
#[derive(Clone, Debug, PartialEq)]
pub struct HostBlock {
    pub language: String,
    pub text: String,
    pub range: Range<usize>,
}

pub(crate) struct Block {
    source: HostBlock,
    fences: Range<usize>,
}

#[derive(Default)]
pub(crate) struct State {
    languages: Vec<String>,
    blocks: Vec<Block>,
    views: Vec<Option<HostView>>,
}

pub(crate) fn scan(syntax: &Syntax, text: &str, languages: &[String]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut rows = syntax.lines.iter().peekable();
    let language = |row: &Line| code::language(syntax, row, text.get(row.range.clone())?);
    while let Some(open) = rows.next() {
        if open.kind != LineKind::Fence {
            continue;
        }
        let Some(name) = language(open).filter(|name| languages.iter().any(|lang| lang.eq_ignore_ascii_case(name)))
        else {
            continue;
        };
        let Some(first) = rows.peek() else { break };
        let start = first.range.start;
        let mut end = start;
        while let Some(row) = rows.next_if(|row| row.kind == LineKind::Code) {
            end = row.range.end;
        }
        let Some(close) = rows.next_if(|row| row.kind == LineKind::Fence && language(row).is_none()) else { continue };
        if let Some(body) = text.get(start..end) {
            blocks.push(Block {
                source: HostBlock { language: name.into(), text: body.into(), range: start..end },
                fences: open.range.start..close.range.end,
            });
        }
    }
    blocks
}

impl State {
    pub(crate) fn replace_blocks(&mut self, blocks: Vec<Block>) -> bool {
        let changed = self.blocks.len() != blocks.len()
            || self
                .blocks
                .iter()
                .zip(&blocks)
                .any(|(old, new)| old.source.language != new.source.language || old.source.text != new.source.text);
        self.blocks = blocks;
        if changed {
            self.views.clear();
        }
        changed
    }

    /// `Some(None)` also takes precedence over a built-in renderer: the host
    /// registered this language but the block still shows as code.
    pub(crate) fn own(&self, start: usize, mode: Mode, caret: &Caret<'_>) -> Option<Option<Own>> {
        if mode == Mode::Source || self.blocks.is_empty() {
            return None;
        }
        let index = self.blocks.partition_point(|block| block.fences.end < start);
        let block = self.blocks.get(index).filter(|block| block.fences.start <= start)?;
        Some(
            self.views.get(index).and_then(Option::as_ref).filter(|_| !caret.touches(&block.fences)).map(|view| Own {
                height: if start == block.fences.start { view.height } else { px(0.) },
                instead: true,
            }),
        )
    }

    fn view_at(&self, start: usize) -> Option<(usize, HostView)> {
        let index = self.blocks.binary_search_by_key(&start, |block| block.fences.start).ok()?;
        Some((index, self.views.get(index)?.clone()?))
    }
}

impl Editor {
    /// The languages of the fenced code blocks the host draws, compared without case. None at first.
    pub fn set_host_languages(&mut self, languages: Vec<String>, cx: &mut Context<Self>) {
        if self.is_input() || self.passages.is_child() {
            return;
        }
        self.state.borrow_mut().host.languages = languages;
        self.host_blocks_changed(cx);
        cx.notify();
    }

    /// The blocks of these languages in text order, with their body text and its byte range.
    pub fn host_blocks(&self) -> Vec<HostBlock> {
        self.state.borrow().host.blocks.iter().map(|block| block.source.clone()).collect()
    }

    /// One answer for each block of [`Editor::host_blocks`], in its order. `None` leaves it as code.
    pub fn set_host_views(&mut self, views: Vec<Option<HostView>>, cx: &mut Context<Self>) {
        if self.is_input() || self.passages.is_child() {
            return;
        }
        self.state.borrow_mut().host.views = views;
        cx.notify();
    }

    pub(crate) fn refresh_host_blocks(&self) -> bool {
        let mut state = self.state.borrow_mut();
        let host = &mut state.host;
        let blocks = if host.languages.is_empty() {
            Vec::new()
        } else {
            self.layout.borrow_mut().scan_host_blocks(self.text(), &host.languages)
        };
        host.replace_blocks(blocks)
    }

    pub(crate) fn host_blocks_changed(&self, cx: &mut Context<Self>) {
        if self.refresh_host_blocks() {
            cx.emit(EditorEvent::HostBlocksChanged);
        }
    }

    /// Draws a host view above the first line, inside the scrolling text column.
    /// `None` removes the view and its height.
    pub fn set_lead(&mut self, lead: Option<HostView>, cx: &mut Context<Self>) {
        if self.lead != lead {
            self.layout.borrow_mut().set_lead_height(lead.as_ref().map_or(px(0.), |view| view.height));
            self.lead = lead;
            cx.notify();
        }
    }

    pub(crate) fn host_view_layer(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let state = self.state.borrow();
        let has_blocks =
            self.mode != Mode::Source && (state.embed.has_views() || state.host.views.iter().any(Option::is_some));
        if self.lead.is_none() && !has_blocks {
            return None;
        }
        let entity = cx.entity();
        Some(passage::layer(move |bounds, window, cx| {
            let viewport = bounds.intersect(&window.content_mask().bounds);
            let views = entity.read(cx).host_view_slots(viewport, has_blocks);
            views
                .into_iter()
                .map(|(id, view, slot)| {
                    let is_lead = id == ElementId::from("editor-lead");
                    let element = div()
                        .id(id)
                        .size_full()
                        .grid()
                        .grid_cols(1)
                        .grid_rows(1)
                        .when(is_lead, |element| element.block_mouse_except_scroll())
                        .when(!is_lead, |element| element.occlude())
                        .child(view.view);
                    let clip = slot.intersect(&viewport);
                    LayerItem::prepaint_clipped(element.into_any_element(), slot, clip, window, cx)
                })
                .collect()
        }))
    }

    fn host_view_slots(
        &self,
        viewport: Bounds<Pixels>,
        has_blocks: bool,
    ) -> Vec<(ElementId, HostView, Bounds<Pixels>)> {
        let column = self.column.get();
        let origin = self.text_origin(column);
        let mut views = Vec::new();
        if let Some(lead) = &self.lead {
            let slot = Bounds::new(origin, size(column.size.width, lead.height));
            if slot.intersects(&viewport) {
                views.push(("editor-lead".into(), lead.clone(), slot));
            }
        }
        if !has_blocks {
            return views;
        }
        let layout = self.layout.borrow();
        let state = self.state.borrow();
        if state.embed.has_views() {
            views.extend(layout.embed_slots(origin, viewport, None).into_iter().filter_map(|(start, slot)| {
                let (view, bounds) = state.embed.view_at(start, slot)?;
                bounds.intersects(&viewport).then_some((("embed-host-view", start).into(), view, bounds))
            }));
        }
        views.extend(layout.host_slots(origin, viewport).into_iter().filter_map(|(start, slot)| {
            let (index, view) = state.host.view_at(start)?;
            Some((("fence-host-view", index).into(), view, slot))
        }));
        views
    }
}

#[cfg(test)]
#[path = "host_block_tests.rs"]
mod host_block_tests;
