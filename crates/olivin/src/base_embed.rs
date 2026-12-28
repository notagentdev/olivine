//! A base owned by a note or whiteboard tab, backed by either a vault file or a fenced block.

use std::sync::Arc;

use gpui::{AnyWindowHandle, EntityId, WeakEntity};
use olivin_bases::model::BaseFile;
use olivin_core::Edit;
use olivin_editor::{Embed, HostView};

use super::base_tab::{BaseTab, base_undo, is_base, parse};
use super::*;

/// The height of a view until its content was measured.
const HEIGHT: f32 = 400.;
const ERROR_HEIGHT: f32 = 28.;

#[derive(Default)]
pub(super) struct NoteBases {
    window: Option<AnyWindowHandle>,
    files: Vec<HostedBase>,
    blocks: Vec<HostedBase>,
    pub(super) has_tasks: bool,
    queries: Vec<(EntityId, Entity<SearchPanel>)>,
}

impl NoteBases {
    pub(super) fn iter(&self) -> impl Iterator<Item = &HostedBase> {
        self.files.iter().chain(&self.blocks)
    }

    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = &mut HostedBase> {
        self.files.iter_mut().chain(&mut self.blocks)
    }
}

pub(super) struct HostedBase {
    pub(super) base: BaseTab,
    source: Source,
    view: Entity<EmbeddedBase>,
    /// The editor a block stands in; `None` for a base file.
    editor: Option<EntityId>,
}

#[derive(PartialEq, Eq)]
enum Source {
    File { path: VaultPath, name: Option<String>, text: Result<String, String> },
    Block(String),
}

impl Source {
    fn parse(&self) -> Result<BaseFile, String> {
        match self {
            Self::File { text, .. } => text.as_deref().map_err(Clone::clone).and_then(parse),
            Self::Block(text) => parse(text),
        }
    }
}

impl HostedBase {
    fn new(source: Source, window: AnyWindowHandle, root: PathBuf, cx: &mut Context<Workspace>) -> Self {
        let mut base = BaseTab::new(root, source.parse(), cx);
        let id = base.view.entity_id();
        let workspace = cx.weak_entity();
        let view = cx.new(|_| EmbeddedBase { workspace: workspace.clone(), id });
        App::subscribe(cx, &base.view, move |_, event, cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |this, cx| this.base_event(id, event, window, cx));
            });
        })
        .detach();
        if let Source::File { name: Some(name), .. } = &source
            && let Ok(file) = &base.file
            && let Some(shown) = file.views.iter().position(|view| view.name.as_ref() == Some(name))
        {
            base.shown = shown;
        }
        base.view.update(cx, |view, _| view.set_fit());
        Self { base, source, view, editor: None }
    }

    pub(super) fn id(&self) -> EntityId {
        self.base.view.entity_id()
    }

    pub(super) fn path(&self) -> Option<&VaultPath> {
        match &self.source {
            Source::File { path, .. } => Some(path),
            Source::Block(_) => None,
        }
    }

    fn error(&self) -> Option<String> {
        let file = match &self.base.file {
            Ok(file) => file,
            Err(error) => return Some(error.clone()),
        };
        if let Source::File { name: Some(name), .. } = &self.source
            && !file.views.iter().any(|view| view.name.as_ref() == Some(name))
        {
            return Some(format!("This base has no view named {name:?}"));
        }
        self.base.current().is_none().then(|| "This base has no view".to_owned())
    }

    fn answer(&self) -> HostView {
        let map = self.base.current().filter(|view| view.kind.as_deref() == Some("map"));
        let (height, fit) = if self.error().is_some() {
            (ERROR_HEIGHT, None)
        } else if let Some(view) = map {
            // A map has no rows to measure: it is as high as the view says, with the toolbar above.
            let height = view.option_number("mapHeight").unwrap_or(f64::from(HEIGHT)).clamp(100., 2000.) as f32;
            (height + 36., None)
        } else {
            (HEIGHT, Some(px(0.)))
        };
        HostView { view: self.view.clone().into(), height: px(height), fit }
    }

    fn replace(&mut self, source: Source) -> bool {
        if self.source == source {
            return false;
        }
        let was_missing = self.error().is_some();
        self.base.replace(source.parse());
        if was_missing
            && let Source::File { name: Some(name), .. } = &source
            && let Ok(file) = &self.base.file
            && let Some(shown) = file.views.iter().position(|view| view.name.as_ref() == Some(name))
        {
            self.base.shown = shown;
        }
        self.source = source;
        true
    }
}

