use super::*;
#[path = "settings_toolbar_layout.rs"]
mod layout;
use crate::workspace::toolbar::{self, Bar, Button, Config, Recipe};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const PAGES: [&str; 7] = ["General", "Appearance", "Colours", "Layout", "Commands", "AI", "Import / Export"];
const TARGETS: [&str; 3] = ["Top", "Following", "Fixed"];
const PRESETS: [(&str, &str, &str, u8); 5] = [
    ("Light", "#F5F8FA", "#4A5568", 18),
    ("Dark", "#2D3033", "#E2E8F0", 18),
    ("Vibrant", "#7E57C2", "#FFFFFF", 20),
    ("Minimal", "#F8F9FA", "#6B7280", 16),
    ("Elegant", "#1A2F28", "#D4AF37", 19),
];
const EXAMPLES: [(&str, &str, &str); 11] = [
    ("URLs", r"(https?://\S+)", "[link]($1)"),
    ("Dates", r"(\d{4})/(\d{2})/(\d{2})", "$1-$2-$3"),
    ("Bold", r"\b(keyword)\b", "**$1**"),
    ("Phones", r"(\d{3})(\d{3})(\d{4})", "$1-$2-$3"),
    ("Spaces", r" +", " "),
    ("HTML bold", r"<b>(.*?)</b>", "**$1**"),
    ("Quotes", r#""([^"]*)""#, "“$1”"),
    ("Aliases", r"\[\[([^|]+)\|([^\]]+)\]\]", "$2"),
    ("Empty lines", r"(?m)^\s*\n", ""),
    ("Bullets", r"(?m)^\* ", "- "),
    ("Highlight", r"(important)", "==$1=="),
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Slot(Option<usize>, usize);
struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().bg(theme(cx).surface).p_2().child(self.0.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ModelTarget {
    Default,
    Fast,
    Reasoning,
}

struct ModelList {
    version: u64,
    busy: bool,
    names: Vec<String>,
    selected: usize,
    target: ModelTarget,
    focus: gpui::FocusHandle,
    #[cfg(test)]
    offline: Option<Vec<String>>,
}

impl ModelList {
    fn new(cx: &mut Context<SettingsView>) -> Self {
        Self {
            version: 0,
            busy: false,
            names: Vec::new(),
            selected: 0,
            target: ModelTarget::Default,
            focus: cx.focus_handle().tab_stop(true),
            #[cfg(test)]
            offline: None,
        }
    }

    fn reset(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.busy = false;
        self.names.clear();
        self.selected = 0;
    }
}

fn valid_service_models(config: &Config) -> bool {
    config.valid()
        && (toolbar::ai::Format::of(&config.ai.format) != Some(toolbar::ai::Format::Gemini)
            || config.ai.model.trim().is_empty()
            || toolbar::ai::model_segment(config.ai.model.trim()).is_ok())
}

impl Page {
    fn choose_model(&mut self, value: String, cx: &mut Context<SettingsView>) {
        let mut candidate = self.config.clone();
        match self.models.target {
            ModelTarget::Default => candidate.ai.model = value.clone(),
            ModelTarget::Fast => candidate.ai.routing.fast_model = Some(value.clone()),
            ModelTarget::Reasoning => candidate.ai.routing.reasoning_model = Some(value.clone()),
        }
        if !valid_service_models(&candidate) {
            self.message = "The model is not valid for this service format.".into();
            return;
        }
        match self.models.target {
            ModelTarget::Default => {
                self.set("Model", &value, cx);
                self.config.ai.model = value;
            }
            ModelTarget::Fast => {
                self.set("Fast model", &value, cx);
                self.config.ai.routing.fast_model = Some(value);
            }
            ModelTarget::Reasoning => {
                self.set("Reasoning model", &value, cx);
                self.config.ai.routing.reasoning_model = Some(value);
            }
        }
        self.models.reset();
        self.message = "Model saved".into();
    }

    fn finish_model_lookup(&mut self, version: u64, result: Result<Vec<String>, String>) {
        if version != self.models.version {
            return;
        }
        self.models.busy = false;
        match result {
            Ok(names) if names.is_empty() => self.message = "The service listed no models.".into(),
            Ok(names) => {
                self.models.names = names;
                self.models.selected = 0;
            }
            Err(error) => self.message = error,
        }
    }
}

pub(super) struct Page {
    models: ModelList,
    pkmer_busy: bool,
    config: Config,
    page: &'static str,
    target: &'static str,
    fields: BTreeMap<&'static str, Entity<Editor>>,
    slot: Option<Slot>,
    parent: Option<usize>,
    draft: Recipe,
    editing: Option<String>,
    editing_template: Option<(usize, toolbar::Template)>,
    message: String,
    confirm: Option<String>,
    commands_scroll: gpui::ScrollHandle,
    scope: &'static str,
}
impl Page {
    pub(super) fn new(config: Config, cx: &mut Context<SettingsView>) -> Self {
        let routing = config.ai.routing.clone();
        let initial_model = config.ai.model.clone();
        let initial_endpoint = config.ai.endpoint.clone();
        let initial_temperature = config.ai.temperature.to_string();
        let initial_rewrite_min_length = config.ai.rewrite_min_length.to_string();
        let fields: BTreeMap<&'static str, Entity<Editor>> = [
            "Search",
            "Name",
            "Icon",
            "ID",
            "Before",
            "After",
            "Condition",
            "Lines",
            "Columns",
            "Sample",
            "JSON",
            "Fill",
            "Ink",
            "Colour",
            "Endpoint",
            "Model",
            "Fast model",
            "Reasoning model",
            "Temperature",
            "Minimum selection length",
            "Key",
            "Template name",
            "Template prompt",
        ]
        .into_iter()
        .map(|name| {
            let editor = cx.new(|cx| {
                Editor::single_line(if name == "Sample" { "Sample text".into() } else { String::new() }, name, cx)
            });
            let mut previous = editor.read(cx).text_version();
            cx.observe(&editor, move |this, editor, cx| {
                let current = editor.read(cx).text_version();
                if current != previous {
                    previous = current;
                    // Invalidate a pending reply. An open list belongs to the saved service
                    // and remains navigable until the user saves or dismisses it.
                    if this.toolbar.models.busy
                        && matches!(name, "Endpoint" | "Model" | "Fast model" | "Reasoning model")
                    {
                        this.toolbar.models.reset();
                    }
                }
                cx.notify();
            })
            .detach();
            (name, editor)
        })
        .collect();
        for (name, value) in [
            ("Endpoint", initial_endpoint),
            ("Model", initial_model),
            ("Fast model", routing.fast_model.unwrap_or_default()),
            ("Reasoning model", routing.reasoning_model.unwrap_or_default()),
            ("Temperature", initial_temperature),
            ("Minimum selection length", initial_rewrite_min_length),
        ] {
            if let Some(editor) = fields.get(name) {
                editor.update(cx, |editor, cx| editor.set_text(value, cx));
            }
        }
        Self {
            config,
            models: ModelList::new(cx),
            pkmer_busy: false,
            page: "General",
            target: "Top",
            fields,
            slot: None,
            parent: None,
            draft: Recipe::default(),
            editing: None,
            editing_template: None,
            message: String::new(),
            confirm: None,
            commands_scroll: gpui::ScrollHandle::new(),
            scope: "All",
        }
    }
    fn set(&self, key: &str, text: &str, cx: &mut Context<SettingsView>) {
        if let Some(view) = self.fields.get(key) {
            view.update(cx, |v, cx| v.set_text(text.to_owned(), cx));
        }
    }
    fn value(&self, key: &str, cx: &App) -> String {
        self.fields.get(key).map(|v| v.read(cx).text().to_owned()).unwrap_or_default()
    }
    fn bar(&self) -> &Bar {
        match self.target {
            "Fixed" => &self.config.fixed,
            "Following" => &self.config.following,
            _ => &self.config.top,
        }
    }
    fn bar_mut(&mut self) -> &mut Bar {
        match self.target {
            "Fixed" => &mut self.config.fixed,
            "Following" => &mut self.config.following,
            _ => &mut self.config.top,
        }
    }
    fn layout(&self) -> &[Button] {
        self.config.layout(self.bar())
    }
    fn layout_mut(&mut self) -> &mut Vec<Button> {
        if !self.config.independent {
            return &mut self.config.layout;
        }
        if self.bar().layout.is_none() {
            self.bar_mut().layout = Some(self.config.layout.clone());
        }
        self.bar_mut().layout.get_or_insert_default()
    }
    fn list(&mut self, parent: Option<usize>) -> Option<&mut Vec<Button>> {
        let list = self.layout_mut();
        match parent {
            None => Some(list),
            Some(i) => list.get_mut(i)?.menu.as_mut(),
        }
    }
    fn reorder(&mut self, from: Slot, to: Slot) {
        if from == to {
            return;
        }
        let Some(source) = self.list(from.0) else {
            return;
        };
        let Some(item) = source.get(from.1) else {
            return;
        };
        if item.menu.is_some() && to.0.is_some() {
            self.message = "Submenus cannot be nested".into();
            return;
        }
        let item = source.remove(from.1);
        let target = to.0.map(|i| if from.0.is_none() && from.1 < i { i - 1 } else { i });
        if let Some(list) = self.list(target) {
            list.insert(to.1.min(list.len()), item);
        }
        self.slot = None;
        self.parent = None;
    }
    fn add(&mut self, item: Button) {
        let parent = if item.menu.is_some() { None } else { self.parent };
        if let Some(list) = self.list(parent) {
            if item.menu.is_none() && item.id != "divider" && list.iter().any(|b| b.id == item.id) {
                self.message = "Command already in this list".into();
                return;
            }
            list.push(item);
            self.message = "Added command".into();
        }
    }
    fn edit_template(&mut self, index: Option<usize>, cx: &mut Context<SettingsView>) {
        self.editing_template = index.and_then(|i| self.config.ai.templates.get(i).cloned().map(|t| (i, t)));
        let template = self.editing_template.as_ref().map(|(_, t)| t);
        self.set("Template name", template.map_or("", |t| t.name.as_str()), cx);
        self.set("Template prompt", template.map_or("", |t| t.prompt.as_str()), cx);
    }
    fn save_template(&mut self, cx: &mut Context<SettingsView>) {
        let name = self.value("Template name", cx);
        let prompt = self.value("Template prompt", cx);
        let (name, prompt) = (name.trim(), prompt.trim());
        if name.is_empty() || prompt.is_empty() {
            self.message = "Name the template and write its prompt".into();
            return;
        }
        let template = toolbar::Template::new(name, prompt);
        if let Some((index, original)) = &self.editing_template {
            // An import or removal may have changed the list while the form was open.
            let Some(current) = self.config.ai.templates.get_mut(*index).filter(|t| *t == original) else {
                self.message = "The template changed. Cancel and select it again.".into();
                return;
            };
            *current = template;
            self.message = "Template updated".into();
        } else {
            self.config.ai.templates.push(template);
            self.message = "Template added".into();
        }
        self.edit_template(None, cx);
    }
    fn edit_recipe(&mut self, recipe: Option<Recipe>, cx: &mut Context<SettingsView>) {
        self.editing = recipe.as_ref().map(|r| r.button.id.clone());
        let r = recipe.unwrap_or_default();
        for (key, value) in [
            ("ID", r.button.id.trim_start_matches("custom:")),
            ("Name", &r.button.name),
            ("Before", &r.before),
            ("After", &r.after),
            ("Condition", &r.condition),
            ("Icon", &r.button.icon),
        ] {
            self.set(key, value, cx);
        }
        self.set("Lines", &r.lines.to_string(), cx);
        self.set("Columns", &r.columns.to_string(), cx);
        self.draft = r;
    }
    fn recipe(&self, cx: &App) -> Option<Recipe> {
        let mut r = self.draft.clone();
        r.button.id = format!("custom:{}", self.value("ID", cx));
        r.button.name = self.value("Name", cx);
        r.button.icon = self.value("Icon", cx);
        r.before = self.value("Before", cx);
        r.after = self.value("After", cx);
        r.condition = self.value("Condition", cx);
        r.lines = self.value("Lines", cx).parse().ok()?;
        r.columns = self.value("Columns", cx).parse().ok()?;
        (r.valid()
            && !self
                .config
                .custom
                .iter()
                .any(|old| old.button.id == r.button.id && Some(&old.button.id) != self.editing.as_ref()))
        .then_some(r)
    }
    fn replace_recipe(&mut self, id: &str, replacement: Option<Recipe>) {
        self.config.custom.retain(|r| r.button.id != id);
        let change = |b: &mut Button| {
            if b.id != id {
                return true;
            }
            if let Some(recipe) = &replacement {
                *b = recipe.button.clone();
                true
            } else {
                false
            }
        };
        for list in std::iter::once(&mut self.config.layout).chain(
            [&mut self.config.top.layout, &mut self.config.following.layout, &mut self.config.fixed.layout]
                .into_iter()
                .flatten(),
        ) {
            list.retain_mut(change);
            for menu in list.iter_mut().filter_map(|b| b.menu.as_mut()) {
                menu.retain_mut(change);
            }
        }
        self.config.custom.extend(replacement);
    }
    fn export(&self) -> Value {
        match self.scope {
            "Commands" => json!({"custom":self.config.custom}),
            "Layout" => json!({"layout":self.layout()}),
            "Layouts" => {
                json!({"layout":self.config.layout,"top":self.config.top,"following":self.config.following,"fixed":self.config.fixed,"independent":self.config.independent})
            }
            _ => json!(self.config),
        }
    }
    fn import(&mut self, text: &str, merge: bool) -> Option<()> {
        let value: Value = serde_json::from_str(text).ok()?;
        let fields = value.as_object()?;
        if fields.is_empty() {
            return None;
        }
        let mut next = json!(self.config);
        let dest = next.as_object_mut()?;
        let single_layout = fields.len() == 1 && fields.contains_key("layout") && self.config.independent;
        if single_layout {
            dest.insert("layout".into(), json!(self.layout()));
        }
        for (key, value) in fields {
            let old = dest.get_mut(key)?;
            if merge && matches!(key.as_str(), "custom" | "layout") {
                let list = old.as_array_mut()?;
                for item in value.as_array()? {
                    let id = |v: &Value| {
                        if key == "custom" { v.pointer("/button/id").cloned() } else { v.get("id").cloned() }
                    };
                    if let Some(entry) = list.iter_mut().find(|e| {
                        id(e) == id(item) && !matches!(item.get("id").and_then(Value::as_str), Some("menu" | "divider"))
                    }) {
                        *entry = item.clone();
                    } else {
                        list.push(item.clone());
                    }
                }
            } else {
                *old = value.clone();
            }
        }
        let mut config = Config::parse(next)?;
        // Importing settings is not agreement to send data to a service.
        config.ai.consent = self.config.ai.consent;
        if single_layout {
            let layout = std::mem::replace(&mut config.layout, self.config.layout.clone());
            self.config = config;
            *self.layout_mut() = layout;
        } else {
            self.config = config;
        }
        self.parent = None;
        self.slot = None;
        Some(())
    }
}

impl SettingsView {
    pub(crate) fn open_toolbar_page(&mut self, page: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.toolbar.page = page;
        if page == "Appearance" && self.toolbar.config.fixed.enabled {
            self.toolbar.target = "Fixed";
        }
        self.open(Section::Toolbar, window, cx);
    }
    fn toolbar_save(&self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Toolbar(Box::new(self.toolbar.config.clone())));
        cx.notify();
    }
    fn toolbar_button(
        &self,
        key: &str,
        label: impl Into<SharedString>,
        chosen: bool,
        change: impl Fn(&mut Page, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.button(
            &format!("settings-toolbar-{key}"),
            label,
            chosen,
            move |this, _, cx| {
                let old = this.toolbar.config.clone();
                this.toolbar.message.clear();
                change(&mut this.toolbar, cx);
                let service_changed = old.ai.format != this.toolbar.config.ai.format
                    || old.ai.endpoint != this.toolbar.config.ai.endpoint;
                if service_changed {
                    this.toolbar.config.ai.consent = false;
                }
                if service_changed || !this.toolbar.config.ai.on() {
                    this.toolbar.models.reset();
                }
                if old != this.toolbar.config {
                    this.toolbar_save(cx);
                }
                cx.notify();
            },
            cx,
        )
    }
    fn toolbar_field(&self, name: &'static str, label: &'static str, cx: &App) -> Div {
        let colors = theme(cx);
        div().flex().gap_2().items_center().child(div().w(px(124.)).child(label)).child(
            named(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .bg(colors.background)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(RADIUS_S),
                format!("settings-toolbar-{name}"),
            )
            .children(self.toolbar.fields.get(name).cloned()),
        )
    }
    pub(super) fn toolbar_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let page = &self.toolbar;
        let config = &page.config;
        let mut result = vec![Item::Custom(
            button_group(
                PAGES
                    .into_iter()
                    .map(|name| {
                        self.toolbar_button(
                            name,
                            name,
                            name == page.page,
                            move |p, cx| {
                                p.page = name;
                                p.confirm = None;
                                p.slot = None;
                                p.parent = None;
                                if name == "Commands" {
                                    p.edit_recipe(None, cx);
                                }
                                if name == "Layout" {
                                    p.set("Search", "", cx);
                                }
                            },
                            cx,
                        )
                    })
                    .collect(),
            )
            .into_any_element(),
        )];
        if !page.message.is_empty() {
            result.push(Item::Custom(
                div().text_color(theme(cx).accent_text).child(page.message.clone()).into_any_element(),
            ));
        }
        if matches!(page.page, "Appearance" | "Layout" | "Commands" | "Import / Export") {
            result.push(Item::Custom(
                button_group(
                    TARGETS
                        .into_iter()
                        .map(|name| {
                            self.toolbar_button(
                                name,
                                name,
                                name == page.target,
                                move |p, _| {
                                    p.target = name;
                                    p.slot = None;
                                    p.parent = None;
                                    p.confirm = None;
                                },
                                cx,
                            )
                        })
                        .collect(),
                )
                .into_any_element(),
            ));
        }
        match page.page {
            "General" => {
                for (key, label, on) in [
                    ("enabled", "Editing toolbar", config.enabled),
                    ("top", "Top", config.top.enabled),
                    ("following", "Following", config.following.enabled),
                    ("fixed", "Fixed", config.fixed.enabled),
                    ("independent", "Independent layouts", config.independent),
                ] {
                    result.push(Item::row(
                        key,
                        label,
                        match key {
                            "enabled" => "Show editing controls on notes without changing the layout.",
                            "top" => "Above the note.",
                            "fixed" => "At a fixed offset inside the note.",
                            "following" => "Beside selected text, or on a quick middle click.",
                            _ => "Give each position its own list, starting with the shared layout.",
                        },
                        self.switch(
                            &format!("settings-toolbar-{key}"),
                            on,
                            move |this, _, cx| {
                                let c = &mut this.toolbar.config;
                                match key {
                                    "enabled" => c.enabled = !on,
                                    "top" => c.top.enabled = !on,
                                    "following" => c.following.enabled = !on,
                                    "fixed" => c.fixed.enabled = !on,
                                    _ => c.independent = !on,
                                }
                                this.toolbar_save(cx);
                            },
                            cx,
                        ),
                    ));
                }
            }
            "Appearance" => result.push(Item::Custom(self.toolbar_appearance(window, cx).into_any_element())),
            "Colours" => result.push(Item::Custom(self.toolbar_colours(cx).into_any_element())),
            "Layout" => result.push(Item::Custom(self.toolbar_layout(cx).into_any_element())),
            "Commands" => result.push(Item::Custom(self.toolbar_commands(cx).into_any_element())),
            "AI" => result.push(Item::Custom(self.toolbar_ai(cx).into_any_element())),
            _ => result.push(Item::Custom(self.toolbar_transfer(cx).into_any_element())),
        }
        result
    }
    fn toolbar_appearance(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let page = &self.toolbar;
        let bar = page.bar();
        let colors = theme(cx).clone();
        let mut body = column().child(button_group(
            ["Default", "Tiny", "Glass", "Custom"]
                .into_iter()
                .map(|name| {
                    self.toolbar_button(name, name, name == bar.style, move |p, _| p.bar_mut().style = name.into(), cx)
                })
                .collect(),
        ));
        let mut preview = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .p_2()
            .rounded(RADIUS_S)
            .overflow_hidden()
            .bg(toolbar::color(&bar.fill).unwrap_or(colors.surface.opacity(0.7)));
        for (index, item) in page.layout().iter().enumerate() {
            preview = preview.child(
                named(div(), format!("settings-toolbar-example-{index}")).child(
                    icon(item.symbol())
                        .size(px(f32::from(bar.size)))
                        .text_color(toolbar::color(&bar.ink).unwrap_or(colors.text)),
                ),
            );
        }
        body = body.child(preview);
        if page.target == "Top" {
            body = body.child(button_group(vec![
                self.toolbar_button("hide", "Auto-hide", bar.hide, |p, _| p.bar_mut().hide = !p.bar().hide, cx),
                self.toolbar_button("center", "Centred", bar.center, |p, _| p.bar_mut().center = !p.bar().center, cx),
            ]));
        }
        let width = f32::from(window.viewport_size().width) as i32;
        let height = f32::from(window.viewport_size().height) as i32;
        for (key, value, step, min, max) in [
            ("Size", i32::from(bar.size), 1, 12, 32),
            ("Columns", i32::from(bar.columns), 1, 1, 32),
            ("Horizontal", bar.x, 10, -width / 2, width / 2),
            ("Vertical", bar.y, 5, -height, height / 3),
        ] {
            if (key == "Columns" && page.target == "Top")
                || (matches!(key, "Horizontal" | "Vertical") && page.target != "Fixed")
            {
                continue;
            }
            let adjust = |delta: i32, label: &str, cx: &mut Context<Self>| {
                self.toolbar_button(
                    &format!("{key}-{label}"),
                    label.to_owned(),
                    false,
                    move |p, _| {
                        let bar = p.bar_mut();
                        let n = value.saturating_add(delta).clamp(min, max);
                        match key {
                            "Size" => {
                                bar.size = n as u8;
                                bar.style = "Custom".into();
                            }
                            "Columns" => bar.columns = n as u8,
                            "Horizontal" => bar.x = n,
                            _ => bar.y = n,
                        }
                    },
                    cx,
                )
            };
            body = body.child(
                div()
                    .flex()
                    .justify_between()
                    .child(format!("{key}: {value}"))
                    .child(button_group(vec![adjust(-step, "−", cx), adjust(step, "+", cx)])),
            );
        }
        body.child(self.toolbar_field("Fill", "Background", cx))
            .child(self.toolbar_field("Ink", "Icon colour", cx))
            .child(button_group(vec![
                self.toolbar_button(
                    "apply",
                    "Apply colours",
                    false,
                    |p, cx| {
                        let fill = p.value("Fill", cx);
                        let ink = p.value("Ink", cx);
                        if [&fill, &ink].iter().all(|s| s.is_empty() || toolbar::color(s).is_some()) {
                            let bar = p.bar_mut();
                            bar.fill = fill;
                            bar.ink = ink;
                            bar.style = "Custom".into();
                        } else {
                            p.message = "Use #RRGGBB or #RRGGBBAA".into();
                        }
                    },
                    cx,
                ),
                self.toolbar_button(
                    "reset",
                    "Reset",
                    false,
                    |p, _| {
                        let bar = p.bar_mut();
                        *bar = Bar { enabled: bar.enabled, layout: bar.layout.take(), ..Default::default() };
                    },
                    cx,
                ),
            ]))
            .child(button_group(
                PRESETS
                    .into_iter()
                    .map(|(name, fill, ink, size)| {
                        self.toolbar_button(
                            name,
                            name,
                            false,
                            move |p, _| {
                                let b = p.bar_mut();
                                b.style = "Custom".into();
                                b.fill = fill.into();
                                b.ink = ink.into();
                                b.size = size;
                            },
                            cx,
                        )
                    })
                    .collect(),
            ))
    }
    fn toolbar_colours(&self, cx: &mut Context<Self>) -> Div {
        let mut body = column()
            .child(self.toolbar_field("Colour", "Hex colour", cx))
            .child("Enter #RRGGBB or #RRGGBBAA, then choose a slot to replace.");
        for (name, values) in [("Font", &self.toolbar.config.fonts), ("Background", &self.toolbar.config.backgrounds)] {
            body = body.child(name);
            for (i, value) in values.iter().enumerate() {
                let mut swatch = div().size(px(22.)).rounded(RADIUS_S);
                if let Some(tint) = toolbar::color(value) {
                    swatch = swatch.bg(tint);
                }
                body = body.child(div().flex().items_center().gap_2().child(swatch).child(value.clone()).child(
                    self.toolbar_button(
                        &format!("slot-{name}-{i}"),
                        "Set",
                        false,
                        move |p, cx| {
                            let value = p.value("Colour", cx);
                            if toolbar::color(&value).is_none() {
                                p.message = "Invalid colour".into();
                                return;
                            }
                            let list = if name == "Font" { &mut p.config.fonts } else { &mut p.config.backgrounds };
                            if let Some(slot) = list.get_mut(i) {
                                *slot = value;
                            }
                        },
                        cx,
                    ),
                ));
            }
            body = body.child(self.toolbar_button(
                &format!("reset-{name}"),
                "Reset slots",
                false,
                move |p, _| {
                    if name == "Font" {
                        p.config.fonts = toolbar::FONT.map(String::from);
                    } else {
                        p.config.backgrounds = toolbar::BACKGROUND.map(String::from);
                    }
                },
                cx,
            ));
        }
        body
    }
    #[cfg(test)]
    pub(crate) fn model_choices_for_test(&mut self, names: Vec<String>) {
        self.toolbar.models.offline = Some(names);
    }

    #[cfg(test)]
    pub(crate) fn pending_model_lookup_for_test(&mut self) -> u64 {
        self.toolbar.models.reset();
        self.toolbar.models.busy = true;
        self.toolbar.models.version
    }

    #[cfg(test)]
    pub(crate) fn finish_model_lookup_for_test(&mut self, version: u64) {
        self.toolbar.finish_model_lookup(version, Ok(vec!["stale-model".into()]));
    }

    #[cfg(test)]
    pub(crate) fn has_model_choices_for_test(&self) -> bool {
        !self.toolbar.models.names.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn model_list_focus_for_test(&self) -> gpui::FocusHandle {
        self.toolbar.models.focus.clone()
    }

    #[cfg(test)]
    pub(crate) fn selected_model_for_test(&self) -> Option<&str> {
        self.toolbar.models.names.get(self.toolbar.models.selected).map(String::as_str)
    }

    #[cfg(test)]
    pub(crate) fn toolbar_value_for_test(&self, key: &str, app: &gpui::App) -> String {
        self.toolbar.value(key, app)
    }

    fn discover_models(page: &mut Page, cx: &mut Context<Self>) {
        if page.models.busy {
            return;
        }
        let ai = &page.config.ai;
        if !ai.on() {
            page.message = "Enable the writing assistant and consent before contacting the service.".into();
            return;
        }
        let endpoint = ai.endpoint.trim().to_owned();
        let typed = page.value("Endpoint", cx);
        if !typed.trim().is_empty() && typed.trim() != endpoint {
            page.message = "Save the endpoint before looking up its models.".into();
            return;
        }
        let Some(format) = toolbar::ai::Format::of(&ai.format) else {
            page.message = "Choose a service format first.".into();
            return;
        };
        if let Err(error) = toolbar::ai::endpoint_url(&endpoint) {
            page.message = error;
            return;
        }
        page.models.reset();
        page.models.busy = true;
        let version = page.models.version;
        #[cfg(test)]
        let offline = page.models.offline.clone();
        let work = cx.background_spawn(async move {
            #[cfg(test)]
            if let Some(names) = offline {
                return Ok(names);
            }
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "Could not start the model lookup.".to_owned())?;
            runtime.block_on(toolbar::ai::model_request::discover(format, endpoint))
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.toolbar.finish_model_lookup(version, result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn model_list_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.toolbar.models.names.is_empty() && key != "escape" && key != "tab" {
            return;
        }
        match key {
            "tab" => {
                window.focus(&self.focus);
            }
            "up" => {
                self.toolbar.models.selected = self.toolbar.models.selected.saturating_sub(1);
            }
            "down" => {
                self.toolbar.models.selected =
                    (self.toolbar.models.selected + 1).min(self.toolbar.models.names.len() - 1);
            }
            "enter" => {
                if let Some(value) = self.toolbar.models.names.get(self.toolbar.models.selected).cloned()
                    && self.toolbar.config.ai.on()
                {
                    let before = self.toolbar.config.clone();
                    self.toolbar.choose_model(value, cx);
                    if before != self.toolbar.config {
                        self.toolbar_save(cx);
                    }
                }
            }
            "escape" => {
                self.toolbar.models.reset();
                self.toolbar.message = "Model list closed.".into();
            }
            _ => return,
        }
        if self.toolbar.models.names.is_empty() {
            window.focus(&self.focus);
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
    }

    fn model_choices(&self, cx: &mut Context<Self>) -> Div {
        let list = &self.toolbar.models;
        let mut choices = div().flex().flex_col().gap_1().child(button_group(vec![
            self.button(
                "settings-toolbar-ai-models",
                if list.busy { "Looking up models…" } else { "List models" },
                false,
                |this, window, cx| {
                    this.toolbar.message.clear();
                    Self::discover_models(&mut this.toolbar, cx);
                    if this.toolbar.models.busy {
                        window.focus(&this.toolbar.models.focus);
                    }
                    cx.notify();
                },
                cx,
            ),
            self.toolbar_button(
                "ai-model-target-default",
                "Default",
                list.target == ModelTarget::Default,
                |page, _| page.models.target = ModelTarget::Default,
                cx,
            ),
            self.toolbar_button(
                "ai-model-target-fast",
                "Fast",
                list.target == ModelTarget::Fast,
                |page, _| page.models.target = ModelTarget::Fast,
                cx,
            ),
            self.toolbar_button(
                "ai-model-target-reasoning",
                "Reasoning",
                list.target == ModelTarget::Reasoning,
                |page, _| page.models.target = ModelTarget::Reasoning,
                cx,
            ),
        ]));
        {
            let mut rows = div()
                .id("ai-model-results")
                .max_h(px(144.))
                .overflow_y_scroll()
                .track_focus(&list.focus)
                .on_action(cx.listener(|view, _: &CommitField, window, cx| view.model_list_key("enter", window, cx)))
                .on_action(
                    cx.listener(|view, _: &EscapeSettings, window, cx| view.model_list_key("escape", window, cx)),
                )
                .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                    view.model_list_key(event.keystroke.key.as_str(), window, cx)
                }));
            for (index, model) in list.names.iter().enumerate() {
                let value = model.clone();
                let version = list.version;
                let target = list.target;
                rows = rows.child(
                    self.toolbar_button(
                        &format!("ai-model-{index}"),
                        model.clone(),
                        index == list.selected || *model == self.toolbar.config.ai.model,
                        move |page, cx| {
                            if page.models.version == version && page.config.ai.on() {
                                page.models.target = target;
                                page.choose_model(value.clone(), cx);
                            }
                        },
                        cx,
                    )
                    .truncate(),
                );
            }
            choices = choices.child(rows);
        }
        choices
    }

    #[cfg(test)]
    pub(crate) fn pkmer_message_for_test(&self) -> &str {
        &self.toolbar.message
    }

    fn pkmer_login(&mut self, cx: &mut Context<Self>) {
        if self.toolbar.pkmer_busy {
            return;
        }
        if cfg!(test) {
            self.toolbar.message = "PKMer test sign-in requested.".into();
            cx.notify();
        } else {
            let (url, login) = match toolbar::ai::pkmer::begin() {
                Ok(login) => login,
                Err(error) => {
                    self.toolbar.message = error;
                    cx.notify();
                    return;
                }
            };
            self.toolbar.pkmer_busy = true;
            self.toolbar.message = "Complete PKMer sign-in in your browser.".into();
            cx.open_url(&url);
            let work = cx.background_spawn(async move { login.finish() });
            cx.spawn(async move |this, cx| {
                let result = work.await;
                this.update(cx, |this, cx| {
                    this.toolbar.pkmer_busy = false;
                    this.toolbar.message = match result {
                        Ok(()) => "PKMer sign-in complete.".into(),
                        Err(error) => error,
                    };
                    cx.notify();
                })
                .ok();
            })
            .detach();
            cx.notify();
        }
    }

    fn pkmer_logout(&mut self, cx: &mut Context<Self>) {
        if self.toolbar.pkmer_busy {
            return;
        }
        let result = if cfg!(test) { Ok(()) } else { toolbar::ai::pkmer::logout() };
        self.toolbar.message = match result {
            Ok(()) => "PKMer signed out.".into(),
            Err(error) => error,
        };
        cx.notify();
    }

    fn toolbar_ai(&self, cx: &mut Context<Self>) -> Div {
        let ai = &self.toolbar.config.ai;
        let endpoint = if ai.endpoint.trim().is_empty() { "not set".to_owned() } else { ai.endpoint.trim().to_owned() };
        let model = if ai.model.trim().is_empty() {
            "the default of the format".to_owned()
        } else {
            ai.model.trim().to_owned()
        };
        let mut body = column()
            .child("The writing assistant is optional and starts off. Nothing leaves this computer until it is on and you agree to send the selection.")
            .child(button_group(vec![
                self.button("settings-toolbar-ai-pkmer-login", "Sign in to PKMer", false, |this, _, cx| this.pkmer_login(cx), cx),
                self.button("settings-toolbar-ai-pkmer-logout", "Sign out of PKMer", false, |this, _, cx| this.pkmer_logout(cx), cx),
            ]))
            .child(button_group(vec![
                self.toolbar_button("ai-enabled", "Writing assistant", ai.enabled, |p, _| {
                    p.config.ai.enabled = !p.config.ai.enabled;
                }, cx),
                self.toolbar_button("ai-selection-menu", "AI tools in the right-click menu", ai.selection_menu, |p, _| {
                    p.config.ai.selection_menu = !p.config.ai.selection_menu;
                }, cx),
            ]))
            .child(button_group(vec![self.toolbar_button(
                "ai-consent",
                "I agree to send the selection to the service",
                ai.consent,
                |p, _| p.config.ai.consent = !p.config.ai.consent,
                cx,
            )]))
            .child(button_group(vec![self.toolbar_button(
                "ai-inline-pause",
                "Send up to 600 characters for suggestions after a typing pause",
                ai.inline_after_pause,
                |p, _| p.config.ai.inline_after_pause = !p.config.ai.inline_after_pause,
                cx,
            )]))
            .child(button_group(vec![self.toolbar_button(
                "ai-rewrite-enabled",
                "Show rewrite actions on selected text (off by default)",
                ai.rewrite_enabled,
                |p, _| p.config.ai.rewrite_enabled = !p.config.ai.rewrite_enabled,
                cx,
            )]))
            .child("Rewrite actions only send text when clicked. Minimum selection length is measured in characters (1–100000).")
            .child(self.toolbar_field("Minimum selection length", "Minimum selection length", cx))
            .child(button_group(vec![self.toolbar_button(
                "ai-rewrite-min-save",
                "Save minimum selection length",
                false,
                |p, cx| {
                    let value = p.value("Minimum selection length", cx);
                    let value = value.trim();
                    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                        p.message = "The minimum selection length must be a whole number".into();
                        return;
                    }
                    let length = value.parse::<usize>().unwrap_or(100_000).clamp(1, 100_000);
                    p.config.ai.rewrite_min_length = length;
                    p.set("Minimum selection length", &length.to_string(), cx);
                    p.message = "The minimum selection length is saved".into();
                },
                cx,
            )]))
            .child("Service")
            .child(button_group(
                toolbar::ai::FORMATS
                    .into_iter()
                    .map(|name| {
                        self.toolbar_button(
                            &format!("ai-format-{name}"),
                            name,
                            name.eq_ignore_ascii_case(&ai.format),
                            move |p, _| {
                                let mut candidate = p.config.clone();
                                candidate.ai.format = name.to_owned();
                                if valid_service_models(&candidate) {
                                    p.config = candidate;
                                } else {
                                    p.message = "The saved model is not valid for this service format.".into();
                                }
                            },
                            cx,
                        )
                    })
                    .collect(),
            ))
            .child(format!("Endpoint: {endpoint}"))
            .child(format!("Model: {model}"))
            .child(format!("Temperature: {}", ai.temperature))
            .child(self.toolbar_field("Endpoint", "Endpoint", cx))
            .child(self.toolbar_field("Model", "Model", cx))
            .child(self.toolbar_field("Fast model", "Fast model", cx))
            .child(self.toolbar_field("Reasoning model", "Reasoning model", cx))
            .child("Fast and reasoning models are optional. Leave either empty to use the default model above.")
            .child(self.model_choices(cx))
            .child(self.toolbar_field("Temperature", "Temperature", cx))
            .child(button_group(vec![self.toolbar_button(
                "ai-service",
                "Save the service",
                false,
                |p, cx| {
                    let endpoint = p.value("Endpoint", cx).trim().to_owned();
                    let model = p.value("Model", cx).trim().to_owned();
                    let fast_model = p.value("Fast model", cx).trim().to_owned();
                    let reasoning_model = p.value("Reasoning model", cx).trim().to_owned();
                    let temperature = p.value("Temperature", cx).trim().to_owned();
                    let temperature = if temperature.is_empty() {
                        0.2
                    } else {
                        let Ok(value) = temperature.parse::<f32>() else {
                            p.message = "The temperature must be a number from 0 to 2".into();
                            return;
                        };
                        value
                    };
                    if !(0.0..=2.0).contains(&temperature) {
                        p.message = "The temperature must be a number from 0 to 2".into();
                        return;
                    }
                    if !endpoint.is_empty()
                        && let Err(error) = toolbar::ai::endpoint_url(&endpoint)
                    {
                        // The message is ours, so it repeats no part of what was typed.
                        p.message = error;
                        return;
                    }
                    let mut candidate = p.config.clone();
                    candidate.ai.endpoint = endpoint;
                    candidate.ai.model = model;
                    candidate.ai.routing.fast_model = (!fast_model.is_empty()).then_some(fast_model);
                    candidate.ai.routing.reasoning_model = (!reasoning_model.is_empty()).then_some(reasoning_model);
                    candidate.ai.temperature = temperature;
                    if !valid_service_models(&candidate) {
                        p.message = "The model is not valid for this service format.".into();
                        return;
                    }
                    p.config = candidate;
                    p.message = "The service is saved".into();
                },
                cx,
            )]))
            .child("The key is kept in the system credential store, never in the settings file.")
            .child(self.toolbar_field("Key", "Key", cx))
            .child(button_group(vec![
                self.toolbar_button("ai-key", "Save the key", false, |p, cx| {
                    p.models.reset();
                    let endpoint = p.config.ai.endpoint.trim().to_owned();
                    if endpoint.is_empty() {
                        p.message = "Save the endpoint of the service first".into();
                        return;
                    }
                    let key = p.value("Key", cx);
                    match toolbar::ai::write_key(&endpoint, &key) {
                        Ok(()) => p.message = "The key is in the system credential store".into(),
                        Err(error) => p.message = error,
                    }
                }, cx),
                self.toolbar_button("ai-key-clear", "Forget the key", false, |p, _| {
                    p.models.reset();
                    let endpoint = p.config.ai.endpoint.trim().to_owned();
                    if endpoint.is_empty() {
                        p.message = "Save the endpoint of the service first".into();
                        return;
                    }
                    match toolbar::ai::clear_key(&endpoint) {
                        Ok(()) => p.message = "The key is forgotten".into(),
                        Err(error) => p.message = error,
                    }
                }, cx),
            ]))
            .child("Ask the assistant to test the service from its dialog, or with the command AI: Test the connection.")
            .child("Templates")
            .child("Use {{selection}} for selected text, {{note}} for the path, {{title}} for the file name and {{date}} for today.");
        for (index, template) in ai.templates.iter().enumerate() {
            body = body.child(
                div()
                    .flex()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().truncate().child(format!("{}: {}", template.name, template.prompt)))
                    .child(self.toolbar_button(
                        &format!("ai-template-edit-{index}"),
                        "Edit",
                        self.toolbar.editing_template.as_ref().is_some_and(|(i, _)| *i == index),
                        move |p, cx| p.edit_template(Some(index), cx),
                        cx,
                    ))
                    .child(self.toolbar_button(
                        &format!("ai-template-remove-{index}"),
                        "Remove",
                        false,
                        move |p, cx| {
                            if index < p.config.ai.templates.len() {
                                p.config.ai.templates.remove(index);
                                if let Some((i, _)) = &mut p.editing_template {
                                    if index < *i {
                                        *i -= 1;
                                    } else if index == *i {
                                        p.edit_template(None, cx);
                                    }
                                }
                            }
                        },
                        cx,
                    )),
            );
        }
        let editing = self.toolbar.editing_template.is_some();
        let mut actions = vec![self.toolbar_button(
            if editing { "ai-template-save" } else { "ai-template-add" },
            if editing { "Save changes" } else { "Add template" },
            false,
            Page::save_template,
            cx,
        )];
        if editing {
            actions.push(self.toolbar_button(
                "ai-template-cancel",
                "Cancel",
                false,
                |p, cx| p.edit_template(None, cx),
                cx,
            ));
        }
        body = body
            .child(self.toolbar_field("Template name", "Name", cx))
            .child(self.toolbar_field("Template prompt", "Prompt", cx))
            .child(button_group(actions));
        if !ai.recent.is_empty() {
            body = body.child("Recent prompts");
            for (index, prompt) in ai.recent.iter().enumerate() {
                body = body.child(
                    named(div().text_size(olivin_ui::FONT_UI_SMALLER), format!("settings-toolbar-ai-recent-{index}"))
                        .child(prompt.clone()),
                );
            }
        }
        body
    }
}
fn column() -> Div {
    div().flex().flex_col().gap_2().py_2()
}
