use super::super::base_menus::{field, input, row};
use super::*;
use olivin_core::Edit;
use olivin_ui::icon;

#[path = "page_title.rs"]
mod page_title;

const KINDS: [&str; 14] = [
    "note",
    "abstract",
    "info",
    "todo",
    "important",
    "tip",
    "success",
    "question",
    "warning",
    "failure",
    "danger",
    "bug",
    "example",
    "quote",
];
pub(in crate::workspace) struct Dialog {
    id: &'static str,
    title: &'static str,
    editor: Entity<Editor>,
    range: Range<usize>,
    fields: Vec<(&'static str, Entity<Editor>)>,
    kind: usize,
    fold: usize,
    image: bool,
    fit: bool,
    newline: bool,
    fetching: bool,
    title_status: Option<&'static str>,
}
impl Dialog {
    fn value(&self, key: &str, cx: &App) -> String {
        self.fields.iter().find(|(name, _)| *name == key).map(|(_, v)| v.read(cx).text().to_owned()).unwrap_or_default()
    }
    fn output(&self, cx: &App) -> Option<String> {
        let value = |key| self.value(key, cx);
        if self.id == "callout" {
            let kind = KINDS.get(self.kind)?;
            let fold = match self.fold {
                1 => "+",
                2 => "-",
                _ => "",
            };
            let title = value("Title");
            let mut out = format!("> [!{kind}]{fold}");
            if !title.is_empty() {
                out.push(' ');
                out.push_str(&title);
            }
            for line in value("Body").split('\n') {
                out.push_str("\n> ");
                out.push_str(line);
            }
            Some(out)
        } else if self.id == "link" {
            let url = value("URL");
            let title = value("Title");
            let mut label = value("Label");
            if url.trim().is_empty() || url.contains(['\n', '\r']) || label.contains(']') {
                return None;
            }
            let url = url.trim().replace(' ', "%20");
            let title = if title.is_empty() { title } else { format!(" \"{}\"", title.replace('"', "\\\"")) };
            if self.image {
                let width = value("Width");
                let height = value("Height");
                if self.fit {
                    label.push_str("|100%");
                } else if !width.is_empty() || !height.is_empty() {
                    let width = width.parse::<u16>().ok().filter(|n| *n > 0)?;
                    label.push_str(&format!("|{width}"));
                    if !height.is_empty() {
                        label.push_str(&format!("x{}", height.parse::<u16>().ok().filter(|n| *n > 0)?));
                    }
                }
            }
            let prefix = if self.image { "!" } else { "" };
            let newline = if self.newline { "\n" } else { "" };
            Some(format!("{newline}{prefix}[{label}]({url}{title}){newline}"))
        } else {
            None
        }
    }
    fn tool(&self, cx: &App) -> Option<TextTool> {
        let value = |key| self.value(key, cx);
        Some(match self.id {
            "merge" => TextTool::MergeLines { separator: value("Separator") },
            "wrap" => TextTool::AddWrap { prefix: value("Prefix"), suffix: value("Suffix") },
            "number" => TextTool::NumberLines {
                start: value("Start").parse().ok()?,
                step: value("Step").parse().ok()?,
                separator: value("Separator"),
            },
            "extract" => TextTool::ExtractBetween { open: value("Opening"), close: value("Closing") },
            _ => return None,
        })
    }
}
fn link_at(text: &str, range: &mut Range<usize>) -> Option<(bool, String, String, String)> {
    let regex = regex::Regex::new(r#"(!?)\[([^\]\n]*)\]\(([^\s)]+)(?:\s+"([^"]*)")?\)"#).ok()?;
    for captures in regex.captures_iter(text) {
        let link = captures.get(0)?;
        if link.start() <= range.start && link.end() >= range.end {
            *range = link.range();
            let part = |i| captures.get(i).map_or("", |m| m.as_str()).to_string();
            return Some((part(1) == "!", part(2), part(3), part(4)));
        }
    }
    None
}
impl Workspace {
    pub(super) fn prompt_toolbar(
        &mut self,
        id: &'static str,
        editor: Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = editor.read(cx);
        let mut range = view.selection();
        let selection = view.text().get(range.clone()).unwrap_or_default().to_owned();
        let mut image = false;
        let mut width = String::new();
        let mut height = String::new();
        let mut fit = false;
        let (title, values) = match id {
            "callout" => ("Insert callout", vec![("Title", String::new()), ("Body", selection)]),
            "link" => {
                let existing = link_at(view.text(), &mut range);
                let clipboard = clipboard_markdown(cx).unwrap_or_default();
                let (embed, mut label, url, title) =
                    existing.or_else(|| link_at(&clipboard, &mut (0..0))).unwrap_or_else(|| {
                        if selection.starts_with("https://") || selection.starts_with("http://") {
                            (false, String::new(), selection, String::new())
                        } else {
                            (false, selection, clipboard, String::new())
                        }
                    });
                image = embed;
                if image && let Some((name, size)) = label.rsplit_once('|') {
                    fit = size == "100%";
                    let (w, h) = size.split_once('x').unwrap_or((size, ""));
                    width = w.into();
                    height = h.into();
                    label = name.into();
                }
                (
                    "Insert or edit link",
                    vec![("Label", label), ("URL", url), ("Title", title), ("Width", width), ("Height", height)],
                )
            }
            "merge" => ("Merge lines", vec![("Separator", String::new())]),
            "wrap" => ("Wrap lines", vec![("Prefix", String::new()), ("Suffix", String::new())]),
            "number" => ("Number lines", vec![("Start", "1".into()), ("Step", "1".into()), ("Separator", ". ".into())]),
            _ => ("Extract between — replaces the entire note", vec![("Opening", "[".into()), ("Closing", "]".into())]),
        };
        let fields: Vec<_> = values
            .into_iter()
            .map(|(name, text)| {
                let view = if name == "Body" { cx.new(|cx| Editor::new(text, cx)) } else { input(text, name, cx) };
                cx.observe(&view, |_, _, cx| cx.notify()).detach();
                (name, view)
            })
            .collect();
        if let Some((_, first)) = fields.first() {
            window.focus(&first.focus_handle(cx));
        }
        self.toolbar.dialog = Some(Dialog {
            id,
            title,
            editor,
            range,
            fields,
            kind: 0,
            fold: 0,
            image,
            fit,
            newline: false,
            fetching: false,
            title_status: None,
        });
        cx.notify();
    }
    pub(super) fn submit_toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &self.toolbar.dialog else {
            return;
        };
        if Some(&dialog.editor) != self.toolbar_editor().as_ref() || dialog.editor.read(cx).mode() == Mode::Reading {
            return;
        }
        if let Some(text) = dialog.output(cx) {
            let edit = Edit { range: dialog.range.clone(), text };
            dialog.editor.update(cx, |v, cx| v.edit(&edit, cx));
        } else if let Some(tool) = dialog.tool(cx) {
            self.text_tool(tool, cx);
        } else {
            return;
        }
        self.dismiss_modal(window, cx);
    }
    pub(in crate::workspace) fn toolbar_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.toolbar.dialog.as_ref()?;
        let colors = theme(cx).clone();
        let mut panel = named(
            div().flex().flex_col().gap_2().p_4().w(px(480.)).bg(colors.surface).rounded(RADIUS_M).child(dialog.title),
            "toolbar-dialog",
        );
        for (name, view) in &dialog.fields {
            if !dialog.image && matches!(*name, "Width" | "Height") {
                continue;
            }
            panel =
                panel.child(div().flex().items_center().gap_2().child(div().w(px(90.)).child(*name)).child(
                    field(format!("toolbar-field-{name}"), view, &colors).when(*name == "Body", |s| s.h(px(96.))),
                ));
        }
        if dialog.id == "callout" {
            let mut choices = div().flex().flex_wrap();
            for (i, name) in KINDS.iter().enumerate() {
                choices = choices.child(row(
                    format!("toolbar-kind-{name}"),
                    *name,
                    dialog.kind == i,
                    cx,
                    move |this, _, cx| {
                        if let Some(d) = &mut this.toolbar.dialog {
                            d.kind = i;
                            cx.notify();
                        }
                    },
                ));
            }
            panel = panel.child(choices).child(row(
                "toolbar-fold",
                match dialog.fold {
                    1 => "Initially open",
                    2 => "Initially closed",
                    _ => "Not collapsible",
                },
                false,
                cx,
                |this, _, cx| {
                    if let Some(d) = &mut this.toolbar.dialog {
                        d.fold = (d.fold + 1) % 3;
                        cx.notify();
                    }
                },
            ));
        } else if dialog.id == "link" {
            if !dialog.image {
                let label = if dialog.fetching { "Fetching page title…" } else { "Fetch page title" };
                panel = panel.child(row("toolbar-fetch-title", label, false, cx, |this, _, cx| {
                    this.fetch_page_title(cx);
                }));
                if let Some(status) = dialog.title_status {
                    panel =
                        panel.child(named(div().text_color(colors.text_muted).child(status), "toolbar-title-result"));
                }
            }
            for (key, on) in [("Image", dialog.image), ("Fit width", dialog.fit), ("New lines", dialog.newline)] {
                if key == "Fit width" && !dialog.image {
                    continue;
                }
                panel = panel.child(row(format!("toolbar-{key}"), key, on, cx, move |this, _, cx| {
                    if let Some(d) = &mut this.toolbar.dialog {
                        match key {
                            "Image" => d.image = !d.image,
                            "Fit width" => d.fit = !d.fit,
                            _ => d.newline = !d.newline,
                        }
                        cx.notify();
                    }
                }));
            }
        }
        if matches!(dialog.id, "link" | "callout") {
            let symbol = match dialog.kind {
                8..=10 => IconName::Warning,
                11 => IconName::Bug,
                7 => IconName::Question,
                6 => IconName::Check,
                _ => IconName::Info,
            };
            panel = panel.child(
                div()
                    .flex()
                    .gap_2()
                    .max_h(px(80.))
                    .overflow_hidden()
                    .text_color(colors.accent_text)
                    .child(icon(symbol).size(px(16.)))
                    .child(dialog.output(cx).unwrap_or_else(|| "Check the URL, label and dimensions".into())),
            );
        }
        Some(
            panel
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .child(row("toolbar-cancel", "Cancel", false, cx, |this, window, cx| {
                            this.dismiss_modal(window, cx)
                        }))
                        .child(row("toolbar-apply", "Apply", false, cx, |this, window, cx| {
                            this.submit_toolbar(window, cx)
                        })),
                )
                .into_any_element(),
        )
    }
}