struct EmbeddedBase {
    workspace: WeakEntity<Workspace>,
    id: EntityId,
}

impl Render for EmbeddedBase {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = self.id;
        self.workspace
            .update(cx, |workspace, cx| {
                let tab = workspace.tabs.get(workspace.base_index(id)?)?;
                let host = tab.note_bases.iter().find(|host| host.id() == id)?;
                let pane = named(div().size_full().overflow_hidden().bg(theme(cx).background), "base-embed");
                Some(if let Some(error) = host.error() {
                    pane.child(named(
                        div().px_2().truncate().text_color(theme(cx).error).child(error),
                        "base-embed-error",
                    ))
                } else {
                    pane.flex()
                        .flex_col()
                        .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if this.base_undo_key(id, event, window, cx) {
                                cx.stop_propagation();
                            }
                        }))
                        .child(Workspace::base_toolbar(&host.base, true, cx))
                        .child(div().flex_1().min_h_0().child(host.base.view.clone()))
                })
            })
            .ok()
            .flatten()
            .unwrap_or_else(|| named(div(), "base-embed"))
    }
}

impl Workspace {
    pub(super) fn connect_note_bases(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        tab.note_bases.window = Some(window.window_handle());
        if let TabKind::Note(editor) = &tab.kind {
            Self::set_host_languages(editor, cx);
        }
    }

    /// The languages of the blocks `refresh_base_blocks` answers.
    pub(super) fn set_host_languages(editor: &Entity<Editor>, cx: &mut Context<Self>) {
        let languages = ["base", "tasks", "kanban", "tasknotes", "query"].map(str::to_owned).to_vec();
        editor.update(cx, |editor, cx| editor.set_host_languages(languages, cx));
    }

    /// The editors of a tab that can hold such a block, each with the file a query in it calls "this file".
    fn block_editors(&self, index: usize, cx: &App) -> Option<Vec<(Entity<Editor>, Option<VaultPath>)>> {
        let tab = self.tabs.get(index)?;
        match &tab.kind {
            TabKind::Note(editor) => Some(vec![(editor.clone(), tab.target.path().cloned())]),
            TabKind::Canvas(board) => {
                let board = board.read(cx);
                let cards = board.card_editors().into_iter();
                Some(cards.map(|(card, editor)| (editor, self.card_source(index, board, &card))).collect())
            }
            _ => None,
        }
    }

    /// The file a base calls `this`: the note of the card its block stands in, else the file of its tab.
    pub(super) fn base_place(&self, index: usize, id: EntityId, cx: &App) -> Option<VaultPath> {
        let tab = self.tabs.get(index)?;
        let editor = tab.note_bases.blocks.iter().find(|host| host.id() == id).and_then(|host| host.editor);
        let place = editor.and_then(|editor| {
            let mut editors = self.block_editors(index, cx)?.into_iter();
            editors.find(|(other, _)| other.entity_id() == editor)?.1
        });
        place.or_else(|| tab.path().cloned())
    }

    pub(super) fn refresh_base_embeds(&mut self, index: usize, embeds: &mut [(Link, Embed)], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let Some(from) = tab.target.path() else { return };
        let Some(window) = tab.note_bases.window else { return };
        let mut previous = std::mem::take(&mut tab.note_bases.files);
        let mut files = Vec::new();
        let mut changed = Vec::new();
        let vault = self.session.vault();
        for (link, answer) in embeds {
            let Some(path) = self.session.index().resolve(link.target.trim(), from).filter(|path| is_base(path)) else {
                continue;
            };
            let name = &link.heading;
            let match_index = previous.iter().position(|host| {
                matches!(&host.source, Source::File { path: old, name: anchor, .. } if old == path && anchor == name)
            });
            let text = vault.read(path).map_err(|error| format!("{path}: {error}"));
            let source = Source::File { path: path.clone(), name: name.clone(), text };
            let host = if let Some(position) = match_index {
                let mut host = previous.remove(position);
                if host.replace(source) {
                    changed.push(host.id());
                }
                host
            } else {
                let host = HostedBase::new(source, window, vault.root().to_owned(), cx);
                changed.push(host.id());
                host
            };
            *answer = Embed::View(host.answer());
            files.push(host);
        }
        tab.note_bases.files = files;
        self.query_host_bases(changed, cx);
    }

