//! A viewport-owned child editor, and the linked mentions below the host text.

use std::collections::{HashMap, HashSet};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ContentMask, Context, CursorStyle, Entity, FocusHandle, FontWeight, KeyBinding,
    MouseButton, Pixels, Subscription, Window, actions, canvas, div, point, px, size,
};
use olivin_core::{Link, VaultPath};
use olivin_ui::{FONT_TEXT, FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_S, icon, theme};

use crate::layout::{LINE_SPACING, PADDING, Viewport};
use crate::{Editor, EditorEvent, HoveredLink, Mode, TableWidths};

actions!(passage, [EscapePassage]);

pub(crate) fn bindings() -> Vec<KeyBinding> {
    let mut keys = crate::bindings("Passage");
    keys.push(KeyBinding::new("escape", EscapePassage, Some("Passage")));
    keys
}

/// The passage in which a link was followed.
#[derive(Clone, Debug, PartialEq)]
pub enum PassageSource {
    Embed(Link),
    /// A passage several notes deep, identified by its resolved source in the vault.
    Nested(VaultPath),
    Mention(String),
}

/// One block of another note that links to this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    /// The app's name for the block, returned in events.
    pub id: String,
    /// The display name of its note. Consecutive mentions of a source form a group.
    pub source: String,
    /// Its ancestor blocks, outermost first.
    pub crumbs: Vec<String>,
    /// The Markdown of the block.
    pub text: String,
}

/// A child and its event connection, kept only while visible or focused.
pub(crate) struct Live {
    pub(crate) view: Entity<Editor>,
    pub(crate) focus: FocusHandle,
    source: PassageSource,
    _events: Subscription,
}

impl Live {
    pub(crate) fn new(
        host: &Editor,
        text: String,
        source: PassageSource,
        changed: impl Fn(&mut Editor, String, &mut Context<Editor>) + 'static,
        cx: &mut Context<Editor>,
    ) -> Self {
        let view = cx.new(|cx| {
            let mut editor = Editor::new(text, cx);
            editor.code_font.clone_from(&host.code_font);
            editor.tab_width = host.tab_width;
            editor.html_paste.clone_from(&host.html_paste);
            editor.strict_line_breaks = host.strict_line_breaks;
            editor.passages.parent = Some(host.focus_handle.clone());
            editor.state.borrow_mut().embed.set_nested(true);
            editor.mode = host.mode;
            editor.state.borrow_mut().table.widths = host.passages.widths_of(&source);
            editor
        });
        let told = source.clone();
        let focus = view.read(cx).focus_handle.clone();
        if matches!(source, PassageSource::Embed(_)) {
            let text = view.read(cx).text();
            if host.passages.is_child() || text.contains("![") || text.contains('<') {
                cx.emit(EditorEvent::PassageEmbedsChanged);
            }
        }
        let events = cx.subscribe(&view, move |host, view, event: &EditorEvent, cx| {
            let origin = || {
                if host.passages.is_child()
                    && let Some(path) = &view.read(cx).passages.origin
                {
                    return PassageSource::Nested(path.clone());
                }
                source.clone()
            };
            match event {
                EditorEvent::Changed => changed(host, view.read(cx).text().to_owned(), cx),
                EditorEvent::EmbedsChanged => cx.emit(EditorEvent::PassageEmbedsChanged),
                EditorEvent::EmbedEdited { link, text } => {
                    if let Some(from) = view.read(cx).passages.origin.clone() {
                        cx.emit(EditorEvent::NestedEmbedEdited { from, link: link.clone(), text: text.clone() });
                    }
                }
                EditorEvent::TableWidths(widths) => {
                    let from = origin();
                    host.passages.keep_widths(&source, widths.clone());
                    cx.emit(EditorEvent::TableWidthsFrom { widths: widths.clone(), from });
                }
                EditorEvent::OpenLink(link) => {
                    cx.emit(EditorEvent::OpenLinkFrom { link: link.clone(), from: origin() });
                }
                EditorEvent::LinkHovered(hovered) => {
                    cx.emit(EditorEvent::LinkHovered(
                        hovered
                            .clone()
                            .map(|hovered| HoveredLink { from: hovered.from.or_else(|| Some(origin())), ..hovered }),
                    ));
                }
                EditorEvent::SaveRequested
                | EditorEvent::OpenUrl(_)
                | EditorEvent::OpenLinkFrom { .. }
                | EditorEvent::PassageEmbedsChanged
                | EditorEvent::NestedEmbedEdited { .. }
                | EditorEvent::TableWidthsFrom { .. }
                | EditorEvent::OpenPicture(_)
                | EditorEvent::LoadWebPicture { .. } => cx.emit(event.clone()),
                _ => {}
            }
        });
        Self { view, focus, source: told, _events: events }
    }

