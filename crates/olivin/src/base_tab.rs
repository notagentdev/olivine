//! A vault base document and the view local to one tab.

use olivin_base_view::BaseView;
use olivin_bases::model::{BaseFile, View};

use super::*;

pub(super) fn is_base(path: &VaultPath) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("base"))
}

pub(super) struct BaseTab {
    pub(super) view: Entity<BaseView>,
    pub(super) file: Result<BaseFile, String>,
    pub(super) shown: usize,
}

impl BaseTab {
    fn new(root: PathBuf, file: Result<BaseFile, String>, cx: &mut Context<Workspace>) -> Self {
        Self { view: cx.new(|cx| BaseView::new(root, cx)), file, shown: 0 }
    }

    pub(super) fn current(&self) -> Option<&View> {
        self.file.as_ref().ok()?.views.get(self.shown)
    }

    pub(super) fn yaml(&self) -> Option<String> {
        self.file.as_ref().ok().map(BaseFile::to_yaml)
    }

    fn replace(&mut self, file: Result<BaseFile, String>) {
        let name = self.current().and_then(|view| view.name.as_deref());
        self.shown = file
            .as_ref()
            .ok()
            .and_then(|file| file.views.iter().position(|view| name.is_some() && view.name.as_deref() == name))
            .unwrap_or(0);
        self.file = file;
    }
}

fn parse(text: &str) -> Result<BaseFile, String> {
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

impl Workspace {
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
        cx.notify();
    }

    fn replace_base_copies(&mut self, path: &VaultPath, file: Result<BaseFile, String>) {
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
        let index =
            self.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Base(base) if base.view.entity_id() == id));
        let Some(index) = index else { return };
        let Some(Tab { kind: TabKind::Base(base), target: Target::File(path), .. }) = self.tabs.get(index) else {
            return;
        };
        let Ok(file) = &base.file else { return };
        let mut next = file.clone();
        let mut shown = base.shown;
        if let Err(error) = edit(&mut next, &mut shown) {
            return self.report(error, cx);
        }
        if next == *file && shown == base.shown {
            return;
        }
        let dirty = next != *file;
        if dirty {
            let path = path.clone();
            self.replace_base_copies(&path, Ok(next));
        }
        if let Some(Tab { kind: TabKind::Base(base), save, .. }) = self.tabs.get_mut(index) {
            base.shown = shown;
            if dirty {
                save.changed();
            }
        }
        if dirty {
            self.update_other_save_states(index);
            self.save(index, cx);
        }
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
                            div()
                                .cursor_pointer()
                                .px(px(8.))
                                .py(px(4.))
                                .bg(theme(cx).surface)
                                .child("Add view"),
                            "base-add-view",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.add_base_view(id, cx))),
                    )
                    .into_any_element()
            }
            Ok(_) => base.view.clone().into_any_element(),
        }
    }
}

#[cfg(test)]
#[path = "base_tab_tests.rs"]
mod base_tab_tests;
