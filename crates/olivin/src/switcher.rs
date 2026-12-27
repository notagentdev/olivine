//! The quick switcher: a field to type a note's name, and the matches under it.
//! Contract: `docs/contracts.md`.

use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, Focusable, IntoElement, KeyBinding, Render, Stateful, Window,
    actions, div, prelude::*,
};
use olivin_core::VaultPath;
use olivin_ui::Theme;

use crate::FileMatch;
use crate::modal::{self, Modal, ModalChrome, parts, split};
use crate::palette::key_chips;

// The palette uses the same keys, without CreateFromText.
actions!(
    switcher,
    [SelectNext, SelectPrevious, OpenMarked, OpenMarkedRight, CreateFromText, CreateExtracted, DismissSwitcher]
);

/// The key context the panel registers, and every key below asks for.
pub const CONTEXT: &str = "Switcher";

/// What the switcher tells the rest of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitcherEvent {
    /// The text of the field changed, and so did the matches wanted.
    Query(String),
    /// A row was chosen: show that file.
    Open(VaultPath),
    OpenRight(VaultPath),
    /// No row fits: make a note with this name.
    Create(String),
    /// The user left the switcher.
    Dismiss,
}

#[derive(Clone, Copy)]
pub(crate) enum Place {
    Start,
    End,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Replacement {
    #[default]
    Link,
    Embed,
    Nothing,
}

#[derive(Clone, Default)]
pub(crate) struct ExtractOptions {
    pub replacement: Replacement,
    pub template: Option<VaultPath>,
}

pub(crate) struct ChosenNote(pub VaultPath, pub Place);

enum Form {
    Quick,
    Templates,
    Merge(VaultPath),
    Extract,
}

/// One row: a file with its matches marked, or the option to create a note.
struct RowData {
    action: SwitcherEvent,
    /// The file name without `.md`, in runs of (text, matched).
    name: Vec<(String, bool)>,
    /// The folder above it, in runs of (text, matched); empty at the root.
    folder: Vec<(String, bool)>,
}

/// A quick way to a note by name, or to a new one.
pub struct Switcher {
    modal: Modal<RowData>,
    form: Form,
    confirmation: Option<(VaultPath, Place)>,
    templates: Vec<VaultPath>,
    selecting_template: bool,
    pub(crate) extraction: ExtractOptions,
}

impl EventEmitter<SwitcherEvent> for Switcher {}
impl EventEmitter<ChosenNote> for Switcher {}

impl Focusable for Switcher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.modal.focus_handle(cx)
    }
}

