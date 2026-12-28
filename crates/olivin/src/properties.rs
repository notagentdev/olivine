//! The properties tab of the right panel: the front matter of the open note as
//! a form. It shows the properties it is given and says what the user wants
//! changed; it never edits a note. The workspace turns an event into an edit
//! of the open editor ([`edit_for`]) and gives the panel what the note holds.
//! Contract: `docs/contracts.md`, "olivin (the app): more panels".

use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton,
    MouseDownEvent, Pixels, Point, Stateful, Subscription, Window, actions, anchored, deferred, div, prelude::*, px,
    transparent_black,
};
use olivin_core::{Edit, VaultPath};
use olivin_editor::Editor;
use olivin_markdown::{Property, PropertyValue, remove_property, rename_property, set_property};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon, theme, tooltip};

use crate::named;
use crate::properties_all::{AllProperties, AllPropertiesEvent};
use crate::workspace::note_menu::{menu_item, menu_surface};
use crate::workspace::property_kind::holds;

/// The key context the panel registers, and every key below asks for.
const CONTEXT: &str = "Properties";
const ROW_HEIGHT: f32 = 30.;
const KEY_WIDTH: f32 = 96.;
const PADDING: f32 = 12.;
const BOX: f32 = 16.;
/// The keys that always hold a list.
const LIST_KEYS: [&str; 3] = ["tags", "aliases", "cssclasses"];

actions!(properties, [Commit, Revert, NextField, PreviousField]);

/// Binds the keys of the fields. Call once at startup.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Commit, Some(CONTEXT)),
        KeyBinding::new("escape", Revert, Some(CONTEXT)),
        KeyBinding::new("tab", NextField, Some(CONTEXT)),
        KeyBinding::new("shift-tab", PreviousField, Some(CONTEXT)),
    ]);
}

/// What the user wants of the note.
#[derive(Clone, Debug, PartialEq)]
pub enum PropertiesEvent {
    Set { key: String, value: PropertyValue },
    Remove(String),
    Rename { from: String, to: String },
    Add { key: String, value: PropertyValue },
}

/// The edit of `text` an event asks for; `None` when there is nothing to change.
pub(crate) fn edit_for(text: &str, event: &PropertiesEvent) -> Option<Edit> {
    match event {
        PropertiesEvent::Set { key, value } | PropertiesEvent::Add { key, value } => {
            Some(set_property(text, key, value))
        }
        PropertiesEvent::Remove(key) => remove_property(text, key),
        PropertiesEvent::Rename { from, to } => rename_property(text, from, to),
    }
}

/// A field of the panel.
#[derive(Clone, Debug, PartialEq)]
enum Slot {
    /// The value of a text, a number, a date.
    Value(String),
    /// The field behind the chips of a list.
    Add(String),
    /// The key of a row, while it is renamed.
    Key(String),
    /// The key of the row being added.
    New,
}

/// A one-line field, with what keeps the panel told of its focus.
struct Field {
    editor: Entity<Editor>,
    _subscriptions: [Subscription; 2],
}

impl Field {
    fn new(
        text: String,
        placeholder: &'static str,
        slot: Slot,
        window: &mut Window,
        cx: &mut Context<PropertiesPanel>,
    ) -> Self {
        let editor = cx.new(|cx| Editor::single_line(text, placeholder, cx));
        let handle = editor.read(cx).focus_handle(cx);
        let focus = cx.on_focus(&handle, window, |_, _, cx| cx.notify());
        let blur = cx.on_blur(&handle, window, move |this, _, cx| this.blurred(&slot, cx));
        Self { editor, _subscriptions: [focus, blur] }
    }

    fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text().to_owned()
    }

    fn set_text(&self, text: &str, cx: &mut App) {
        if self.text(cx) != text {
            self.editor.update(cx, |editor, cx| editor.set_text(text.to_owned(), cx));
        }
    }

    fn handle(&self, cx: &App) -> FocusHandle {
        self.editor.read(cx).focus_handle(cx)
    }

    fn focused(&self, window: &Window, cx: &App) -> bool {
        self.handle(cx).is_focused(window)
    }
}

struct Row {
    property: Property,
    value: Option<Field>,
    add: Option<Field>,
    key: Option<Field>,
    /// The text of the value field cannot be held by the type.
    value_error: bool,
    /// The key was refused: empty, or a key the note has.
    key_error: bool,
}

impl Row {
    fn new(property: Property) -> Self {
        Self { property, value: None, add: None, key: None, value_error: false, key_error: false }
    }
}

