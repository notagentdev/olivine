//! Base view, result, sort and group menus.

use gpui::{ClipboardItem, EntityId};
use olivin_bases::expr::Value;
use olivin_bases::model::{Direction, Sort, View};
use olivin_bases::query::ViewResult;

use super::base_menus::{Page, field, heading, input, row};
use super::base_tab::{BaseTab, free_view_name};
use super::base_toolbar::Bar;
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Pick {
    Sort,
    Group,
    Image,
    /// One of the three marker properties of a map view, by its key.
    Marker(&'static str),
}

#[derive(Clone)]
pub(super) enum FormKind {
    ViewName(usize),
    Limit,
    Text(&'static str),
    Number(&'static str),
    /// A zoom level of a map, from 0 to 24.
    Zoom(&'static str),
    /// Tile addresses, separated by spaces.
    Tiles(&'static str),
    Formula(Option<String>),
    Group,
}

#[derive(Clone)]
pub(super) struct Form {
    pub(super) kind: FormKind,
    pub(super) title: &'static str,
    pub(super) entry: Entity<Editor>,
    pub(super) expression: Option<Entity<Editor>>,
}

pub(super) fn element(row: Stateful<Div>) -> AnyElement {
    row.into_any_element()
}

pub(super) fn actions(main: Stateful<Div>, controls: impl IntoIterator<Item = Stateful<Div>>) -> AnyElement {
    div().flex().items_center().child(div().flex_1().min_w_0().child(main)).children(controls).into_any_element()
}

pub(super) fn move_item<T>(items: &mut [T], index: usize, delta: isize) {
    if let Some(to) = index.checked_add_signed(delta).filter(|to| *to < items.len())
        && index < items.len()
    {
        items.swap(index, to);
    }
}

fn direction_label(direction: Direction) -> &'static str {
    match direction {
        Direction::Asc => "Ascending",
        Direction::Desc => "Descending",
    }
}

fn turn(direction: &mut Direction) {
    *direction = match *direction {
        Direction::Asc => Direction::Desc,
        Direction::Desc => Direction::Asc,
    };
}

impl Workspace {
    pub(super) fn base_config_rows(
        &self,
        owner: EntityId,
        base: &BaseTab,
        bar: Bar,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(view) = base.current() else { return vec![] };
        match bar {
            Bar::Views => {
                let embedded = self
                    .base_index(owner)
                    .and_then(|index| self.tabs.get(index))
                    .is_some_and(|tab| matches!(tab.kind, TabKind::Note(_)));
                Self::base_views_rows(owner, base, view, embedded, cx)
            }
            Bar::Results => Self::base_results_rows(owner, view, cx),
            Bar::Sort => Self::base_sort_rows(owner, view, cx),
            Bar::Group => Self::base_group_rows(owner, base, view, cx),
            Bar::Filter | Bar::Properties => vec![],
        }
    }

    fn base_views_rows(
        owner: EntityId,
        base: &BaseTab,
        view: &View,
        embedded: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Ok(file) = &base.file else { return vec![] };
        let colors = theme(cx).clone();
        let mut rows = vec![heading("Views", &colors).into_any_element()];
        for (index, item) in file.views.iter().enumerate() {
            let name = item.name.as_deref().unwrap_or("Untitled view").to_owned();
            let rename = name.clone();
            let main = row(format!("base-view-{index}"), name, index == base.shown, cx, move |this, _, cx| {
                this.edit_base(
                    owner,
                    |_, shown| {
                        *shown = index;
                        Ok(())
                    },
                    cx,
                );
                if embedded {
                    this.dismiss_base_menu(cx);
                }
            });
            if embedded {
                rows.push(element(main));
                continue;
            }
            rows.push(actions(
                main,
                [
                    row(format!("base-view-rename-{index}"), "Rename", false, cx, move |this, _, cx| {
                        this.base_form(FormKind::ViewName(index), "Rename view", rename.clone(), None, cx);
                    }),
                    row(format!("base-view-copy-{index}"), "Duplicate", false, cx, move |this, _, cx| {
                        this.edit_base(
                            owner,
                            |file, shown| {
                                let name =
                                    file.views.get(index).and_then(|view| view.name.as_deref()).unwrap_or("View");
                                file.copy_view(index, &free_view_name(file, name))
                                    .map_err(|error| error.to_string())?;
                                *shown = file.views.len() - 1;
                                Ok(())
                            },
                            cx,
                        );
                    }),
                    row(format!("base-view-delete-{index}"), "Delete", false, cx, move |this, _, cx| {
                        this.edit_base(
                            owner,
                            |file, shown| {
                                if file.remove_view(index).is_some() {
                                    *shown =
                                        (*shown - usize::from(index < *shown)).min(file.views.len().saturating_sub(1));
                                }
                                Ok(())
                            },
                            cx,
                        );
                        if this.base(owner).and_then(BaseTab::current).is_none() {
                            this.dismiss_base_menu(cx);
                        }
                    }),
                ],
            ));
        }
        if embedded {
            return rows;
        }
        rows.push(element(row("base-views-add", "Add view", false, cx, move |this, _, cx| {
            this.add_base_view(owner, cx)
        })));
        rows.push(heading("Layout", &colors).into_any_element());
        let kind = view.kind.as_deref().unwrap_or("table");
        for (id, label) in
            [("table", "Table"), ("cards", "Cards"), ("list", "List"), ("kanban", "Kanban"), ("map", "Map")]
        {
            rows.push(element(row(format!("base-layout-{id}"), label, kind == id, cx, move |this, _, cx| {
                this.edit_base_view(owner, |view| view.kind = Some(id.into()), cx);
            })));
        }
        match kind {
            "table" => option_rows(
                &mut rows,
                owner,
                view,
                "rowHeight",
                "Row height",
                &[("short", "Short"), ("medium", "Medium"), ("tall", "Tall"), ("extra-tall", "Extra tall")],
                cx,
            ),
            "list" => {
                option_rows(
                    &mut rows,
                    owner,
                    view,
                    "markers",
                    "Markers",
                    &[("bullet", "Bullets"), ("number", "Numbers"), ("none", "None")],
                    cx,
                );
                let indent = view.option_bool("indentProperties").unwrap_or(false);
                rows.push(element(row(
                    "base-option-indentProperties",
                    "Indent properties",
                    indent,
                    cx,
                    move |this, _, cx| {
                        this.edit_base_view(owner, |view| view.set_option_bool("indentProperties", !indent), cx);
                    },
                )));
                let separator = view.option_text("separator").unwrap_or(", ").to_owned();
                rows.push(element(row("base-option-separator", "Separator…", false, cx, move |this, _, cx| {
                    this.base_form(FormKind::Text("separator"), "Separator", separator.clone(), None, cx);
                })));
            }
            "map" => map_setting_rows(&mut rows, view, cx),
            "cards" | "kanban" => {
                let (size, title, default) = if kind == "cards" {
                    ("cardSize", "Card size", 200.)
                } else {
                    ("columnWidth", "Column width", 260.)
                };
                rows.push(number_row(view, size, title, default, cx));
                let label = format!(
                    "Image property: {}",
                    view.option_text("image").filter(|value| !value.is_empty()).unwrap_or("None")
                );
                rows.push(element(row("base-option-image", label, false, cx, |this, _, cx| {
                    this.base_page(Page::Pick(Pick::Image), cx)
                })));
                option_rows(
                    &mut rows,
                    owner,
                    view,
                    "imageFit",
                    "Image fit",
                    &[("cover", "Cover"), ("contain", "Contain")],
                    cx,
                );
                rows.push(number_row(view, "imageAspectRatio", "Image aspect ratio", 1., cx));
            }
            _ => {}
        }
        rows
    }

    fn base_results_rows(owner: EntityId, view: &View, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let limit = view.limit.map_or_else(String::new, |limit| limit.to_string());
        vec![
            element(row(
                "base-results-limit",
                format!("Limit: {}", if limit.is_empty() { "None" } else { &limit }),
                false,
                cx,
                move |this, _, cx| {
                    this.base_form(FormKind::Limit, "Limit (empty for none)", limit.clone(), None, cx);
                },
            )),
            element(row("base-results-copy", "Copy rows", false, cx, move |this, _, cx| {
                if let Some(result) = this.base(owner).and_then(|base| base.result.as_ref()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(delimited(result, '\t')));
                }
                this.dismiss_base_menu(cx);
            })),
            element(row("base-results-export", "Export CSV", false, cx, move |this, _, cx| {
                this.export_base(owner, cx);
                this.dismiss_base_menu(cx);
            })),
        ]
    }

    fn export_base(&mut self, owner: EntityId, cx: &mut Context<Self>) {
        let Some(base) = self.base(owner) else { return };
        let Some(result) = &base.result else { return };
        let Some(path) = self.base_index(owner).and_then(|i| self.tabs.get(i)).and_then(Tab::path) else { return };
        let view = base.current().and_then(|view| view.name.as_deref()).unwrap_or("Untitled view");
        let view = view.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
        let name = format!("{} - {view}", path.stem());
        let text = delimited(result, ',');
        match self.session.create_numbered(path.parent().as_ref(), &name, "csv", &text) {
            Ok((path, change)) => {
                self.wrote_file(&path, &text, cx);
                self.changed(change, cx)
            }
            Err(error) => self.report(format!("cannot export CSV: {error}"), cx),
        }
    }

    fn base_sort_rows(owner: EntityId, view: &View, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![];
        for (index, sort) in view.sort.iter().enumerate() {
            let main = row(
                format!("base-sort-turn-{index}"),
                format!("{} · {}", sort.property, direction_label(sort.direction)),
                false,
                cx,
                move |this, _, cx| {
                    this.edit_base_view(
                        owner,
                        |view| {
                            if let Some(sort) = view.sort.get_mut(index) {
                                turn(&mut sort.direction);
                            }
                        },
                        cx,
                    );
                },
            );
            let moves = move_rows("base-sort", index, cx, move |this, delta, cx| {
                this.edit_base_view(owner, |view| move_item(&mut view.sort, index, delta), cx);
            });
            rows.push(actions(
                main,
                moves.into_iter().chain([row(
                    format!("base-sort-remove-{index}"),
                    "×",
                    false,
                    cx,
                    move |this, _, cx| {
                        this.edit_base_view(
                            owner,
                            |view| {
                                if index < view.sort.len() {
                                    view.sort.remove(index);
                                }
                            },
                            cx,
                        );
                    },
                )
                .tooltip(olivin_ui::tooltip("Remove sort"))]),
            ));
        }
        rows.push(element(row("base-sort-add", "Add sort", false, cx, |this, _, cx| {
            this.base_page(Page::Pick(Pick::Sort), cx)
        })));
        rows
    }

    fn base_group_rows(owner: EntityId, base: &BaseTab, view: &View, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let label = view.group_by.as_ref().map_or("None", |sort| sort.property.as_str());
        let mut rows =
            vec![element(row("base-group-property", format!("Property: {label}"), false, cx, |this, _, cx| {
                this.base_page(Page::Pick(Pick::Group), cx);
            }))];
        let Some(group) = &view.group_by else { return rows };
        rows.push(element(row(
            "base-group-direction",
            direction_label(group.direction),
            false,
            cx,
            move |this, _, cx| {
                this.edit_base_view(
                    owner,
                    |view| {
                        if let Some(group) = &mut view.group_by {
                            turn(&mut group.direction);
                        }
                    },
                    cx,
                );
            },
        )));
        let keys = group_keys(base.result.as_ref());
        let manual = view.group_order.is_some();
        let initial = keys.clone();
        rows.push(element(row("base-group-manual", "Manual", manual, cx, move |this, _, cx| {
            this.edit_base_view(owner, |view| view.group_order = (!manual).then(|| initial.clone()), cx);
        })));
        let Some(order) = &view.group_order else { return rows };
        let mut all = order.clone();
        for key in &keys {
            if !all.contains(key) {
                all.push(key.clone());
            }
        }
        for (index, key) in all.into_iter().enumerate() {
            let checked = order.contains(&key);
            let main = row(
                format!("base-group-toggle-{index}"),
                key.clone().unwrap_or_else(|| "No value".into()),
                checked,
                cx,
                move |this, _, cx| {
                    this.edit_base_view(
                        owner,
                        |view| {
                            if let Some(order) = &mut view.group_order {
                                if order.contains(&key) {
                                    order.retain(|item| item != &key);
                                } else {
                                    order.push(key.clone());
                                }
                            }
                        },
                        cx,
                    );
                },
            );
            if checked {
                rows.push(actions(
                    main,
                    move_rows("base-group", index, cx, move |this, delta, cx| {
                        this.edit_base_view(
                            owner,
                            |view| {
                                if let Some(order) = &mut view.group_order {
                                    move_item(order, index, delta);
                                }
                            },
                            cx,
                        );
                    }),
                ));
            } else {
                rows.push(element(main));
            }
        }
        for (id, label, order) in [("show", "Show all", keys), ("hide", "Hide all", vec![])] {
            rows.push(element(row(format!("base-group-{id}"), label, false, cx, move |this, _, cx| {
                this.edit_base_view(owner, |view| view.group_order = Some(order.clone()), cx);
            })));
        }
        rows.push(element(row("base-group-add", "Add group", false, cx, |this, _, cx| {
            this.base_form(FormKind::Group, "Add group", String::new(), None, cx);
        })));
        rows
    }

    pub(super) fn base_pick_rows(
        &self,
        owner: EntityId,
        base: &BaseTab,
        pick: Pick,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = vec![];
        if !matches!(pick, Pick::Sort) {
            rows.push(element(row("base-pick-none", "None", false, cx, move |this, _, cx| {
                this.pick_base_property(owner, pick, None, cx)
            })));
        }
        for property in self.base_property_names(base) {
            // A marker comes from a property of the note or a formula.
            if matches!(pick, Pick::Marker(_)) && property.starts_with("file.") {
                continue;
            }
            rows.push(element(row(
                format!("base-pick-{property}"),
                property.clone(),
                false,
                cx,
                move |this, _, cx| {
                    this.pick_base_property(owner, pick, Some(&property), cx);
                },
            )));
        }
        rows
    }

    fn pick_base_property(&mut self, owner: EntityId, pick: Pick, property: Option<&str>, cx: &mut Context<Self>) {
        self.edit_base_view(
            owner,
            |view| match pick {
                Pick::Sort => {
                    if let Some(property) = property.filter(|name| !view.sort.iter().any(|sort| sort.property == *name))
                    {
                        view.sort.push(Sort { property: property.to_owned(), direction: Direction::Asc });
                    }
                }
                Pick::Group => {
                    view.group_by =
                        property.map(|property| Sort { property: property.to_owned(), direction: Direction::Asc });
                    view.group_order = None;
                }
                Pick::Image => view.set_option_text("image", property.unwrap_or_default()),
                Pick::Marker(key) => match property {
                    // The Maps plugin writes note properties with their namespace.
                    Some(name)
                        if !name.contains('.') || !(name.starts_with("note.") || name.starts_with("formula.")) =>
                    {
                        view.set_option_text(key, &format!("note.{name}"))
                    }
                    Some(name) => view.set_option_text(key, name),
                    None => view.remove_option(key),
                },
            },
            cx,
        );
        self.base_page(
            Page::Toolbar(match pick {
                Pick::Sort => Bar::Sort,
                Pick::Group => Bar::Group,
                Pick::Image | Pick::Marker(_) => Bar::Views,
            }),
            cx,
        );
    }

    pub(super) fn base_form(
        &mut self,
        kind: FormKind,
        title: &'static str,
        text: String,
        expression: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let entry = input(text, title, cx);
        let expression = expression.map(|text| input(text, "Expression", cx));
        self.base_page(Page::Form(Form { kind, title, entry, expression }), cx);
    }

    pub(super) fn base_form_rows(owner: EntityId, form: &Form, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let colors = theme(cx).clone();
        let mut rows = vec![
            heading(form.title, &colors).into_any_element(),
            field("base-form-value", &form.entry, &colors).into_any_element(),
        ];
        if let Some(expression) = &form.expression {
            rows.push(field("base-form-expression", expression, &colors).into_any_element());
        }
        let form = form.clone();
        rows.push(element(row("base-form-save", "Save", false, cx, move |this, _, cx| {
            this.save_base_form(owner, &form, cx)
        })));
        rows
    }

    fn save_base_form(&mut self, owner: EntityId, form: &Form, cx: &mut Context<Self>) {
        let input = form.entry.read(cx).text().to_owned();
        let text = input.trim();
        let bar = match &form.kind {
            FormKind::ViewName(index) => {
                self.edit_base(owner, |file, _| file.rename_view(*index, text).map_err(|error| error.to_string()), cx);
                Bar::Views
            }
            FormKind::Limit => {
                let limit = if text.is_empty() {
                    None
                } else if let Ok(limit) = text.parse() {
                    Some(limit)
                } else {
                    return self.report("Limit must be a whole number or empty", cx);
                };
                self.edit_base_view(owner, |view| view.limit = limit, cx);
                Bar::Results
            }
            FormKind::Text(key) => {
                self.edit_base_view(owner, |view| view.set_option_text(key, &input), cx);
                Bar::Views
            }
            FormKind::Number(key) => {
                let Ok(number) = text.parse::<f64>() else { return self.report("Enter a positive number", cx) };
                if !number.is_finite() || number <= 0. {
                    return self.report("Enter a positive number", cx);
                }
                self.edit_base_view(owner, |view| view.set_option_number(key, number), cx);
                Bar::Views
            }
            FormKind::Zoom(key) => {
                if text.is_empty() {
                    self.edit_base_view(owner, |view| view.remove_option(key), cx);
                } else {
                    let zoom = text.parse::<f64>().ok().filter(|zoom| (0. ..=24.).contains(zoom));
                    let Some(zoom) = zoom else { return self.report("Enter a zoom from 0 to 24", cx) };
                    self.edit_base_view(owner, |view| view.set_option_number(key, zoom), cx);
                }
                Bar::Views
            }
            FormKind::Tiles(key) => {
                let tiles: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
                self.edit_base_view(
                    owner,
                    |view| {
                        if tiles.is_empty() {
                            view.remove_option(key);
                        } else {
                            view.set_option_texts(key, &tiles);
                        }
                    },
                    cx,
                );
                Bar::Views
            }
            FormKind::Formula(old) => {
                let expression =
                    form.expression.as_ref().map(|editor| editor.read(cx).text().to_owned()).unwrap_or_default();
                self.save_base_formula(owner, old.as_deref(), text, &expression, cx);
                return;
            }
            FormKind::Group => {
                if !text.is_empty() {
                    self.edit_base_view(
                        owner,
                        |view| {
                            if let Some(order) = &mut view.group_order
                                && !order.iter().any(|key| key.as_deref() == Some(text))
                            {
                                order.push(Some(text.to_owned()));
                            }
                        },
                        cx,
                    );
                }
                Bar::Group
            }
        };
        self.base_page(Page::Toolbar(bar), cx);
    }
}

pub(super) fn move_rows(
    prefix: &str,
    index: usize,
    cx: &mut Context<Workspace>,
    move_by: impl Fn(&mut Workspace, isize, &mut Context<Workspace>) + Clone + 'static,
) -> [Stateful<Div>; 2] {
    let up = move_by.clone();
    [
        row(format!("{prefix}-up-{index}"), "↑", false, cx, move |this, _, cx| up(this, -1, cx))
            .tooltip(olivin_ui::tooltip("Move up")),
        row(format!("{prefix}-down-{index}"), "↓", false, cx, move |this, _, cx| move_by(this, 1, cx))
            .tooltip(olivin_ui::tooltip("Move down")),
    ]
}

fn option_rows(
    rows: &mut Vec<AnyElement>,
    owner: EntityId,
    view: &View,
    key: &'static str,
    label: &'static str,
    choices: &[(&'static str, &'static str)],
    cx: &mut Context<Workspace>,
) {
    rows.push(heading(label, theme(cx)).into_any_element());
    let selected = view.option_text(key).or_else(|| choices.first().map(|(value, _)| *value));
    for &(value, label) in choices {
        rows.push(element(row(
            format!("base-option-{key}-{value}"),
            label,
            selected == Some(value),
            cx,
            move |this, _, cx| {
                this.edit_base_view(owner, |view| view.set_option_text(key, value), cx);
            },
        )));
    }
}

fn map_setting_rows(rows: &mut Vec<AnyElement>, view: &View, cx: &mut Context<Workspace>) {
    for (key, title) in
        [("coordinates", "Marker coordinates"), ("markerIcon", "Marker icon"), ("markerColor", "Marker color")]
    {
        let value = view.option_text(key).filter(|value| !value.is_empty()).unwrap_or("None");
        rows.push(element(row(
            format!("base-option-{key}"),
            format!("{title}: {value}"),
            false,
            cx,
            move |this, _, cx| this.base_page(Page::Pick(Pick::Marker(key)), cx),
        )));
    }
    rows.push(number_row(view, "mapHeight", "Height in a note", 400., cx));
    let center = view.option_text("center").unwrap_or_default().to_owned();
    let label = format!("Center: {}", if center.is_empty() { "None" } else { &center });
    rows.push(element(row("base-option-center", label, false, cx, move |this, _, cx| {
        this.base_form(FormKind::Text("center"), "Center coordinates", center.clone(), None, cx);
    })));
    for (key, title) in [("defaultZoom", "First zoom"), ("minZoom", "Least zoom"), ("maxZoom", "Greatest zoom")] {
        let value = view.option_number(key).map_or_else(String::new, |value| value.to_string());
        let label = format!("{title}: {}", if value.is_empty() { "Default" } else { &value });
        rows.push(element(row(format!("base-option-{key}"), label, false, cx, move |this, _, cx| {
            this.base_form(FormKind::Zoom(key), title, value.clone(), None, cx);
        })));
    }
    for (key, title) in [("mapTiles", "Map tiles"), ("mapTilesDark", "Map tiles in dark")] {
        let value = view.option_texts(key).join(" ");
        let label = format!("{title}: {}", if value.is_empty() { "Default" } else { &value });
        rows.push(element(row(format!("base-option-{key}"), label, false, cx, move |this, _, cx| {
            this.base_form(FormKind::Tiles(key), title, value.clone(), None, cx);
        })));
    }
}

fn number_row(
    view: &View,
    key: &'static str,
    title: &'static str,
    default: f64,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let value = view.option_number(key).unwrap_or(default).to_string();
    element(row(format!("base-option-{key}"), format!("{title}: {value}"), false, cx, move |this, _, cx| {
        this.base_form(FormKind::Number(key), title, value.clone(), None, cx);
    }))
}

fn group_keys(result: Option<&ViewResult>) -> Vec<Option<String>> {
    let mut keys = vec![];
    for value in result.into_iter().flat_map(|result| &result.group_keys) {
        let label = (!matches!(value, Value::Null)).then(|| value.display());
        if !keys.contains(&label) {
            keys.push(label);
        }
    }
    keys
}

fn delimited(result: &ViewResult, delimiter: char) -> String {
    let columns = result.columns.iter().enumerate().filter(|(_, column)| column.shown).collect::<Vec<_>>();
    let mut output = String::new();
    let mut write = |fields: Vec<String>| {
        for (index, field) in fields.into_iter().enumerate() {
            if index > 0 {
                output.push(delimiter);
            }
            if delimiter == ',' && field.contains([',', '\r', '\n', '"']) {
                output.push('"');
                output.push_str(&field.replace('"', "\"\""));
                output.push('"');
            } else {
                output.push_str(&field);
            }
        }
        output.push('\n');
    };
    write(columns.iter().map(|(_, column)| column.name.clone()).collect());
    for row in result.groups.iter().flat_map(|group| &group.rows) {
        write(
            columns.iter().map(|(index, _)| row.cells.get(*index).map_or_else(String::new, Value::display)).collect(),
        );
    }
    output
}