impl Switcher {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::with_form(Form::Quick, "Find or create a note…".into(), String::new(), cx)
    }

    pub(crate) fn is_quick(&self) -> bool {
        matches!(self.form, Form::Quick)
    }

    pub(crate) fn boards(cx: &mut Context<Self>) -> Self {
        Self::with_form(Form::Templates, "Move card to board…".into(), String::new(), cx)
    }

    pub(crate) fn templates(cx: &mut Context<Self>) -> Self {
        Self::with_form(Form::Templates, "Insert template…".into(), String::new(), cx)
    }

    pub(crate) fn merge(source: VaultPath, cx: &mut Context<Self>) -> Self {
        let prompt = format!("Merge {} into…", source.stem());
        Self::with_form(Form::Merge(source), prompt, String::new(), cx)
    }

    pub(crate) fn extract(initial: String, templates: Vec<VaultPath>, cx: &mut Context<Self>) -> Self {
        let mut picker = Self::with_form(Form::Extract, "Extract to…".into(), initial, cx);
        picker.templates = templates;
        picker
    }

    fn extract_options(&self, cx: &mut Context<Self>) -> Div {
        use crate::named;
        let colors = olivin_ui::theme(cx).clone();
        let button = |active| {
            div()
                .px_2()
                .py_1()
                .rounded_sm()
                .cursor_pointer()
                .bg(if active { colors.control_hover } else { colors.control })
                .hover(|style| style.bg(colors.control_hover))
        };
        let mut row = div().flex().items_center().gap_1().child("Leave");
        for (choice, label, key) in [
            (Replacement::Link, "Link", "extract-link"),
            (Replacement::Embed, "Embed", "extract-embed"),
            (Replacement::Nothing, "Nothing", "extract-nothing"),
        ] {
            row = row.child(named(button(choice == self.extraction.replacement), key).child(label).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.extraction.replacement = choice;
                    cx.notify();
                }),
            ));
        }
        let mut options = div().flex().flex_col().gap_1().px_2().pb_2();
        if self.templates.is_empty() {
            return options.child(row);
        }
        let label = self.extraction.template.as_ref().map_or("No template", VaultPath::stem).to_owned();
        row = row.child(
            named(button(self.selecting_template), "extract-templates").min_w_0().truncate().child(label).on_click(
                cx.listener(|this, _, _, cx| {
                    this.selecting_template = !this.selecting_template;
                    cx.notify();
                }),
            ),
        );
        options = options.child(row);
        if self.selecting_template {
            let mut list = named(div().flex().flex_col().gap_1().max_h(gpui::px(128.)), "extract-template-list")
                .overflow_y_scroll();
            for (index, template) in std::iter::once(None).chain(self.templates.iter().map(Some)).enumerate() {
                let label = template.map_or("No template", VaultPath::as_str).to_owned();
                let selected = template == self.extraction.template.as_ref();
                list = list.child(
                    named(button(selected).flex_none(), format!("extract-template-{index}")).child(label).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.extraction.template =
                                index.checked_sub(1).and_then(|i| this.templates.get(i)).cloned();
                            this.selecting_template = false;
                            cx.notify();
                        }),
                    ),
                );
            }
            options = options.child(list);
        }
        options
    }

    fn with_form(form: Form, prompt: String, initial: String, cx: &mut Context<Self>) -> Self {
        Self {
            modal: Modal::with_text(initial, prompt, SwitcherEvent::Query, cx),
            form,
            confirmation: None,
            templates: Vec::new(),
            selecting_template: false,
            extraction: ExtractOptions::default(),
        }
    }

    /// Shows `matches`, most wanted first, the first row marked.
    pub fn set_matches(&mut self, matches: Vec<FileMatch>, cx: &mut Context<Self>) {
        let create = matches!(self.form, Form::Extract).then(|| self.query(cx)).filter(|name| !name.trim().is_empty());
        let mut rows: Vec<_> = matches.iter().map(row_data).collect();
        if let Some(name) = create {
            let name = name.trim().to_owned();
            rows.push(RowData {
                name: vec![(format!("Create {name}"), false)],
                folder: Vec::new(),
                action: SwitcherEvent::Create(name),
            });
        }
        self.modal.set_rows(rows, cx);
    }

    /// The text in the field.
    pub fn query(&self, cx: &App) -> String {
        self.modal.query(cx)
    }

    /// How many files the panel offers.
    #[cfg(test)]
    pub(crate) fn count_for_test(&self) -> usize {
        self.modal.rows().len()
    }

    pub(crate) fn choose_note(&mut self, path: VaultPath, place: Place, cx: &mut Context<Self>) {
        if matches!(self.form, Form::Merge(_)) {
            self.confirmation = Some((path, place));
            cx.notify();
        } else {
            cx.emit(ChosenNote(path, place));
        }
    }

    fn choose_marked(&mut self, place: Place, cx: &mut Context<Self>) {
        if let Some(action) = self.modal.selected().map(open) {
            match action {
                SwitcherEvent::Open(path) if matches!(self.form, Form::Merge(_) | Form::Extract) => {
                    self.choose_note(path, place, cx);
                }
                _ => cx.emit(action),
            }
        } else if matches!(self.form, Form::Quick) {
            self.create(cx);
        }
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let name = self.query(cx).trim().to_owned();
        if !name.is_empty() {
            cx.emit(SwitcherEvent::Create(name));
        }
    }

    fn navigate(&mut self, next: bool, cx: &mut Context<Self>) {
        if self.confirmation.is_none() {
            self.modal.navigate(next, cx);
        }
    }

    fn chrome(&self) -> ModalChrome {
        let question = match (&self.form, &self.confirmation) {
            (Form::Merge(source), Some((target, _))) => {
                let source = source.stem();
                Some(format!("Merge {source} into {}? {source} goes to the trash.", target.stem()))
            }
            _ => None,
        };
        let mut footer = if question.is_some() {
            vec!["↵ to merge".into(), "esc to go back".into()]
        } else {
            vec!["↵ at the end".into(), "⇧↵ at the start".into(), "esc to close".into()]
        };
        if matches!(self.form, Form::Extract) {
            let key = key_chips("secondary-enter").join(if cfg!(target_os = "macos") { "" } else { "+" });
            footer.insert(2, format!("{key} to create"));
        }
        ModalChrome { name: "switcher", footer, question }
    }
}