pub struct PropertiesPanel {
    scroll: gpui::ScrollHandle,
    pub(crate) all: AllProperties,
    focus: FocusHandle,
    note: Option<VaultPath>,
    rows: Vec<Row>,
    /// The key being renamed.
    renaming: Option<String>,
    /// The row being added: its key field.
    new_open: bool,
    new_field: Option<Field>,
    new_error: bool,
    /// The field that takes the focus at the next frame.
    pending: Option<Slot>,
    /// The row whose values the menu lists, with where it was clicked.
    row_menu: Option<(Point<Pixels>, String, Vec<String>)>,
}

impl EventEmitter<PropertiesEvent> for PropertiesPanel {}

impl Focusable for PropertiesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The text a field shows for a value.
fn field_text(value: &PropertyValue) -> String {
    match value {
        PropertyValue::Text(text) | PropertyValue::Date(text) | PropertyValue::DateTime(text) => text.clone(),
        PropertyValue::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// The text of every value `value` holds, in the order the menu lists them.
fn values(value: &PropertyValue) -> Vec<String> {
    match value {
        PropertyValue::Text(text) | PropertyValue::Date(text) | PropertyValue::DateTime(text) => {
            vec![text.clone()]
        }
        PropertyValue::List(items) => items.clone(),
        PropertyValue::Number(number) => vec![number.to_string()],
        PropertyValue::Checkbox(on) => vec![on.to_string()],
        PropertyValue::Other(_) => Vec::new(),
    }
}

/// Whether the writer's text for `value` reads back as `value`: the type holds it.
fn parse(old: &PropertyValue, text: &str) -> Option<PropertyValue> {
    let text = text.trim();
    let value = match old {
        PropertyValue::Text(_) => return Some(PropertyValue::Text(text.to_owned())),
        PropertyValue::Number(_) => {
            PropertyValue::Number(text.parse::<f64>().ok().filter(|number| number.is_finite())?)
        }
        PropertyValue::Date(_) => PropertyValue::Date(text.to_owned()),
        PropertyValue::DateTime(_) => PropertyValue::DateTime(text.to_owned()),
        _ => return None,
    };
    holds(&value).then_some(value)
}

impl PropertiesPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            scroll: gpui::ScrollHandle::new(),
            focus: cx.focus_handle(),
            note: None,
            rows: Vec::new(),
            renaming: None,
            new_open: false,
            new_field: None,
            new_error: false,
            pending: None,
            row_menu: None,
            all: AllProperties::default(),
        }
    }

    /// Shows the properties of `note`, or that there is no note. The fields of
    /// a property that is still there stay as they are.
    pub fn set_properties(&mut self, note: Option<VaultPath>, properties: Vec<Property>, cx: &mut Context<Self>) {
        let same = self.note == note;
        if same
            && self.rows.len() == properties.len()
            && self.rows.iter().zip(&properties).all(|(row, property)| row.property == *property)
        {
            return;
        }
        let mut old = if same {
            std::mem::take(&mut self.rows)
        } else {
            self.rows.clear();
            self.renaming = None;
            self.new_open = false;
            self.new_field = None;
            self.pending = None;
            self.row_menu = None;
            Vec::new()
        };
        self.note = note;
        for property in properties {
            let found = old.iter().position(|row| {
                row.property.key == property.key
                    && std::mem::discriminant(&row.property.value) == std::mem::discriminant(&property.value)
            });
            let mut row = match found {
                Some(index) => old.swap_remove(index),
                None => Row::new(property.clone()),
            };
            if row.property.value != property.value {
                row.value_error = false;
                if let Some(field) = &row.value {
                    field.set_text(&field_text(&property.value), cx);
                }
            }
            row.property = property;
            self.rows.push(row);
        }
        if self.renaming.as_ref().is_some_and(|key| self.row(key).is_none()) {
            self.renaming = None;
        }
        // The row of a field that was asked for is built at the next frame; a key that is gone is dropped.
        if let Some(Slot::Value(key) | Slot::Add(key) | Slot::Key(key)) = &self.pending
            && self.row(key).is_none()
        {
            self.pending = None;
        }
        cx.notify();
    }

    fn row(&self, key: &str) -> Option<&Row> {
        self.rows.iter().find(|row| row.property.key == key)
    }

    fn row_mut(&mut self, key: &str) -> Option<&mut Row> {
        self.rows.iter_mut().find(|row| row.property.key == key)
    }

    fn field(&self, slot: &Slot) -> Option<&Field> {
        match slot {
            Slot::New => self.new_field.as_ref(),
            Slot::Value(key) => self.row(key)?.value.as_ref(),
            Slot::Add(key) => self.row(key)?.add.as_ref(),
            Slot::Key(key) => self.row(key)?.key.as_ref(),
        }
    }

    /// The fields in the order they are drawn.
    fn slots(&self) -> Vec<Slot> {
        let mut slots = Vec::new();
        for row in &self.rows {
            let key = &row.property.key;
            if row.key.is_some() {
                slots.push(Slot::Key(key.clone()));
            }
            if row.value.is_some() {
                slots.push(Slot::Value(key.clone()));
            }
            if row.add.is_some() {
                slots.push(Slot::Add(key.clone()));
            }
        }
        if self.new_field.is_some() {
            slots.push(Slot::New);
        }
        slots
    }

    fn focused(&self, window: &Window, cx: &App) -> Option<Slot> {
        self.slots().into_iter().find(|slot| self.field(slot).is_some_and(|field| field.focused(window, cx)))
    }

    /// Builds the fields the rows need now, and gives the focus to the one asked for.
    fn realize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for index in 0..self.rows.len() {
            let Some(row) = self.rows.get(index) else { continue };
            let key = row.property.key.clone();
            let scalar = matches!(
                row.property.value,
                PropertyValue::Text(_) | PropertyValue::Number(_) | PropertyValue::Date(_) | PropertyValue::DateTime(_)
            );
            let list = matches!(row.property.value, PropertyValue::List(_));
            let (value, add, name) = (
                (scalar && row.value.is_none()).then(|| field_text(&row.property.value)),
                list && row.add.is_none(),
                self.renaming.as_ref() == Some(&key) && row.key.is_none(),
            );
            let value = value.map(|text| Field::new(text, "", Slot::Value(key.clone()), window, cx));
            let add = add.then(|| Field::new(String::new(), "Add item", Slot::Add(key.clone()), window, cx));
            let name = name.then(|| Field::new(key.clone(), "", Slot::Key(key.clone()), window, cx));
            if let Some(row) = self.rows.get_mut(index) {
                row.value = value.or(row.value.take());
                row.add = add.or(row.add.take());
                row.key = name.or(row.key.take());
            }
        }
        if self.new_open && self.new_field.is_none() {
            self.new_field = Some(Field::new(String::new(), "Property name", Slot::New, window, cx));
        }
        if let Some(handle) = self.pending.as_ref().and_then(|slot| self.field(slot)).map(|field| field.handle(cx)) {
            window.focus(&handle);
            self.pending = None;
        }
    }

    /// A field lost the focus.
    fn blurred(&mut self, slot: &Slot, cx: &mut Context<Self>) {
        match slot {
            Slot::Value(key) => self.commit_value(key, cx),
            Slot::Add(key) => self.commit_item(key, cx),
            Slot::Key(_) => self.close_key(cx),
            Slot::New => self.close_new(cx),
        }
    }

    fn commit_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.focused(window, cx) {
            Some(Slot::Value(key)) => self.commit_value(&key, cx),
            Some(Slot::Add(key)) => self.commit_item(&key, cx),
            Some(Slot::Key(key)) => {
                let renamed = self.commit_key(&key, cx);
                if renamed {
                    window.focus(&self.focus);
                }
            }
            Some(Slot::New) => self.commit_new(cx),
            None => {}
        }
    }

    /// `escape`: the field gives the old value back.
    fn revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.focused(window, cx) {
            Some(Slot::Value(key)) => {
                if let Some(row) = self.row_mut(&key) {
                    row.value_error = false;
                    let text = field_text(&row.property.value);
                    if let Some(field) = &row.value {
                        field.set_text(&text, cx);
                    }
                }
            }
            Some(Slot::Add(key)) => {
                if let Some(field) = self.row(&key).and_then(|row| row.add.as_ref()) {
                    field.set_text("", cx);
                }
            }
            Some(Slot::Key(_)) => {
                self.close_key(cx);
                window.focus(&self.focus);
            }
            Some(Slot::New) => {
                self.close_new(cx);
                window.focus(&self.focus);
            }
            None => {}
        }
        cx.notify();
    }

    fn move_focus(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let slots = self.slots();
        let Some(at) = self.focused(window, cx).and_then(|slot| slots.iter().position(|other| *other == slot)) else {
            return;
        };
        let next = (at as isize + step).rem_euclid(slots.len() as isize) as usize;
        if let Some(handle) = slots.get(next).and_then(|slot| self.field(slot)).map(|field| field.handle(cx)) {
            window.focus(&handle);
        }
    }

    fn commit_value(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(row) = self.row_mut(key) else { return };
        let Some(text) = row.value.as_ref().map(|field| field.text(cx)) else { return };
        match parse(&row.property.value, &text) {
            Some(value) => {
                row.value_error = false;
                if value != row.property.value {
                    cx.emit(PropertiesEvent::Set { key: key.to_owned(), value });
                }
            }
            None => row.value_error = true,
        }
        cx.notify();
    }

    /// Adds what the field behind the chips holds as an item.
    fn commit_item(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(row) = self.row(key) else { return };
        let (PropertyValue::List(items), Some(field)) = (&row.property.value, &row.add) else { return };
        let text = field.text(cx);
        let item = text.trim();
        let item = if key == "tags" { item.trim_start_matches('#').trim() } else { item };
        if item.is_empty() {
            return;
        }
        let mut items = items.clone();
        items.push(item.to_owned());
        field.set_text("", cx);
        cx.emit(PropertiesEvent::Set { key: key.to_owned(), value: PropertyValue::List(items) });
    }

    fn remove_item(&mut self, key: &str, index: usize, cx: &mut Context<Self>) {
        let Some(PropertyValue::List(items)) = self.row(key).map(|row| &row.property.value) else { return };
        let mut items = items.clone();
        if index < items.len() {
            items.remove(index);
            cx.emit(PropertiesEvent::Set { key: key.to_owned(), value: PropertyValue::List(items) });
        }
    }

    fn toggle(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(PropertyValue::Checkbox(on)) = self.row(key).map(|row| &row.property.value) {
            cx.emit(PropertiesEvent::Set { key: key.to_owned(), value: PropertyValue::Checkbox(!on) });
        }
    }

    fn remove(&mut self, key: &str, cx: &mut Context<Self>) {
        cx.emit(PropertiesEvent::Remove(key.to_owned()));
    }

    fn start_rename(&mut self, key: &str, cx: &mut Context<Self>) {
        self.close_key(cx);
        self.renaming = Some(key.to_owned());
        self.pending = Some(Slot::Key(key.to_owned()));
        cx.notify();
    }

    fn close_key(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.renaming.take()
            && let Some(row) = self.row_mut(&key)
        {
            row.key = None;
            row.key_error = false;
        }
        cx.notify();
    }

    /// Renames the row: `false` when the key is refused and the field stays.
    fn commit_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(to) = self.row(key).and_then(|row| row.key.as_ref()).map(|field| field.text(cx).trim().to_owned())
        else {
            return true;
        };
        if to != key {
            if to.is_empty() || self.row(&to).is_some() {
                if let Some(row) = self.row_mut(key) {
                    row.key_error = true;
                }
                cx.notify();
                return false;
            }
            cx.emit(PropertiesEvent::Rename { from: key.to_owned(), to });
        }
        self.close_key(cx);
        true
    }

    fn start_new(&mut self, cx: &mut Context<Self>) {
        self.new_open = true;
        self.pending = Some(Slot::New);
        cx.notify();
    }

    fn close_new(&mut self, cx: &mut Context<Self>) {
        self.new_open = false;
        self.new_field = None;
        self.new_error = false;
        cx.notify();
    }

    /// Adds the property the key field names: a text, or a list for the keys that are lists.
    fn commit_new(&mut self, cx: &mut Context<Self>) {
        let Some(field) = &self.new_field else { return };
        let key = field.text(cx).trim().to_owned();
        if key.is_empty() || self.row(&key).is_some() {
            self.new_error = true;
            return cx.notify();
        }
        let list = LIST_KEYS.contains(&key.as_str());
        let value = if list { PropertyValue::List(Vec::new()) } else { PropertyValue::Text(String::new()) };
        self.pending = Some(if list { Slot::Add(key.clone()) } else { Slot::Value(key.clone()) });
        self.close_new(cx);
        cx.emit(PropertiesEvent::Add { key, value });
    }

    fn row_view(&self, row: &Row, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx).clone();
        let key = row.property.key.clone();
        let control: AnyElement = match &row.property.value {
            PropertyValue::Checkbox(on) => {
                let clicked = key.clone();
                named(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(BOX))
                        .rounded(RADIUS_S)
                        .border_1()
                        .border_color(if *on { theme.accent } else { theme.text_faint })
                        .cursor_pointer(),
                    format!("prop-check-{key}"),
                )
                .when(*on, |this| {
                    this.bg(theme.accent).child(icon(IconName::Check).size(px(12.)).text_color(theme.on_accent))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.toggle(&clicked, cx)))
                .into_any_element()
            }
            PropertyValue::List(items) => {
                let chips = items.iter().enumerate().map(|(index, item)| {
                    let (clicked, label) = (key.clone(), item.clone());
                    named(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(RADIUS_S)
                            .bg(theme.control)
                            .text_color(theme.text),
                        format!("prop-chip-{key}-{index}"),
                    )
                    .child(label)
                    .child(
                        named(
                            div().flex().items_center().cursor_pointer().text_color(theme.text_muted),
                            format!("prop-chip-remove-{key}-{index}"),
                        )
                        .child(icon(IconName::Close).size(px(12.)))
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_item(&clicked, index, cx))),
                    )
                });
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .children(chips)
                    .child(self.field_view(format!("prop-add-{key}"), row.add.as_ref(), false, px(80.), window, cx))
                    .into_any_element()
            }
            PropertyValue::Other(source) => {
                let source = source.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>();
                named(div().flex_1().min_w_0().truncate().text_color(theme.text_faint), format!("prop-other-{key}"))
                    .child(source.join(" "))
                    .tooltip(tooltip("Edit in the note"))
                    .into_any_element()
            }
            _ => self.field_view(format!("prop-value-{key}"), row.value.as_ref(), row.value_error, px(0.), window, cx),
        };
        let name: AnyElement = match &row.key {
            Some(field) => {
                self.field_view(format!("prop-key-field-{key}"), Some(field), row.key_error, px(KEY_WIDTH), window, cx)
            }
            None => {
                let clicked = key.clone();
                named(
                    div().w(px(KEY_WIDTH)).flex_none().truncate().text_color(theme.text_muted).cursor_pointer(),
                    format!("prop-key-{key}"),
                )
                .child(key.clone())
                .on_click(cx.listener(move |this, _, _, cx| this.start_rename(&clicked, cx)))
                .into_any_element()
            }
        };
        let removed = key.clone();
        let (menu_key, menu_values) = (key.clone(), values(&row.property.value));
        named(
            div()
                .group("properties-row")
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .min_h(px(ROW_HEIGHT))
                .px(px(PADDING))
                .hover(|style| style.bg(theme.surface_hover)),
            format!("prop-row-{key}"),
        )
        .child(name)
        .child(control)
        .child(
            named(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(22.))
                    .rounded(RADIUS_S)
                    .cursor_pointer()
                    .opacity(0.)
                    .group_hover("properties-row", |style| style.opacity(1.))
                    .hover(|style| style.bg(theme.control))
                    .text_color(theme.text_muted),
                format!("prop-remove-{key}"),
            )
            .child(icon(IconName::Close).size(px(14.)))
            .on_click(cx.listener(move |this, _, _, cx| this.remove(&removed, cx))),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                if menu_values.is_empty() {
                    return;
                }
                cx.stop_propagation();
                this.row_menu = Some((event.position, menu_key.clone(), menu_values.clone()));
                cx.notify();
            }),
        )
    }

    /// A field without a border until it has the focus; `error` while its text is refused.
    /// A `width` of 0 fills the row.
    fn field_view(
        &self,
        id: String,
        field: Option<&Field>,
        error: bool,
        width: gpui::Pixels,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let theme = theme(cx);
        let focused = field.is_some_and(|field| field.focused(window, cx));
        let border = if error {
            theme.error
        } else if focused {
            theme.accent
        } else {
            transparent_black()
        };
        named(div(), id)
            .flex()
            .items_center()
            .h(px(22.))
            .px(px(4.))
            .rounded(RADIUS_S)
            .border_1()
            .border_color(border)
            .overflow_hidden()
            .when(width == px(0.), |this| this.flex_1().min_w_0())
            .when(width != px(0.), |this| this.w(width).flex_none())
            .children(field.map(|field| field.editor.clone()))
            .into_any_element()
    }
}

