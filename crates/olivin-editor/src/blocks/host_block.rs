//! Places app-owned views without making them descendants of the editor's key handlers.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{AnyElement, AnyView, AvailableSpace, Bounds, Context, ElementId, Pixels, div, px, size};
use olivin_markdown::syntax::{Line, LineKind, Syntax};

use super::{Caret, Own, code};
use crate::passage::{self, LayerItem};
use crate::{Editor, EditorEvent, Mode};

/// A view of the host and the height it gets in the note.
#[derive(Clone, Debug, PartialEq)]
pub struct HostView {
    pub view: AnyView,
    pub height: Pixels,
    /// The view is as high as its content, and at least this high; `height` holds until it was drawn once.
    pub fit: Option<Pixels>,
}

impl HostView {
    /// Starts with the height the view in this place had, so a new answer does not move the text.
    pub(crate) fn keep_height(&mut self, old: Option<&Self>) {
        if let Some(old) = old
            && self.fit.is_some()
            && old.fit.is_some()
        {
            self.height = old.height;
        }
    }

    /// Whether `height`, the height of the content, changes the height of this view.
    pub(crate) fn measured(&mut self, height: Pixels) -> bool {
        let Some(least) = self.fit else { return false };
        let height = height.max(least).ceil();
        let changed = self.height != height;
        self.height = height;
        changed
    }
}

/// Where the editor draws a view of the host.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Lead,
    /// The embed of the line that starts here.
    Embed(usize),
    /// The block with this index.
    Fence(usize),
}

impl Place {
    fn id(self) -> ElementId {
        match self {
            Self::Lead => "editor-lead".into(),
            Self::Embed(start) => ("embed-host-view", start).into(),
            Self::Fence(index) => ("fence-host-view", index).into(),
        }
    }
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
    /// The last answers, also while the blocks wait for new ones: their heights are kept.
    heights: Vec<Option<HostView>>,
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
    pub fn set_host_views(&mut self, mut views: Vec<Option<HostView>>, cx: &mut Context<Self>) {
        if self.is_input() || self.passages.is_child() {
            return;
        }
        let host = &mut self.state.borrow_mut().host;
        for (view, old) in views.iter_mut().zip(&host.heights) {
            if let Some(view) = view {
                view.keep_height(old.as_ref());
            }
        }
        host.heights.clone_from(&views);
        host.views = views;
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
            let mut changed = false;
            let items = views
                .into_iter()
                .map(|(place, view, slot)| {
                    let fit = view.fit.is_some();
                    // The wheel over a view that shows all of its content scrolls the note.
                    let scrolls = fit || place == Place::Lead;
                    let element = div()
                        .id(place.id())
                        .size_full()
                        .map(
                            |element| {
                                if fit { element.flex().flex_col() } else { element.grid().grid_cols(1).grid_rows(1) }
                            },
                        )
                        .when(scrolls, |element| element.block_mouse_except_scroll())
                        .when(!scrolls, |element| element.occlude())
                        .child(view.view);
                    let mut element = element.into_any_element();
                    if fit {
                        let space = size(AvailableSpace::Definite(slot.size.width), AvailableSpace::MinContent);
                        let height = element.layout_as_root(space, window, cx).height;
                        changed |= entity.read(cx).host_view_measured(place, height);
                    }
                    let clip = slot.intersect(&viewport);
                    LayerItem::prepaint_clipped(element, slot, clip, window, cx)
                })
                .collect();
            if changed {
                let entity = entity.clone();
                window.defer(cx, move |_, cx| entity.update(cx, |_, cx| cx.notify()));
            }
            items
        }))
    }

    /// Keeps the height the content of a view needs. Whether it is another one than before.
    fn host_view_measured(&self, place: Place, height: Pixels) -> bool {
        let mut state = self.state.borrow_mut();
        match place {
            Place::Lead => false,
            Place::Embed(start) => state.embed.view_measured(start, height),
            Place::Fence(index) => {
                let host = &mut state.host;
                let Some(Some(view)) = host.views.get_mut(index) else { return false };
                let changed = view.measured(height);
                if let Some(kept) = host.heights.get_mut(index) {
                    *kept = Some(view.clone());
                }
                changed
            }
        }
    }

    fn host_view_slots(&self, viewport: Bounds<Pixels>, has_blocks: bool) -> Vec<(Place, HostView, Bounds<Pixels>)> {
        let column = self.column.get();
        let origin = self.text_origin(column);
        let mut views = Vec::new();
        if let Some(lead) = &self.lead {
            let slot = Bounds::new(origin, size(column.size.width, lead.height));
            if slot.intersects(&viewport) {
                views.push((Place::Lead, lead.clone(), slot));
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
                bounds.intersects(&viewport).then_some((Place::Embed(start), view, bounds))
            }));
        }
        views.extend(layout.host_slots(origin, viewport).into_iter().filter_map(|(start, slot)| {
            let (index, view) = state.host.view_at(start)?;
            Some((Place::Fence(index), view, slot))
        }));
        views
    }
}

#[cfg(test)]
#[path = "host_block_tests.rs"]
mod host_block_tests;