/// Binds the switcher keys. Call once, at startup and in its tests.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("enter", OpenMarked, Some(CONTEXT)),
        KeyBinding::new("secondary-alt-enter", OpenMarkedRight, Some(CONTEXT)),
        KeyBinding::new("shift-enter", CreateFromText, Some(CONTEXT)),
        KeyBinding::new("secondary-enter", CreateExtracted, Some(CONTEXT)),
        KeyBinding::new("escape", DismissSwitcher, Some(CONTEXT)),
    ]);
}

/// What one row shows for a match: the name, and the folder above it.
fn row_data(file: &FileMatch) -> RowData {
    let full = file.path.as_str();
    let name = match file.path.extension() {
        Some(extension) if extension.eq_ignore_ascii_case("md") => file.path.stem(),
        _ => file.path.file_name(),
    };
    let folder = file.path.parent().map_or_else(String::new, |folder| folder.as_str().to_string());
    // The name is the end of the path, and the folder the start of it.
    let name_start = full.len().saturating_sub(name.len());
    let mut name_marks = Vec::new();
    let mut folder_marks = Vec::new();
    for position in &file.positions {
        match position.checked_sub(name_start) {
            Some(offset) => name_marks.push(offset),
            // A mark on the separator or inside `.md` belongs to neither.
            None if *position < folder.len() => folder_marks.push(*position),
            None => {}
        }
    }
    RowData {
        action: SwitcherEvent::Open(file.path.clone()),
        name: split(name, &name_marks),
        folder: split(&folder, &folder_marks),
    }
}

fn open(row: &RowData) -> SwitcherEvent {
    row.action.clone()
}

fn content(line: Stateful<Div>, row: &RowData, colors: &Theme) -> Stateful<Div> {
    let folder = (!row.folder.is_empty())
        .then(|| div().flex_shrink_0().children(parts(&row.folder, colors.text_faint, colors.text)));
    line.child(modal::title(&row.name, colors)).children(folder)
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.modal.first_query(SwitcherEvent::Query, cx);
        let panel = if matches!(self.form, Form::Quick | Form::Templates) {
            self.modal.render("switcher", "↵ to open", open, content, window, cx)
        } else {
            self.modal.render_with(self.chrome(), open, content, window, cx)
        };
        panel
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.navigate(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.navigate(false, cx)))
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| {
                if let Some((path, place)) = this.confirmation.take() {
                    cx.emit(ChosenNote(path, place));
                } else {
                    this.choose_marked(Place::End, cx);
                }
            }))
            .when(!matches!(self.form, Form::Templates), |panel| {
                panel.on_action(cx.listener(|this, _: &CreateFromText, _, cx| match this.form {
                    Form::Quick => this.create(cx),
                    _ if this.confirmation.is_none() => this.choose_marked(Place::Start, cx),
                    _ => {}
                }))
            })
            .when(matches!(self.form, Form::Quick), |panel| {
                panel.on_action(cx.listener(|this, _: &OpenMarkedRight, _, cx| {
                    if let Some(SwitcherEvent::Open(path)) = this.modal.selected().map(open) {
                        cx.emit(SwitcherEvent::OpenRight(path));
                    }
                }))
            })
            .when(matches!(self.form, Form::Extract), |panel| {
                panel
                    .child(self.extract_options(cx))
                    .on_action(cx.listener(|this, _: &CreateExtracted, _, cx| this.create(cx)))
            })
            .on_action(cx.listener(|this, _: &DismissSwitcher, _, cx| {
                if this.selecting_template {
                    this.selecting_template = false;
                    cx.notify();
                } else if this.confirmation.take().is_some() {
                    cx.notify();
                } else {
                    cx.emit(SwitcherEvent::Dismiss);
                }
            }))
    }
}

#[cfg(test)]
mod tests;
