//! A vault base document and the view local to one tab.

use gpui::{EntityId, Task};
use olivin_base_view::BaseView;
use olivin_bases::Files;
use olivin_bases::model::{BaseFile, View};
use olivin_bases::query::{self, ViewResult};

use super::*;

#[path = "map_tiles.rs"]
pub(super) mod map_tiles;

#[path = "base_undo.rs"]
pub(super) mod base_undo;

pub(super) fn is_base(path: &VaultPath) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("base"))
}

pub(super) struct BaseTab {
    pub(super) view: Entity<BaseView>,
    pub(super) file: Result<BaseFile, String>,
    pub(super) shown: usize,
    pub(super) result: Option<ViewResult>,
    pub(super) search: Entity<Editor>,
    pub(super) search_open: bool,
    search_timer: Option<Task<()>>,
    query_job: u64,
    pub(super) history: base_undo::History,
}

impl BaseTab {
    pub(super) fn new(root: PathBuf, file: Result<BaseFile, String>, cx: &mut Context<Workspace>) -> Self {
        let view = cx.new(|cx| BaseView::new(root, cx));
        let id = view.entity_id();
        let search = cx.new(|cx| Editor::single_line(String::new(), "Search", cx));
        cx.subscribe(&search, move |this, _, event, cx| {
            if matches!(event, EditorEvent::Changed) {
                this.search_base(id, cx);
            }
        })
        .detach();
        Self {
            view,
            file,
            shown: 0,
            result: None,
            search,
            search_open: false,
            search_timer: None,
            query_job: 0,
            history: Default::default(),
        }
    }

    pub(super) fn current(&self) -> Option<&View> {
        self.file.as_ref().ok()?.views.get(self.shown)
    }

    pub(super) fn yaml(&self) -> Option<String> {
        self.file.as_ref().ok().map(BaseFile::to_yaml)
    }

    pub(super) fn replace(&mut self, file: Result<BaseFile, String>) {
        let name = self.current().and_then(|view| view.name.as_deref());
        self.shown = file
            .as_ref()
            .ok()
            .and_then(|file| file.views.iter().position(|view| name.is_some() && view.name.as_deref() == name))
            .unwrap_or(0);
        self.file = file;
    }
}

pub(super) fn parse(text: &str) -> Result<BaseFile, String> {
    BaseFile::parse(text).map_err(|error| error.to_string())
}

pub(super) fn table_view(file: &BaseFile) -> View {
    View {
        kind: Some("table".into()),
        name: Some(free_view_name(file, "Table")),
        order: vec!["file.name".into()],
        ..View::default()
    }
}

pub(super) fn free_view_name(file: &BaseFile, stem: &str) -> String {
    let mut name = stem.to_owned();
    let mut suffix = 1;
    while file.views.iter().any(|view| view.name.as_deref() == Some(&name)) {
        name = format!("{stem} {suffix}");
        suffix += 1;
    }
    name
}

impl Tab {
    fn base(&self, id: EntityId) -> Option<&BaseTab> {
        if let TabKind::Base(base) = &self.kind {
            (base.view.entity_id() == id).then_some(base)
        } else {
            self.note_bases.iter().find(|host| host.id() == id).map(|host| &host.base)
        }
    }
}