    /// Reuse a single filtered snapshot across all query blocks, even when the sidebar is closed.
    pub(super) fn refresh_query_blocks(&self, cx: &mut Context<Self>) {
        let preferences = self.search_preferences();
        let mut snapshot = None;
        for (_, panel) in self.tabs.iter().flat_map(|tab| &tab.note_bases.queries) {
            let index = snapshot.get_or_insert_with(|| Arc::new(self.session.visible_search_index()));
            panel.update(cx, |panel, cx| panel.refresh_embedded(preferences, index.clone(), cx));
        }
    }

    pub(super) fn refresh_base_blocks(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(editors) = self.block_editors(index, cx) else { return };
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let Some(window) = tab.note_bases.window else { return };
        let note = matches!(tab.kind, TabKind::Note(_));
        let mut old_queries = std::mem::take(&mut tab.note_bases.queries);
        let mut queries = Vec::new();
        let mut snapshot = None;
        let mut previous = std::mem::take(&mut tab.note_bases.blocks);
        let mut blocks = Vec::new();
        let mut changed = Vec::new();
        let mut has_tasks = false;
        let root = self.session.vault().root().to_owned();
        for (editor, path) in editors {
            let id = Some(editor.entity_id());
            let mut views = Vec::new();
            for block in editor.read(cx).host_blocks() {
                if block.language.eq_ignore_ascii_case("query") {
                    let owner = editor.entity_id();
                    let found =
                        old_queries.iter().position(|(id, panel)| *id == owner && panel.read(cx).query() == block.text);
                    let panel = if let Some(position) = found {
                        old_queries.swap_remove(position).1
                    } else {
                        let preferences = self.search_preferences();
                        let index = snapshot.get_or_insert_with(|| Arc::new(self.session.visible_search_index()));
                        let panel = cx.new(|cx| SearchPanel::embedded(block.text, preferences, index.clone(), cx));
                        let workspace = cx.weak_entity();
                        App::subscribe(cx, &panel, move |_, event, cx| {
                            let _ = window.update(cx, |_, window, cx| {
                                let _ = workspace.update(cx, |this, cx| this.search_event(event, window, cx));
                            });
                        })
                        .detach();
                        panel
                    };
                    views.push(Some(HostView {
                        view: panel.clone().into(),
                        height: px(ERROR_HEIGHT),
                        fit: Some(px(0.)),
                    }));
                    queries.push((owner, panel));
                    continue;
                }
                // The editor matches fence languages without case and retains the original spelling.
                let language = block.language.to_ascii_lowercase();
                if language == "tasknotes" {
                    has_tasks = true;
                    views.push(Some(Self::task_embed(&block.text, cx)));
                    continue;
                }
                if matches!(language.as_str(), "tasks" | "kanban") {
                    has_tasks = true;
                    // A card may show only a part of its note; the properties are those of the whole file.
                    let text = if note {
                        editor.read(cx).text().to_owned()
                    } else {
                        path.as_ref().and_then(|path| self.note_text(path, cx).ok()).unwrap_or_default()
                    };
                    let file = path.as_ref().map(|path| (path, text.as_str()));
                    let view = if language == "kanban" {
                        self.tasks.query_board(&block.text, file, cx)
                    } else {
                        self.tasks.results(&block.text, file, window, cx).into()
                    };
                    views.push(Some(HostView { view, height: px(HEIGHT), fit: Some(px(0.)) }));
                    continue;
                }
                let source = Source::Block(block.text);
                let host = if let Some(position) = previous.iter().position(|host| host.editor == id) {
                    let mut host = previous.remove(position);
                    if host.replace(source) {
                        changed.push(host.id());
                    }
                    host
                } else {
                    let mut host = HostedBase::new(source, window, root.clone(), cx);
                    host.editor = id;
                    changed.push(host.id());
                    host
                };
                views.push(Some(host.answer()));
                blocks.push(host);
            }
            editor.update(cx, |editor, cx| editor.set_host_views(views, cx));
        }
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.note_bases.queries = queries;
            tab.note_bases.blocks = blocks;
            tab.note_bases.has_tasks = has_tasks;
        }
        self.query_host_bases(changed, cx);
    }

    fn query_host_bases(&mut self, changed: Vec<EntityId>, cx: &mut Context<Self>) {
        self.pause_base_records_if_unused();
        if !changed.is_empty() {
            self.start_base_records(cx);
            for id in changed {
                self.query_base(id, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn save_host_base(
        &mut self,
        index: usize,
        id: EntityId,
        file: BaseFile,
        shown: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(index) else { return };
        if let Some(host) = tab.note_bases.files.iter().find(|host| host.id() == id)
            && let Source::File { path, text, .. } = &host.source
        {
            let path = path.clone();
            let yaml = file.to_yaml();
            // Compare against the text this embed read, even if a newer base tab is open.
            let result = match self.write_tab(&path, text.as_deref().ok(), &yaml, cx) {
                Ok(result) => result,
                Err(error) => {
                    self.query_base(id, cx);
                    return self.report(format!("cannot save {path}: {error}"), cx);
                }
            };
            let target = Target::File(path.clone());
            let before = text.as_deref().ok().map(str::to_owned);
            let step = base_undo::Step::Write { path: path.clone(), before, after: Some(yaml.clone()) };
            self.record_base_change(id, step, cx);
            self.replace_base_copies(&path, Ok(file));
            self.set_save_base(&target, yaml.as_str());
            self.update_save_state(&target, |save| save.saved(true));
            if let Some(base) = self.base_mut(id) {
                base.shown = shown;
            }
            self.saved_document(path.clone(), yaml, result, cx);
            self.query_bases(Some(&path), cx);
            return;
        }
        let Some(host) = tab.note_bases.blocks.iter().find(|host| host.id() == id) else { return };
        let Some((editor, _)) = self
            .block_editors(index, cx)
            .and_then(|editors| editors.into_iter().find(|(editor, _)| host.editor == Some(editor.entity_id())))
        else {
            return;
        };
        let mut here = tab.note_bases.blocks.iter().filter(|other| other.editor == host.editor);
        let Some(ordinal) = here.position(|other| other.id() == id) else { return };
        let Some(block) = editor
            .read(cx)
            .host_blocks()
            .into_iter()
            .filter(|block| block.language.eq_ignore_ascii_case("base"))
            .nth(ordinal)
        else {
            return;
        };
        let before = block.text.clone();
        if host.source != Source::Block(block.text) {
            return;
        }
        let yaml = file.to_yaml();
        let body = yaml.trim_end_matches('\n');
        let text = if block.range.is_empty() { format!("{body}\n") } else { body.to_owned() };
        let edit = Edit { range: block.range, text };
        let editor = editor.clone();
        let path = tab.path().cloned();
        if editor.update(cx, |editor, cx| editor.edit(&edit, cx)) {
            if let Some(path) = path {
                // Only the block is undone: the rest of the note may change meanwhile.
                let step = base_undo::Step::Block { path, ordinal, before, after: body.to_owned() };
                self.record_base_change(id, step, cx);
            }
            self.show_base_view(id, shown, cx);
        }
    }

    pub(super) fn insert_base(&mut self, cx: &mut Context<Self>) {
        let Some(Tab { target: Target::File(path), kind: TabKind::Note(editor), .. }) =
            self.active.and_then(|index| self.tabs.get(index))
        else {
            return;
        };
        let from = path.clone();
        let folder = from.parent();
        let editor = editor.clone();
        if let Some(path) = self.new_base_file(folder.as_ref(), cx) {
            let text = if self.use_wikilinks {
                format!("![[{}]]", path.file_name())
            } else {
                let link = olivin_index::NewLink { embed: true, ..self.new_link() };
                self.session.index().link_markup(&path, &from, &link)
            };
            editor.update(cx, |editor, cx| {
                let at = editor.cursor();
                editor.edit(&Edit { range: at..at, text }, cx);
            });
        }
    }
}

#[cfg(test)]
#[path = "base_embed_tests.rs"]
mod base_embed_tests;
