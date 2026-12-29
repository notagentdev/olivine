use crate::commands;
use olivin_ui::IconName;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const FONT: [&str; 5] = ["#D83931", "#DE7802", "#245BDB", "#6425D0", "#646A73"];
pub const BACKGROUND: [&str; 5] = ["#FFB78B8C", "#CDF4698C", "#A0CCF68C", "#F0A7D88C", "#ADEFEF8C"];
/// How many of the last prompts the writing assistant keeps for reuse.
pub const RECENT: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub enabled: bool,
    pub top: Bar,
    pub following: Bar,
    pub fixed: Bar,
    pub independent: bool,
    pub layout: Vec<Button>,
    pub custom: Vec<Recipe>,
    pub font: String,
    pub background: String,
    pub fonts: [String; 5],
    pub backgrounds: [String; 5],
    #[serde(default)]
    pub ai: Ai,
}
/// The optional writing assistant: off until the user turns it on and agrees to
/// send the selection to a service.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ai {
    pub enabled: bool,
    pub consent: bool,
    #[serde(default)]
    pub inline_after_pause: bool,
    /// Whether rewrite actions may be offered automatically for a selection.
    #[serde(default)]
    pub rewrite_enabled: bool,
    /// The minimum number of characters in a selection eligible for rewriting.
    #[serde(default = "default_rewrite_min_length")]
    pub rewrite_min_length: usize,
    pub format: String,
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub routing: super::ai::routing::Preference,
    pub temperature: f32,
    pub selection_menu: bool,
    pub recent: Vec<String>,
    pub templates: Vec<Template>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub name: String,
    pub prompt: String,
}
impl Template {
    pub fn new(name: &str, prompt: &str) -> Self {
        Self { name: name.into(), prompt: prompt.into() }
    }
}
impl Default for Ai {
    fn default() -> Self {
        Self {
            enabled: false,
            consent: false,
            inline_after_pause: false,
            rewrite_enabled: false,
            rewrite_min_length: default_rewrite_min_length(),
            format: "OpenAI".into(),
            endpoint: String::new(),
            model: String::new(),
            routing: super::ai::routing::Preference::default(),
            temperature: 0.2,
            selection_menu: true,
            recent: Vec::new(),
            templates: examples(),
        }
    }
}
/// The prompts a new assistant starts from, in the order the settings show them.
///
/// The first one belongs to writing, the next ones show what the placeholders
/// `{{selection}}`, `{{note}}`, `{{title}}` and `{{date}}` are for.
fn examples() -> Vec<Template> {
    vec![
        Template::new("Copy edit", "Rewrite the selection so a busy reader understands it in one read."),
        Template::new(
            "Notes",
            "Turn the selection into notes: a heading, then a bullet list of the decisions it makes.",
        ),
        Template::new("Explain", "Explain this passage of {{note}} for someone new to the subject."),
        Template::new(
            "Key points",
            "List the key points of {{selection}} as Markdown bullets in the order they appear in {{title}}.",
        ),
        Template::new(
            "Tasks",
            "Turn {{selection}} into Markdown checkboxes. Keep stated deadlines. Use `📅 {{date}}` for tasks due today.",
        ),
        Template::new(
            "Dataview",
            "Write a fenced Dataview query for {{note}}. Show a table of notes in its folder whose `status` differs from `done`.",
        ),
        Template::new(
            "Templater",
            "Create a Templater template for {{title}}. Use Templater placeholders for the date and file name, then include {{selection}} under its original headings.",
        ),
        Template::new(
            "Mermaid",
            "Draw {{selection}} as a fenced Mermaid flowchart. Connect each step in the order given in {{title}}.",
        ),
        Template::new(
            "YAML",
            "Write YAML front matter for {{title}} between two `---` lines. Include `date: {{date}}` and any tags or status given in {{selection}}.",
        ),
        Template::new(
            "Callouts",
            "Start a callout with `> [!note] {{title}}`. Quote the first paragraph of {{selection}} below it.",
        ),
    ]
}
fn default_rewrite_min_length() -> usize {
    1
}
impl Ai {
    /// True only when the user turned the assistant on and agreed to the request.
    pub fn on(&self) -> bool {
        self.enabled && self.consent
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bar {
    pub enabled: bool,
    pub layout: Option<Vec<Button>>,
    pub style: String,
    pub size: u8,
    pub ink: String,
    pub fill: String,
    pub columns: u8,
    pub x: i32,
    pub y: i32,
    pub center: bool,
    pub hide: bool,
}
impl Default for Bar {
    fn default() -> Self {
        Self {
            enabled: false,
            layout: None,
            style: "Default".into(),
            size: 18,
            ink: String::new(),
            fill: String::new(),
            columns: 12,
            x: 0,
            y: 0,
            center: false,
            hide: false,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub menu: Option<Vec<Button>>,
}
impl Button {
    pub fn new(id: &str, icon: IconName) -> Self {
        Self { id: id.into(), name: String::new(), icon: icon.path().into(), menu: None }
    }
    pub fn title(&self) -> String {
        if self.name.is_empty() {
            commands::find(&self.id).map_or(self.id.as_str(), |c| c.title).to_owned()
        } else {
            self.name.clone()
        }
    }
    pub fn menu(name: &str, icon: IconName, buttons: Vec<Self>) -> Self {
        Self { name: name.into(), menu: Some(buttons), ..Self::new("menu", icon) }
    }
    pub fn symbol(&self) -> IconName {
        symbol(&self.icon).unwrap_or(IconName::Edit)
    }
}
pub fn symbol(path: &str) -> Option<IconName> {
    IconName::ALL.iter().copied().find(|i| i.path() == path)
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub button: Button,
    pub before: String,
    pub after: String,
    pub regex: bool,
    pub global: bool,
    pub insensitive: bool,
    pub multiline: bool,
    pub condition: String,
    pub lines: i32,
    pub columns: i32,
    pub next: bool,
    pub clipboard: bool,
}
impl Default for Recipe {
    fn default() -> Self {
        Self {
            button: Button::new("custom:", IconName::Edit),
            before: String::new(),
            after: String::new(),
            regex: false,
            global: true,
            insensitive: false,
            multiline: false,
            condition: String::new(),
            lines: 0,
            columns: 0,
            next: false,
            clipboard: false,
        }
    }
}
impl Recipe {
    pub fn pattern(&self) -> Result<regex::Regex, regex::Error> {
        regex::RegexBuilder::new(&self.before).multi_line(self.multiline).case_insensitive(self.insensitive).build()
    }
    pub fn valid(&self) -> bool {
        self.button.id.strip_prefix("custom:").is_some_and(|id| !id.is_empty() && !id.contains(char::is_whitespace))
            && !self.button.name.trim().is_empty()
            && symbol(&self.button.icon).is_some()
            && self.button.menu.is_none()
            && (!self.regex
                || (!self.before.is_empty() && self.pattern().is_ok() && regex::Regex::new(&self.condition).is_ok()))
    }
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            top: Bar { enabled: true, ..Bar::default() },
            following: Bar::default(),
            fixed: Bar::default(),
            independent: false,
            layout: defaults(),
            custom: Vec::new(),
            font: "#2DC26B".into(),
            background: "#d3f8b6".into(),
            fonts: FONT.map(String::from),
            backgrounds: BACKGROUND.map(String::from),
            ai: Ai::default(),
        }
    }
}
pub fn color(value: &str) -> Option<gpui::Hsla> {
    let hex = value.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(if hex.len() == 6 { gpui::rgb(value) } else { gpui::rgba(value) }.into())
}
impl Config {
    pub fn layout<'a>(&'a self, bar: &'a Bar) -> &'a [Button] {
        if self.independent
            && let Some(layout) = &bar.layout
        {
            layout
        } else {
            &self.layout
        }
    }
    pub fn parse(json: serde_json::Value) -> Option<Self> {
        let config: Self = serde_json::from_value(json).ok()?;
        config.valid().then_some(config)
    }
    pub fn valid(&self) -> bool {
        if super::ai::Format::of(&self.ai.format).is_none()
            || !self.ai.temperature.is_finite()
            || !(0.0..=2.0).contains(&self.ai.temperature)
            || !(self.ai.endpoint.trim().is_empty() || super::ai::endpoint_url(self.ai.endpoint.trim()).is_ok())
            || self.ai.rewrite_min_length == 0
            || super::ai::Format::of(&self.ai.format).is_some_and(|format| {
                std::iter::once(self.ai.model.as_str())
                    .chain(
                        [&self.ai.routing.fast_model, &self.ai.routing.reasoning_model]
                            .into_iter()
                            .flatten()
                            .map(String::as_str),
                    )
                    .any(|model| !model.trim().is_empty() && !super::ai::valid_model_name(format, model))
            })
            || self.ai.templates.iter().any(|t| t.name.trim().is_empty())
        {
            return false;
        }
        let mut ids = BTreeSet::new();
        if !self.custom.iter().all(|r| r.valid() && ids.insert(&r.button.id)) {
            return false;
        }
        let leaf = |b: &Button| {
            symbol(&b.icon).is_some()
                && b.menu.is_none()
                && (b.id == "divider"
                    || ids.contains(&b.id)
                    || commands::find(&b.id).is_some()
                    || super::ai::action_of_id(&b.id).is_some()
                    || builtin(&b.id))
        };
        let layout = |list: &Vec<Button>| {
            list.iter().all(|b| {
                if let Some(menu) = &b.menu {
                    b.id == "menu" && symbol(&b.icon).is_some() && menu.iter().all(leaf)
                } else {
                    leaf(b)
                }
            })
        };
        layout(&self.layout)
            && [&self.font, &self.background]
                .into_iter()
                .chain(&self.fonts)
                .chain(&self.backgrounds)
                .all(|s| color(s).is_some())
            && [&self.top, &self.following, &self.fixed].into_iter().all(|bar| {
                bar.layout.as_ref().is_none_or(layout)
                    && (12..=32).contains(&bar.size)
                    && (1..=32).contains(&bar.columns)
                    && matches!(bar.style.as_str(), "Default" | "Tiny" | "Glass" | "Custom")
                    && [&bar.ink, &bar.fill].iter().all(|s| s.is_empty() || color(s).is_some())
            })
    }
}
fn builtin(id: &str) -> bool {
    static IDS: std::sync::LazyLock<BTreeSet<String>> = std::sync::LazyLock::new(|| {
        defaults()
            .into_iter()
            .flat_map(|b| b.menu.unwrap_or_else(|| vec![Button::new(&b.id, IconName::Edit)]))
            .map(|b| b.id)
            .collect()
    });
    IDS.contains(id)
}
pub fn text_tools() -> Vec<Button> {
    [
        "plain",
        "symbols",
        "-",
        "blanks",
        "remove-blanks",
        "split",
        "merge",
        "dedupe",
        "wrap",
        "number",
        "-",
        "trim",
        "compress",
        "whitespace",
        "-",
        "to-table",
        "to-list",
        "extract",
    ]
    .into_iter()
    .map(|name| {
        if name == "-" {
            Button::new("divider", IconName::Dash)
        } else {
            Button::new(&format!("toolbar:{name}"), IconName::TextSize)
        }
    })
    .collect()
}
fn defaults() -> Vec<Button> {
    use IconName::*;
    let t = |id: &str, icon| Button::new(&format!("toolbar:{id}"), icon);
    let e = |id: &str, icon| Button::new(&format!("editor:{id}"), icon);
    let heading = |n| Button { name: format!("Heading {n}"), ..e(&format!("set-heading-{n}"), TextSize) };
    vec![
        t("undo", ArrowLeft),
        t("redo", Redo),
        e("format-brush", Edit),
        e("clear-formatting", ClearAll),
        heading(2),
        heading(3),
        Button::menu("Headings", ChevronDown, vec![heading(1), heading(4), heading(5), heading(6)]),
        e("toggle-bold", Bold),
        e("toggle-italics", Italic),
        e("toggle-strikethrough", Strikethrough),
        e("toggle-underline", Dash),
        e("toggle-highlight", StarFull),
        Button::menu("Text tools", CaseSensitive, text_tools()),
        Button::menu(
            "Edit",
            Copy,
            vec![
                t("cut", ClearAll),
                t("copy", Copy),
                t("paste", FileText),
                e("swap-line-down", ArrowDown),
                e("swap-line-up", ArrowUp),
                t("attach", File),
                e("insert-table", Table),
                e("cycle-list-checklist", Checklist),
            ],
        ),
        Button::menu("Quote", Quote, vec![e("toggle-blockquote", Quote), t("callout", Info)]),
        Button::menu(
            "Markup",
            Code,
            vec![
                e("toggle-superscript", ArrowUp),
                e("toggle-subscript", ArrowDown),
                e("toggle-code", Code),
                e("insert-code-block", Code),
                e("insert-wikilink", Link),
                e("insert-embed", FileMedia),
                t("link", LinkExternal),
                e("insert-horizontal-rule", Dash),
                e("toggle-inline-math", Regex),
                e("insert-math-block", Regex),
            ],
        ),
        Button::menu(
            "Lists",
            ListUnordered,
            vec![
                e("toggle-checklist-status", Checklist),
                e("renumber-list", ListOrdered),
                e("toggle-numbered-list", ListOrdered),
                e("toggle-bullet-list", ListUnordered),
                e("outdent-list", ArrowLeft),
                e("indent-list", ArrowRight),
            ],
        ),
        Button::menu(
            "Alignment",
            ThreeBars,
            vec![
                e("align-justify", ThreeBars),
                e("align-left", ArrowLeft),
                e("align-center", Target),
                e("align-right", ArrowRight),
            ],
        ),
        t("font", SymbolColor),
        t("background", ColorMode),
        t("note", ScreenFull),
        t("workspace", Layout),
    ]
}
