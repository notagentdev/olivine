use super::*;

fn matches(query: &str, title: &str) -> bool {
    let title = title.to_lowercase();
    let mut chars = title.chars();
    query.to_lowercase().chars().all(|c| chars.any(|other| other == c))
}
/// Five commands; more scroll.
const COMMANDS_HEIGHT: f32 = 130.;

impl SettingsView {
    fn icon_picker(&self, cx: &mut Context<Self>) -> Div {
        let query = self.toolbar.value("Icon", cx);
        let mut picker = div().flex().flex_wrap();
        for symbol in IconName::ALL.iter().copied().filter(|s| matches(&query, s.path())) {
            picker = picker.child(
                self.toolbar_button(
                    symbol.path(),
                    "",
                    query == symbol.path(),
                    move |p, cx| p.set("Icon", symbol.path(), cx),
                    cx,
                )
                .child(icon(symbol).size(px(16.))),
            );
        }
        column().child(self.toolbar_field("Icon", "Find icon", cx)).child(picker)
    }
    fn layout_row(&self, slot: Slot, b: &Button, cx: &mut Context<Self>) -> Div {
        let key = format!("{:?}-{}", slot.0, slot.1);
        let name = b.title();
        let symbol = b.icon.clone();
        let label = name.clone();
        let item = self
            .toolbar_button(
                &format!("item-{key}"),
                name.clone(),
                self.toolbar.slot == Some(slot),
                move |p, cx| {
                    p.slot = Some(slot);
                    p.set("Name", &name, cx);
                    p.set("Icon", &symbol, cx);
                },
                cx,
            )
            .child(icon(b.symbol()).size(px(15.)))
            .on_drag(slot, move |_, _, _, cx| cx.new(|_| DragLabel(label.clone())))
            .on_drop(cx.listener(move |this, from: &Slot, _, cx| {
                this.toolbar.reorder(*from, slot);
                this.toolbar_save(cx);
            }));
        let mut row = div().flex().gap_1().when(slot.0.is_some(), |s| s.pl_6()).child(item);
        if b.menu.is_some() {
            row = row.child(
                self.toolbar_button(
                    &format!("inside-{key}"),
                    "Add inside",
                    self.toolbar.parent == Some(slot.1),
                    move |p, _| p.parent = Some(slot.1),
                    cx,
                )
                .on_drop(cx.listener(move |this, from: &Slot, _, cx| {
                    this.toolbar.reorder(*from, Slot(Some(slot.1), usize::MAX));
                    this.toolbar_save(cx);
                })),
            );
        }
        row.child(self.toolbar_button(
            &format!("delete-{key}"),
            "Remove",
            false,
            move |p, _| {
                if let Some(list) = p.list(slot.0)
                    && slot.1 < list.len()
                {
                    list.remove(slot.1);
                }
                p.slot = None;
                p.parent = None;
            },
            cx,
        ))
    }
    pub(super) fn toolbar_layout(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.toolbar;
        let mut body = column();
        let mut actions = vec![];
        for name in ["Clear", "Shared", "Top", "Following", "Fixed"] {
            if name != "Clear" && (!page.config.independent || page.target == name) {
                continue;
            }
            let confirmed = page.confirm.as_deref() == Some(name);
            let label = if confirmed {
                "Confirm replacement".to_owned()
            } else if name == "Clear" {
                "Clear".to_owned()
            } else {
                format!("Copy {name}")
            };
            actions.push(self.toolbar_button(
                &format!("copy-{name}"),
                label,
                confirmed,
                move |p, _| {
                    if !confirmed {
                        p.confirm = Some(name.into());
                        return;
                    }
                    let c = &p.config;
                    let list = match name {
                        "Shared" => c.layout.clone(),
                        "Top" => c.layout(&c.top).to_vec(),
                        "Following" => c.layout(&c.following).to_vec(),
                        "Fixed" => c.layout(&c.fixed).to_vec(),
                        _ => vec![],
                    };
                    *p.layout_mut() = list;
                    p.slot = None;
                    p.parent = None;
                    p.confirm = None;
                },
                cx,
            ));
        }
        body = body.child(button_group(actions)).child(button_group(vec![
            self.toolbar_button("main", "Add to main", page.parent.is_none(), |p, _| p.parent = None, cx),
            self.toolbar_button(
                "submenu",
                "New submenu",
                false,
                |p, _| {
                    p.add(Button::menu("Submenu", IconName::ChevronDown, vec![]));
                    p.parent = p.layout().len().checked_sub(1);
                },
                cx,
            ),
            self.toolbar_button("divider", "Divider", false, |p, _| p.add(Button::new("divider", IconName::Dash)), cx),
        ]));
        body = body.child(self.toolbar_field("Search", "Add command", cx));
        let query = page.value("Search", cx);
        let mut found = named(div(), "settings-toolbar-commands")
            .max_h(px(COMMANDS_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&page.commands_scroll);
        for cmd in commands::all().iter().filter(|cmd| matches(&query, cmd.title) || matches(&query, cmd.id)) {
            found = found.child(self.toolbar_button(
                &format!("add-{}", cmd.id),
                cmd.title,
                false,
                move |p, _| p.add(Button::new(cmd.id, IconName::Edit)),
                cx,
            ));
        }
        body = body.child(div().relative().child(found).child(olivin_ui::scrollbar(
            "settings-toolbar-commands-bar",
            gpui::Axis::Vertical,
            &page.commands_scroll,
        )));
        if let Some(slot) = page.slot {
            body = body.child(self.toolbar_field("Name", "Display name", cx)).child(self.icon_picker(cx)).child(
                self.toolbar_button(
                    "rename",
                    "Apply",
                    false,
                    move |p, cx| {
                        let name = p.value("Name", cx);
                        let icon = p.value("Icon", cx);
                        if toolbar::symbol(&icon).is_none() {
                            p.message = "Choose an icon".into();
                            return;
                        }
                        if let Some(b) = p.list(slot.0).and_then(|list| list.get_mut(slot.1)) {
                            b.icon = icon;
                            b.name = name;
                        }
                        p.slot = None;
                    },
                    cx,
                ),
            );
        }
        body = body.child("Drag to reorder. Drop on Add inside to move into a submenu.");
        for (i, b) in page.layout().iter().enumerate() {
            body = body.child(self.layout_row(Slot(None, i), b, cx));
            if let Some(menu) = &b.menu {
                for (j, item) in menu.iter().enumerate() {
                    body = body.child(self.layout_row(Slot(Some(i), j), item, cx));
                }
            }
        }
        body
    }
    pub(super) fn toolbar_commands(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.toolbar;
        let mut body = column();
        for r in &p.config.custom {
            let recipe = r.clone();
            let b = r.button.clone();
            let id = b.id.clone();
            body = body.child(button_group(vec![
                self.toolbar_button(
                    &format!("edit-{id}"),
                    b.title(),
                    false,
                    move |p, cx| p.edit_recipe(Some(recipe.clone()), cx),
                    cx,
                ),
                self.toolbar_button(&format!("deploy-{id}"), "Add to layout", false, move |p, _| p.add(b.clone()), cx),
                self.toolbar_button(
                    &format!("remove-{id}"),
                    "Delete",
                    false,
                    move |p, cx| {
                        p.replace_recipe(&id, None);
                        p.edit_recipe(None, cx);
                    },
                    cx,
                ),
            ]));
        }
        body = body
            .child(self.toolbar_field("ID", "Unique ID", cx))
            .child(self.toolbar_field("Name", "Name", cx))
            .child(self.icon_picker(cx));
        let draft = &p.draft;
        let mut options = vec![];
        for (key, on) in [
            ("Regex", draft.regex),
            ("Clipboard", draft.clipboard),
            ("Global", draft.global),
            ("Ignore case", draft.insensitive),
            ("Multiline", draft.multiline),
            ("Next line", draft.next),
        ] {
            if matches!(key, "Global" | "Ignore case" | "Multiline") && !draft.regex
                || key == "Next line" && draft.regex
            {
                continue;
            }
            options.push(self.toolbar_button(
                key,
                key,
                on,
                move |p, _| {
                    let r = &mut p.draft;
                    match key {
                        "Regex" => r.regex = !on,
                        "Global" => r.global = !on,
                        "Ignore case" => r.insensitive = !on,
                        "Multiline" => r.multiline = !on,
                        "Clipboard" => r.clipboard = !on,
                        _ => r.next = !on,
                    }
                },
                cx,
            ));
        }
        body = body.child(button_group(options));
        if draft.regex {
            for chunk in EXAMPLES.chunks(4) {
                body = body.child(button_group(
                    chunk
                        .iter()
                        .map(|&(name, pattern, to)| {
                            self.toolbar_button(
                                &format!("example-{name}"),
                                name,
                                false,
                                move |p, cx| {
                                    p.set("Before", pattern, cx);
                                    p.set("After", to, cx);
                                    p.set("Condition", if name == "Highlight" { "important" } else { "" }, cx);
                                },
                                cx,
                            )
                        })
                        .collect(),
                ));
            }
        }
        for (key, label) in [
            ("Before", if draft.regex { "Pattern" } else { "Prefix" }),
            ("After", if draft.regex { "Replacement" } else { "Suffix" }),
        ] {
            body = body.child(self.toolbar_field(key, label, cx));
            if !draft.regex {
                body = body.child(button_group(
                    [("Newline", "\n"), ("Tab", "\t")]
                        .into_iter()
                        .map(|(name, ch)| {
                            self.toolbar_button(
                                &format!("{key}-{name}"),
                                name,
                                false,
                                move |p, cx| p.set(key, &format!("{}{ch}", p.value(key, cx)), cx),
                                cx,
                            )
                        })
                        .collect(),
                ));
            }
        }
        if draft.regex {
            body = body.child(self.toolbar_field("Condition", "Condition", cx));
        } else if !draft.next {
            body = body.child(self.toolbar_field("Lines", "Line offset", cx)).child(self.toolbar_field(
                "Columns",
                "Char offset",
                cx,
            ));
        }
        let preview = p
            .recipe(cx)
            .and_then(|r| r.preview(&p.value("Sample", cx)))
            .unwrap_or_else(|| "Check ID, name, icon, offsets and pattern".into());
        body.child(self.toolbar_field("Sample", "Test input", cx)).child(preview).child(button_group(vec![
            self.toolbar_button(
                "save",
                "Save command",
                false,
                |p, cx| {
                    let Some(r) = p.recipe(cx) else {
                        p.message = "Invalid or duplicate command".into();
                        return;
                    };
                    let id = p.editing.take().unwrap_or_default();
                    p.replace_recipe(&id, Some(r));
                    p.edit_recipe(None, cx);
                },
                cx,
            ),
            self.toolbar_button("cancel", "Cancel", false, |p, cx| p.edit_recipe(None, cx), cx),
        ]))
    }
    pub(super) fn toolbar_transfer(&self, cx: &mut Context<Self>) -> Div {
        let confirmed = self.toolbar.confirm.as_deref() == Some("Overwrite");
        let scopes = ["All", "Layouts", "Layout", "Commands"]
            .into_iter()
            .map(|name| {
                self.toolbar_button(
                    &format!("scope-{name}"),
                    name,
                    self.toolbar.scope == name,
                    move |p, _| p.scope = name,
                    cx,
                )
            })
            .collect();
        let export = self.toolbar_button(
            "export",
            "Export and copy",
            false,
            |p, cx| {
                let text = p.export().to_string();
                p.set("JSON", &text, cx);
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                p.message = "Copied JSON".into();
            },
            cx,
        );
        let merge = self.toolbar_button("merge", "Merge", false, |p, cx| p.apply_import(true, cx), cx);
        let overwrite = self.toolbar_button(
            "overwrite",
            if confirmed { "Confirm overwrite" } else { "Overwrite" },
            confirmed,
            move |p, cx| {
                if confirmed {
                    p.apply_import(false, cx);
                } else {
                    p.confirm = Some("Overwrite".into());
                    p.message = "This replaces existing settings. Click again to confirm.".into();
                }
            },
            cx,
        );
        column()
            .child("Choose what to export, or paste JSON below. Merge updates matching IDs. Overwrite replaces included sections.")
            .child(button_group(scopes))
            .child(self.toolbar_field("JSON","Settings JSON",cx))
            .child(button_group(vec![export,merge,overwrite]))
    }
}
impl Page {
    fn apply_import(&mut self, merge: bool, cx: &App) {
        self.confirm = None;
        self.message = if self.import(&self.value("JSON", cx), merge).is_some() {
            "Imported settings"
        } else {
            "Invalid JSON or toolbar settings; nothing changed"
        }
        .into();
    }
}