impl PropertiesPanel {
    /// What a right click on a row offers: each value it holds, to rename.
    fn value_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (position, key, values) = self.row_menu.as_ref()?;
        let items: Vec<Stateful<Div>> = values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let (from, key) = (value.clone(), key.clone());
                let label = format!("Rename \"{value}\"…");
                menu_item(format!("prop-value-rename-{key}-{index}"), label, theme.text, theme).on_click(cx.listener(
                    move |panel, _, _, cx| {
                        panel.row_menu = None;
                        cx.emit(AllPropertiesEvent::RenameValue { key: key.clone(), from: from.clone() });
                        cx.notify();
                    },
                ))
            })
            .collect();
        Some(
            deferred(
                anchored().position(*position).snap_to_window().child(
                    menu_surface(theme)
                        .w(px(200.))
                        .on_mouse_down_out(cx.listener(|panel, _, _, cx| {
                            panel.row_menu = None;
                            cx.notify();
                        }))
                        .children(items),
                ),
            )
            .into_any_element(),
        )
    }
}

impl Render for PropertiesPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.all.shown {
            self.realize(window, cx);
        }
        let theme = theme(cx).clone();
        let root = div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .bg(crate::chrome_color(theme.surface, cx))
            .text_color(theme.text)
            .text_size(FONT_UI_SMALL)
            .overflow_hidden()
            .on_action(cx.listener(|this, _: &Commit, window, cx| this.commit_focused(window, cx)))
            .on_action(cx.listener(|this, _: &Revert, window, cx| this.revert(window, cx)))
            .on_action(cx.listener(|this, _: &NextField, window, cx| this.move_focus(1, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousField, window, cx| this.move_focus(-1, window, cx)))
            .child(self.all.header(&theme, cx));
        if self.all.shown {
            return root.child(self.all.body(theme, cx));
        }
        if self.note.is_none() {
            return root.child(
                named(div().p(px(PADDING)), "properties-no-note").text_color(theme.text_faint).child("No note open"),
            );
        }
        let rows: Vec<_> = self.rows.iter().map(|row| self.row_view(row, window, cx)).collect();
        let new = self.new_field.as_ref().map(|field| {
            div().flex().items_center().min_h(px(ROW_HEIGHT)).px(px(PADDING)).child(self.field_view(
                "prop-new".into(),
                Some(field),
                self.new_error,
                px(KEY_WIDTH),
                window,
                cx,
            ))
        });
        let empty = rows.is_empty() && new.is_none();
        root.child(
            div()
                .id("properties-scroll")
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(div().flex().flex_col().w_full().children(rows).children(new))
                .when(empty, |this| {
                    this.child(
                        named(div().p(px(PADDING)), "properties-none")
                            .text_color(theme.text_faint)
                            .child("No properties"),
                    )
                })
                .child(
                    div().p(px(PADDING)).child(
                        named(div(), "properties-add")
                            .flex()
                            .w_auto()
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(RADIUS_S)
                            .cursor_pointer()
                            .bg(theme.control)
                            .hover(|style| style.bg(theme.control_hover))
                            .text_size(FONT_UI_SMALL)
                            .whitespace_nowrap()
                            .child("Add property")
                            .on_click(cx.listener(|this, _, _, cx| this.start_new(cx))),
                    ),
                ),
        )
        .relative()
        .child(olivin_ui::scrollbar("properties-bar", gpui::Axis::Vertical, &self.scroll))
        .children(self.value_menu(&theme, cx))
    }
}