    pub(crate) fn set_text(&self, text: &str, cx: &mut App) {
        if self.view.read(cx).text() != text {
            self.view.update(cx, |editor, cx| {
                let caret = editor.buffer.cursor();
                editor.set_text(text.to_owned(), cx);
                editor.move_to(caret, cx);
            });
        }
    }

    fn take_widths(&self, passages: &State, cx: &mut App) {
        let widths = passages.widths_of(&self.source);
        self.view.update(cx, |editor, cx| editor.set_table_widths(widths, cx));
    }

    pub(crate) fn set_mode(&self, mode: Mode, cx: &mut App) {
        self.view.update(cx, |editor, cx| editor.set_mode(mode, cx));
    }

    pub(crate) fn prepaint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> (LayerItem, Pixels) {
        let item = LayerItem::prepaint(self.view.clone().into_any_element(), bounds, window, cx);
        let height = self.view.read(cx).layout.borrow().height();
        (item, height)
    }
}

pub(crate) fn estimate(text: &str) -> Pixels {
    // shortcut: count hard lines until a passage is shown, when the editor measures wrapping.
    FONT_TEXT * (LINE_SPACING * text.split('\n').count() as f32)
}

/// As in gpui's List, lay out the visible children at their measured offsets,
/// and keep their paint, hit testing and input in the same clip.
pub(crate) struct LayerItem {
    element: AnyElement,
    clip: ContentMask<Pixels>,
}