impl Workspace {
    pub(super) fn base_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &keys::CreateBase, window, cx| {
            let folder =
                this.active.and_then(|index| this.tabs.get(index)).and_then(Tab::path).and_then(VaultPath::parent);
            this.create_base(folder.as_ref(), window, cx);
        }))
        .on_action(cx.listener(|this, _: &keys::InsertBase, _, cx| this.insert_base(cx)))
        .on_action(cx.listener(|this, _: &keys::AddBaseView, _, cx| {
            if let Some(Tab { kind: TabKind::Base(base), .. }) = this.active.and_then(|index| this.tabs.get(index)) {
                this.add_base_view(base.view.entity_id(), cx);
            }
        }))
    }

    pub(super) fn create_base(&mut self, folder: Option<&VaultPath>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.new_base_file(folder, cx) {
            self.open_path(&path, window, cx);
        }
    }

    pub(super) fn new_base_file(&mut self, folder: Option<&VaultPath>, cx: &mut Context<Self>) -> Option<VaultPath> {
        let mut file = BaseFile::default();
        file.views.push(table_view(&file));
        let yaml = file.to_yaml();
        match self.session.create_numbered(folder, "Untitled", "base", &yaml) {
            Ok((path, change)) => {
                self.wrote_file(&path, &yaml, cx);
                self.changed(change, cx);
                Some(path)
            }
            Err(error) => {
                self.report(format!("cannot create Untitled.base: {error}"), cx);
                None
            }
        }
    }

    pub(super) fn build_base(&self, path: &VaultPath, cx: &mut Context<Self>) -> (TabKind, SaveState) {
        let target = Target::File(path.clone());
        let existing = self.index_of(&target).and_then(|i| self.tabs.get(i));
        let (file, save) = if let Some(Tab { kind: TabKind::Base(tab), save, .. }) = existing {
            (tab.file.clone(), save.clone())
        } else {
            match self.session.vault().read(path) {
                Ok(text) => (parse(&text), SaveState { base: Some(text.into()), ..SaveState::default() }),
                Err(error) => (Err(format!("{path}: {error}")), SaveState::default()),
            }
        };
        let view = BaseTab::new(self.session.vault().root().to_owned(), file, cx);
        (TabKind::Base(Box::new(view)), save)
    }

    pub(super) fn reload_base(&mut self, path: &VaultPath, text: &str, cx: &mut Context<Self>) {
        self.replace_base_copies(path, parse(text));
        self.query_bases(Some(path), cx);
        cx.notify();
    }

    pub(super) fn replace_base_copies(&mut self, path: &VaultPath, file: Result<BaseFile, String>) {
        for tab in self.tabs.iter_mut().filter(|tab| tab.path() == Some(path)) {
            if let TabKind::Base(base) = &mut tab.kind {
                base.replace(file.clone());
            }
        }
    }

    pub(super) fn edit_base(
        &mut self,
        id: gpui::EntityId,
        edit: impl FnOnce(&mut BaseFile, &mut usize) -> Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = self.base(id) else { return };
        let Ok(file) = &base.file else { return };
        let mut next = file.clone();
        let mut shown = base.shown;
        if let Err(error) = edit(&mut next, &mut shown) {
            return self.report(error, cx);
        }
        if next == *file && shown == base.shown {
            return;
        }
        if next == *file {
            self.show_base_view(id, shown, cx);
        } else if let Some(index) = self.base_index(id)
            && let Some(tab) = self.tabs.get(index)
        {
            if let Some(path) = tab.path().cloned().filter(|_| matches!(tab.kind, TabKind::Base(_))) {
                self.save_base_file(index, &path, id, next, shown, cx);
            } else {
                self.save_host_base(index, id, next, shown, cx);
            }
        }
    }

    pub(super) fn show_base_view(&mut self, id: EntityId, shown: usize, cx: &mut Context<Self>) {
        if let Some(base) = self.base_mut(id) {
            base.shown = shown;
            self.query_base(id, cx);
            cx.notify();
        }
    }

    fn save_base_file(
        &mut self,
        index: usize,
        path: &VaultPath,
        origin: EntityId,
        file: BaseFile,
        shown: usize,
        cx: &mut Context<Self>,
    ) {
        let before = self.base(origin).and_then(BaseTab::yaml);
        let before = self.base_file_text(path, cx).ok().flatten().or(before);
        let after = Some(file.to_yaml());
        self.record_base_change(origin, base_undo::Step::Write { path: path.clone(), before, after }, cx);
        self.replace_base_copies(path, Ok(file));
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.save.changed();
        }
        if let Some(base) = self.base_mut(origin) {
            base.shown = shown;
        }
        self.update_other_save_states(index);
        self.save(index, cx);
        self.query_bases(Some(path), cx);
        cx.notify();
    }

    pub(super) fn add_base_view(&mut self, id: gpui::EntityId, cx: &mut Context<Self>) {
        self.edit_base(
            id,
            |file, shown| {
                file.add_view(table_view(file)).map_err(|err| err.to_string())?;
                *shown = file.views.len() - 1;
                Ok(())
            },
            cx,
        );
    }

    pub(super) fn base_index(&self, id: EntityId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.base(id).is_some())
    }

    pub(super) fn base(&self, id: EntityId) -> Option<&BaseTab> {
        self.tabs.get(self.base_index(id)?)?.base(id)
    }

    pub(super) fn base_mut(&mut self, id: EntityId) -> Option<&mut BaseTab> {
        let index = self.base_index(id)?;
        let tab = self.tabs.get_mut(index)?;
        if let TabKind::Base(base) = &mut tab.kind {
            Some(base)
        } else {
            tab.note_bases.iter_mut().find(|host| host.id() == id).map(|host| &mut host.base)
        }
    }

    pub(super) fn query_bases(&mut self, path: Option<&VaultPath>, cx: &mut Context<Self>) {
        let ids = self
            .tabs
            .iter()
            .flat_map(|tab| {
                let ordinary = match &tab.kind {
                    TabKind::Base(base) if path.is_none() || tab.path() == path => Some(base.view.entity_id()),
                    _ => None,
                };
                ordinary.into_iter().chain(
                    tab.note_bases
                        .iter()
                        .filter(move |host| path.is_none() || host.path() == path)
                        .map(|host| host.id()),
                )
            })
            .collect::<Vec<_>>();
        for id in ids {
            self.query_base(id, cx);
        }
    }

    fn search_base(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let Some(base) = self.base_mut(id) else { return };
        base.query_job = base.query_job.wrapping_add(1);
        base.search_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(base) = this.base_mut(id) {
                    base.search_timer = None;
                    this.query_base(id, cx);
                }
            });
        }));
    }

    pub(super) fn query_base(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let Some(records) = self.base_records.snapshot.clone() else { return };
        let Some(path) = self.base_index(id).and_then(|index| self.base_place(index, id, cx)) else { return };
        let Some(base) = self.base_mut(id) else { return };
        base.query_job = base.query_job.wrapping_add(1);
        if base.search_timer.is_some() || base.current().is_none() {
            return;
        }
        let Ok(file) = base.file.clone() else { return };
        let job = base.query_job;
        let shown = base.shown;
        let search = base.search.read(cx).text().to_owned();
        let task = cx.background_executor().spawn(async move {
            let view = file.views.get(shown)?;
            let result = query::run(
                &file,
                view,
                &BaseView::extra(view),
                &*records,
                records.get(&path),
                olivin_vault::now(),
                &search,
            );
            let this = records.get(&path);
            let center = view
                .option_text("center")
                .and_then(|text| olivin_bases::map::center(text, &*records, this, olivin_vault::now()));
            Some((view.clone(), result.clone(), result, center))
        });
        cx.spawn(async move |this, cx| {
            let Some((view, result, rows, center)) = task.await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(base) = this.base_mut(id).filter(|base| base.query_job == job) else { return };
                base.result = Some(result);
                let consent = this.map_allowed(cx);
                let Some(base) = this.base_mut(id) else { return };
                base.view.update(cx, |base, cx| {
                    base.set_map_consent(consent, cx);
                    base.set_map_center(center, cx);
                    base.set(view, rows, cx);
                });
                this.sync_web_pictures(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn base_document(&self, base: &BaseTab, cx: &mut Context<Self>) -> AnyElement {
        match &base.file {
            Err(error) => {
                named(div().px(px(16.)).py(px(8.)).text_color(theme(cx).error).child(error.clone()), "base-error")
                    .into_any_element()
            }
            Ok(_) if base.current().is_none() => {
                let id = base.view.entity_id();
                named(div().flex().flex_col().items_center().justify_center().size_full().gap_2(), "base-no-view")
                    .child("This base has no view")
                    .child(
                        named(
                            div().cursor_pointer().px(px(8.)).py(px(4.)).bg(theme(cx).surface).child("Add view"),
                            "base-add-view",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.add_base_view(id, cx))),
                    )
                    .into_any_element()
            }
            Ok(_) => {
                let id = base.view.entity_id();
                div()
                    .size_full()
                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if this.base_undo_key(id, event, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(base.view.clone())
                    .into_any_element()
            }
        }
    }
}

#[cfg(test)]
#[path = "base_tab_tests.rs"]
mod base_tab_tests;