#[cfg(test)]
impl PropertiesPanel {
    /// The key and the type of every row, in order.
    pub(crate) fn rows_for_test(&self) -> Vec<(String, &'static str)> {
        self.rows.iter().map(|row| (row.property.key.clone(), kind(&row.property.value))).collect()
    }

    pub(crate) fn note_for_test(&self) -> Option<&VaultPath> {
        self.note.as_ref()
    }

    /// Whether the value field, or the key field, of a row is marked.
    pub(crate) fn error_for_test(&self, key: &str) -> (bool, bool) {
        self.row(key).map_or((false, false), |row| (row.value_error, row.key_error))
    }

    /// The key being renamed, and whether the row of a new property is open.
    pub(crate) fn editing_for_test(&self) -> (Option<String>, bool) {
        (self.renaming.clone(), self.new_open)
    }

    pub(crate) fn new_error_for_test(&self) -> bool {
        self.new_error
    }
}

#[cfg(test)]
fn kind(value: &PropertyValue) -> &'static str {
    match value {
        PropertyValue::Text(_) => "text",
        PropertyValue::List(_) => "list",
        PropertyValue::Number(_) => "number",
        PropertyValue::Checkbox(_) => "checkbox",
        PropertyValue::Date(_) => "date",
        PropertyValue::DateTime(_) => "datetime",
        PropertyValue::Other(_) => "other",
    }
}