impl LayerItem {
    fn prepaint(element: AnyElement, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Self {
        Self::prepaint_clipped(element, bounds, bounds, window, cx)
    }

    pub(crate) fn prepaint_clipped(
        mut element: AnyElement,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let clip = ContentMask { bounds: clip };
        window.with_content_mask(Some(clip.clone()), |window| {
            element.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
        });
        Self { element, clip }
    }
}

pub(crate) fn layer(
    prepaint: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> Vec<LayerItem> + 'static,
) -> AnyElement {
    canvas(prepaint, |_, items, window, cx| {
        for mut item in items {
            window.with_content_mask(Some(item.clip), |window| item.element.paint(window, cx));
        }
    })
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

const HEADER_TOP: Pixels = px(48.);
const HEADER: Pixels = px(33.);
const GROUP: Pixels = px(28.);
const INDENT: Pixels = px(16.);
const BAR: Pixels = px(2.);
const CRUMBS: Pixels = px(18.);
const MENTION_GAP: Pixels = px(12.);
const GROUP_GAP: Pixels = px(20.);

#[derive(Default)]
pub(crate) struct State {
    parent: Option<FocusHandle>,
    pub(crate) origin: Option<VaultPath>,
    mentions: Vec<Entry>,
    indexes: HashMap<String, usize>,
    folded: HashSet<String>,
    rows: Vec<Row>,
    heights: Heights,
    live: HashMap<String, Live>,
    /// The widths the host kept for the tables of the notes the passages show.
    widths: Vec<(PassageSource, Vec<TableWidths>)>,
}

struct Entry {
    mention: Mention,
    crumbs: String,
    height: Pixels,
    row: Option<usize>,
}

impl Entry {
    fn crumbs_height(&self) -> Pixels {
        if self.crumbs.is_empty() { px(0.) } else { CRUMBS }
    }
}

enum Row {
    Group(usize),
    Mention(usize),
    Gap,
}

/// Prefix sums with point updates, so changing one visible height need not
/// shift the offsets of all the rows that follow it.
#[derive(Default)]
struct Heights(Vec<Pixels>);

impl Heights {
    fn add(&mut self, index: usize, delta: Pixels) {
        let mut i = index + 1;
        while let Some(height) = self.0.get_mut(i) {
            *height += delta;
            i += i & i.wrapping_neg();
        }
    }

    fn top(&self, mut index: usize) -> Pixels {
        let mut top = px(0.);
        while index != 0 {
            top += self.0.get(index).copied().unwrap_or(px(0.));
            index &= index - 1;
        }
        top
    }

    fn first_at(&self, y: Pixels, len: usize) -> usize {
        let (mut lo, mut hi) = (0, len);
        while lo < hi {
            let middle = lo + (hi - lo) / 2;
            if self.top(middle + 1) <= y {
                lo = middle + 1;
            } else {
                hi = middle;
            }
        }
        lo
    }
}

impl State {
    /// An embed is known by what it names: its place in the text moves with every edit.
    fn same(one: &PassageSource, other: &PassageSource) -> bool {
        match (one, other) {
            (PassageSource::Embed(one), PassageSource::Embed(other)) => {
                one.target == other.target && one.heading == other.heading
            }
            _ => one == other,
        }
    }

    fn widths_of(&self, source: &PassageSource) -> Vec<TableWidths> {
        let kept = self.widths.iter().find(|(other, _)| Self::same(other, source));
        kept.map(|(_, widths)| widths.clone()).unwrap_or_default()
    }

    fn keep_widths(&mut self, source: &PassageSource, widths: Vec<TableWidths>) {
        match self.widths.iter_mut().find(|(other, _)| Self::same(other, source)) {
            Some((_, kept)) => *kept = widths,
            None => self.widths.push((source.clone(), widths)),
        }
    }

    pub(crate) fn is_child(&self) -> bool {
        self.parent.is_some()
    }

    pub(crate) fn height(&self) -> Pixels {
        if self.rows.is_empty() {
            px(0.)
        } else {
            HEADER_TOP + HEADER + self.heights.top(self.rows.len()) + px(PADDING)
        }
    }

    fn push(&mut self, row: Row, height: Pixels) {
        self.heights.add(self.rows.len(), height);
        self.rows.push(row);
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        self.heights.0 = vec![px(0.); self.mentions.len() * 3 + 1];
        let mut first = true;
        let mut folded = false;
        for i in 0..self.mentions.len() {
            let (Some(entry), previous) = (self.mentions.get(i), i.checked_sub(1).and_then(|i| self.mentions.get(i)))
            else {
                continue;
            };
            let new_group = previous.is_none_or(|p| p.mention.source != entry.mention.source);
            let height = entry.height + entry.crumbs_height();
            if new_group {
                folded = self.folded.contains(entry.mention.id.as_str());
                if !first {
                    self.push(Row::Gap, GROUP_GAP);
                }
                first = false;
                self.push(Row::Group(i), GROUP);
            } else if !folded {
                self.push(Row::Gap, MENTION_GAP);
            }
            let row = (!folded).then_some(self.rows.len());
            if let Some(entry) = self.mentions.get_mut(i) {
                entry.row = row;
            }
            if !folded {
                self.push(Row::Mention(i), height);
            }
        }
    }

    fn measure(&mut self, index: usize, height: Pixels) -> bool {
        let Some(entry) = self.mentions.get_mut(index) else { return false };
        let delta = height - entry.height;
        if delta == px(0.) {
            return false;
        }
        entry.height = height;
        if let Some(row) = entry.row {
            self.heights.add(row, delta);
        }
        true
    }
}

impl Editor {
    /// The note passages currently materialized in lines and table cells. Offscreen notes
    /// are left alone, so resolving embeds does not load an entire graph of notes.
    pub fn embedded_notes(&self) -> Vec<(Link, Entity<Editor>)> {
        let state = self.state.borrow();
        let lines = state.embed.live.values().map(|(_, live)| live);
        let cells = state.table.live.values().map(|(_, _, live)| live);
        lines
            .chain(cells)
            .filter_map(|live| {
                let PassageSource::Embed(link) = &live.source else { return None };
                Some((link.clone(), live.view.clone()))
            })
            .collect()
    }

    /// The workspace has checked this passage's ancestors and resolved links in its own folder.
    pub fn set_passage_embeds(&mut self, origin: VaultPath, embeds: Vec<(Link, crate::Embed)>, cx: &mut Context<Self>) {
        if self.passages.is_child() {
            self.passages.origin = Some(origin);
            self.state.borrow_mut().embed.set_nested(false);
            self.set_embeds(embeds, cx);
        }
    }

    /// The widths the host kept for the tables of the notes this one embeds or is mentioned by.
    pub fn set_passage_table_widths(&mut self, widths: Vec<(PassageSource, Vec<TableWidths>)>, cx: &mut Context<Self>) {
        self.passages.widths = widths;
        let state = self.state.borrow();
        let embeds = state.embed.live.values().map(|(_, live)| live);
        let cells = state.table.live.values().map(|(_, _, live)| live);
        for live in embeds.chain(cells).chain(self.passages.live.values()) {
            live.take_widths(&self.passages, cx);
        }
        cx.notify();
    }

    /// Display the linked mentions in the order provided by the app.
    pub fn set_mentions(&mut self, mentions: Vec<Mention>, cx: &mut Context<Self>) {
        let state = &mut self.passages;
        if self.input.is_some() || state.is_child() || state.mentions.iter().map(|e| &e.mention).eq(&mentions) {
            return;
        }
        let old: HashMap<_, _> =
            std::mem::take(&mut state.mentions).into_iter().map(|entry| (entry.mention.id.clone(), entry)).collect();
        state.indexes.clear();
        for mention in mentions {
            if let Some(live) = state.live.get(&mention.id) {
                live.set_text(&mention.text, cx);
            }
            let height = old
                .get(&mention.id)
                .filter(|e| e.mention.text == mention.text)
                .map_or_else(|| estimate(&mention.text), |e| e.height);
            let crumbs = mention.crumbs.join(" › ").replace(['\n', '\r'], " ");
            state.indexes.insert(mention.id.clone(), state.mentions.len());
            state.mentions.push(Entry { mention, height, crumbs, row: None });
        }
        state.rebuild();
        cx.notify();
    }

    pub(crate) fn set_passage_modes(&self, mode: Mode, cx: &mut App) {
        for live in self.passages.live.values() {
            live.set_mode(mode, cx);
        }
        self.state.borrow().embed.set_mode(mode, cx);
    }

    pub(crate) fn set_passage_code_font(&self, cx: &mut App) {
        for live in self.passages.live.values() {
            live.view.update(cx, |editor, cx| editor.set_code_font(self.code_font.clone(), cx));
        }
        self.state.borrow().embed.set_code_font(&self.code_font, cx);
    }

    pub(crate) fn set_passage_tab_width(&self, cx: &mut App) {
        for live in self.passages.live.values() {
            live.view.update(cx, |editor, cx| editor.set_tab_width(self.tab_width, cx));
        }
        self.state.borrow().embed.set_tab_width(self.tab_width, cx);
    }

    pub(crate) fn set_passage_html_paste(&self, cx: &mut App) {
        for live in self.passages.live.values() {
            let source = self.html_paste.clone();
            live.view.update(cx, |editor, cx| editor.set_html_paste(source.clone(), cx));
        }
        self.state.borrow().embed.set_html_paste(&self.html_paste, cx);
    }

    pub(crate) fn set_passage_strict_line_breaks(&self, cx: &mut App) {
        for live in self.passages.live.values() {
            live.view.update(cx, |editor, cx| editor.set_strict_line_breaks(self.strict_line_breaks, cx));
        }
        self.state.borrow().embed.set_strict_line_breaks(self.strict_line_breaks, cx);
    }

    pub(crate) fn escape_passage(&mut self, _: &EscapePassage, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = &self.passages.parent {
            window.focus(parent);
            cx.notify();
        }
    }

    pub(crate) fn passage_mouse_down(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.passages.is_child() {
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    pub(crate) fn passage_viewport(
        &self,
        bounds: Bounds<Pixels>,
        width: Pixels,
        scroll: Pixels,
        window: &Window,
    ) -> (Viewport, Pixels) {
        if !self.passages.is_child() {
            return (Viewport { width, height: bounds.size.height }, scroll);
        }
        let visible = bounds.intersect(&window.content_mask().bounds);
        (Viewport { width, height: visible.size.height }, visible.top() - bounds.top())
    }

    /// The height of the text and its embedded passages in the most recent layout, in window pixels, without the
    /// room the editor keeps around it; `None` before the first frame.
    pub fn content_height(&self) -> Option<Pixels> {
        let layout = self.layout.borrow();
        layout.text_family().map(|_| layout.height() + self.passages.height())
    }

    pub(crate) fn mentions_element(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.passages.mentions.is_empty() && self.passages.live.is_empty() {
            return None;
        }
        let entity = cx.entity();
        Some(layer(move |bounds, window, cx| entity.update(cx, |host, cx| host.prepaint_mentions(bounds, window, cx))))
    }

    fn prepaint_mentions(
        &mut self,
        viewport: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<LayerItem> {
        let viewport = viewport.intersect(&window.content_mask().bounds);
        let column = self.column.get();
        let width = column.size.width;
        let origin = self.text_origin(column);
        let top = origin.y + self.layout.borrow().height() + HEADER_TOP;
        let row_origin = top + HEADER;
        let state = &self.passages;
        let mut items = Vec::new();
        if top + HEADER > viewport.top() && top < viewport.bottom() && !state.rows.is_empty() {
            let colors = theme(cx);
            let header = div()
                .size_full()
                .border_t_1()
                .border_color(colors.border)
                .flex()
                .items_center()
                .gap_2()
                .text_size(FONT_UI_SMALL)
                .text_color(colors.text_muted)
                .font_weight(FontWeight::SEMIBOLD)
                .child("Linked mentions")
                .child(div().bg(colors.surface).rounded(RADIUS_S).px_1().child(state.mentions.len().to_string()));
            items.push(LayerItem::prepaint(
                header.into_any_element(),
                Bounds::new(point(origin.x, top), size(width, HEADER)),
                window,
                cx,
            ));
        }
        let first = state.heights.first_at(viewport.top() - row_origin, state.rows.len());
        let mut visible = Vec::new();
        let mut index = first;
        while let Some(row) = self.passages.rows.get(index) {
            let top = row_origin + self.passages.heights.top(index);
            if top >= viewport.bottom() {
                break;
            }
            match *row {
                Row::Gap => {}
                Row::Group(i) => {
                    if let Some(group) = self.group(i, cx) {
                        let bounds = Bounds::new(point(origin.x, top), size(width, GROUP));
                        items.push(LayerItem::prepaint(group, bounds, window, cx));
                    }
                }
                Row::Mention(i) => {
                    if let Some(entry) = self.passages.mentions.get(i) {
                        let x = origin.x + INDENT;
                        let crumbs = entry.crumbs_height();
                        let width = (width - INDENT).max(px(0.));
                        if crumbs > px(0.) && top + crumbs > viewport.top() {
                            let label = div()
                                .size_full()
                                .truncate()
                                .text_size(FONT_UI_SMALLER)
                                .text_color(theme(cx).text_faint)
                                .child(entry.crumbs.clone());
                            let bounds = Bounds::new(point(x, top), size(width, crumbs));
                            items.push(LayerItem::prepaint(label.into_any_element(), bounds, window, cx));
                        }
                        let body = Bounds::new(point(x, top + crumbs), size(width, entry.height));
                        if body.intersects(&viewport) {
                            visible.push((i, body));
                        }
                    }
                }
            }
            index += 1;
        }
        let focused = self.passages.live.iter().find(|(_, live)| live.focus.is_focused(window));
        if let Some((id, _)) = focused {
            let mounted = self.passages.indexes.get(id).copied().and_then(|i| {
                let entry = self.passages.mentions.get(i)?;
                let row = entry.row?;
                let top = row_origin + self.passages.heights.top(row) + entry.crumbs_height();
                let bounds =
                    Bounds::new(point(origin.x + INDENT, top), size((width - INDENT).max(px(0.)), entry.height));
                Some((i, bounds))
            });
            if let Some((i, bounds)) = mounted {
                if !visible.iter().any(|(index, _)| *index == i) {
                    visible.push((i, bounds));
                }
            } else {
                window.focus(&self.focus_handle);
            }
        }
        let mut kept = HashSet::new();
        let mut changed = false;
        for (index, bounds) in visible {
            if let Some((id, children, height)) = self.prepaint_mention(index, bounds, window, cx) {
                kept.insert(id);
                items.extend(children);
                changed |= self.passages.measure(index, height);
            }
        }
        self.passages.live.retain(|id, _| kept.contains(id));
        if changed {
            window.request_animation_frame();
        }
        items
    }

    fn prepaint_mention(
        &mut self,
        index: usize,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(String, [LayerItem; 2], Pixels)> {
        let entry = self.passages.mentions.get(index)?;
        let id = &entry.mention.id;
        if !self.passages.live.contains_key(id) {
            let changed_id = id.clone();
            let live = Live::new(
                self,
                entry.mention.text.clone(),
                PassageSource::Mention(id.clone()),
                move |host, text, cx| {
                    if let Some(i) = host.passages.indexes.get(&changed_id)
                        && let Some(entry) = host.passages.mentions.get_mut(*i)
                    {
                        entry.mention.text.clone_from(&text);
                        cx.emit(EditorEvent::MentionEdited { id: changed_id.clone(), text });
                        cx.notify();
                    }
                },
                cx,
            );
            self.passages.live.insert(id.clone(), live);
        }
        let live = self.passages.live.get(id)?;
        let colors = theme(cx);
        let color = if live.focus.is_focused(window) { colors.accent } else { colors.border };
        let bar = Bounds::new(bounds.origin, size(BAR, bounds.size.height));
        let bar = LayerItem::prepaint(div().size_full().bg(color).into_any_element(), bar, window, cx);
        let inset = BAR + px(8.);
        let body = Bounds::new(
            point(bounds.left() + inset, bounds.top()),
            size((bounds.size.width - inset).max(px(0.)), bounds.size.height),
        );
        let (child, height) = live.prepaint(body, window, cx);
        Some((id.clone(), [bar, child], height))
    }

    fn group(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mention = &self.passages.mentions.get(index)?.mention;
        let fold = mention.id.clone();
        let open = fold.clone();
        let folded = self.passages.folded.contains(&fold);
        let colors = theme(cx);
        let chevron = if folded { IconName::ChevronRight } else { IconName::ChevronDown };
        Some(
            div()
                .size_full()
                .flex()
                .gap_1()
                .items_center()
                .child(
                    div()
                        .id(("mention-fold", index))
                        .size(GROUP)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .text_color(colors.text_muted)
                        .child(icon(chevron))
                        .on_mouse_down(MouseButton::Left, stop_host_mouse_down)
                        .on_click(cx.listener(move |host, _, _, cx| {
                            if !host.passages.folded.remove(&fold) {
                                host.passages.folded.insert(fold.clone());
                            }
                            host.passages.rebuild();
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id(("mention-open", index))
                        .truncate()
                        .cursor(CursorStyle::PointingHand)
                        .text_size(FONT_UI_SMALL)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.text)
                        .child(mention.source.clone())
                        .on_mouse_down(MouseButton::Left, stop_host_mouse_down)
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(EditorEvent::OpenMention(open.clone())))),
                )
                .into_any_element(),
        )
    }
}

fn stop_host_mouse_down(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

#[cfg(test)]
impl Editor {
    pub(crate) fn mention_rows(&self) -> Vec<(bool, &str, Bounds<Pixels>)> {
        let column = self.column.get();
        let origin = self.text_origin(column);
        let top = origin.y + self.layout.borrow().height() + HEADER_TOP + HEADER;
        self.passages
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let y = top + self.passages.heights.top(i);
                let (is_group, index, x, y, height) = match *row {
                    Row::Gap => return None,
                    Row::Group(index) => (true, index, origin.x, y, GROUP),
                    Row::Mention(index) => {
                        let entry = self.passages.mentions.get(index)?;
                        (false, index, origin.x + INDENT, y + entry.crumbs_height(), entry.height)
                    }
                };
                let id = self.passages.mentions.get(index)?.mention.id.as_str();
                Some((is_group, id, Bounds::new(point(x, y), size(column.right() - x, height))))
            })
            .collect()
    }

    pub(crate) fn live_mentions(&self) -> impl Iterator<Item = (&str, &Entity<Self>)> {
        self.passages.live.iter().map(|(id, live)| (id.as_str(), &live.view))
    }
}
