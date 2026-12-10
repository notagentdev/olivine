//! Property selection and formula editing for a base.

use gpui::EntityId;

use super::base_config::{FormKind, actions, element, move_item, move_rows};
use super::base_menus::{Page, field, input, row};
use super::base_tab::BaseTab;
use super::*;

const FILE_PROPERTIES: [&str; 13] = [
    "backlinks",
    "ctime",
    "embeds",
    "ext",
    "file",
    "folder",
    "links",
    "mtime",
    "name",
    "path",
    "properties",
    "size",
    "tags",
];

fn property_label(property: &str) -> &str {
    property.strip_prefix("note.").unwrap_or(property)
}

impl Workspace {
    pub(super) fn base_property_names(&self, base: &BaseTab) -> Vec<String> {
        let mut names = base.current().map_or_else(Vec::new, |view| view.order.clone());
        let formulas = base
            .file
            .as_ref()
            .ok()
            .into_iter()
            .flat_map(|file| file.formulas.iter())
            .map(|(name, _)| format!("formula.{name}"));
        let files = FILE_PROPERTIES.into_iter().map(|name| format!("file.{name}"));
        let notes = self.session.search_index().properties().into_iter().map(|fact| format!("note.{}", fact.key));
        for property in notes.chain(files).chain(formulas) {
            if !names.iter().any(|name| name == &property || property.strip_prefix("note.") == Some(name.as_str())) {
                names.push(property);
            }
        }
        names
    }

    pub(super) fn base_properties_page(&mut self, cx: &mut Context<Self>) {
        let field = input(String::new(), "Search properties", cx);
        cx.observe(&field, |_, _, cx| cx.notify()).detach();
        self.base_page(Page::Properties(field), cx);
    }

    pub(super) fn base_property_rows(
        &self,
        owner: EntityId,
        base: &BaseTab,
        search: &Entity<Editor>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let colors = theme(cx).clone();
        let needle = search.read(cx).text().trim().to_lowercase();
        let Ok(file) = &base.file else { return vec![] };
        let Some(view) = base.current() else { return vec![] };
        let mut rows = vec![field("base-property-search", search, &colors).into_any_element()];
        rows.push(element(row("base-property-add-formula", "Add formula", false, cx, |this, _, cx| {
            this.base_form(FormKind::Formula(None), "Add formula", String::new(), Some(String::new()), cx);
        })));
        for property in self.base_property_names(base) {
            let label = file.display_name(&property).unwrap_or_else(|| property_label(&property));
            if !property.to_lowercase().contains(&needle) && !label.to_lowercase().contains(&needle) {
                continue;
            }
            let index = view.order.iter().position(|name| name == &property);
            let toggle = property.clone();
            let main = row(
                format!("base-property-toggle-{property}"),
                label.to_owned(),
                index.is_some(),
                cx,
                move |this, _, cx| {
                    this.edit_base_view(
                        owner,
                        |view| {
                            if view.order.contains(&toggle) {
                                view.order.retain(|name| name != &toggle);
                            } else {
                                view.order.push(toggle.clone());
                            }
                        },
                        cx,
                    );
                },
            );
            let mut buttons = vec![];
            if let Some(index) = index {
                buttons.extend(move_rows("base-property", index, cx, move |this, delta, cx| {
                    this.edit_base_view(owner, |view| move_item(&mut view.order, index, delta), cx);
                }));
            }
            let rename = property.clone();
            buttons.push(
                row(format!("base-property-header-{property}"), "Aa", false, cx, move |this, _, cx| {
                    this.base_rename_header(owner, rename.clone(), cx);
                })
                .tooltip(olivin_ui::tooltip("Rename header…")),
            );
            if let Some(name) = property.strip_prefix("formula.")
                && let Some(expression) = file.formula(name)
            {
                let (name, expression) = (name.to_owned(), expression.to_owned());
                let remove = name.clone();
                buttons.push(row(format!("base-formula-edit-{property}"), "Edit", false, cx, move |this, _, cx| {
                    this.base_form(
                        FormKind::Formula(Some(name.clone())),
                        "Edit formula",
                        name.clone(),
                        Some(expression.clone()),
                        cx,
                    );
                }));
                buttons.push(
                    row(format!("base-formula-delete-{property}"), "×", false, cx, move |this, _, cx| {
                        this.edit_base(
                            owner,
                            |file, _| {
                                file.remove_formula(&remove);
                                Ok(())
                            },
                            cx,
                        );
                    })
                    .tooltip(olivin_ui::tooltip("Delete formula")),
                );
            }
            rows.push(actions(main, buttons));
        }
        rows
    }

    pub(super) fn save_base_formula(
        &mut self,
        owner: EntityId,
        old: Option<&str>,
        name: &str,
        expression: &str,
        cx: &mut Context<Self>,
    ) {
        self.edit_base(
            owner,
            |file, _| {
                if let Some(old) = old {
                    if old != name {
                        file.rename_formula(old, name).map_err(|error| error.to_string())?;
                    }
                    if let Some((_, current)) = file.formulas.iter_mut().find(|(key, _)| key == name) {
                        *current = expression.to_owned();
                    }
                    Ok(())
                } else {
                    file.add_formula(name, expression).map_err(|error| error.to_string())
                }
            },
            cx,
        );
        self.base_properties_page(cx);
    }
}
