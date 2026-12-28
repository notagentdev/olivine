//! The kinds of a property value, and the conversions between them. A
//! conversion is offered only when the writer can hold the result and reads it
//! back as the kind asked for, so nothing is guessed.
//!
//! Contract: `docs/contracts.md`, "olivin (the app): a property renamed in
//! every note".

use olivin_markdown::{PropertyValue, properties, set_property};

/// A kind a property value can be changed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Text,
    List,
    Number,
    Checkbox,
    Date,
    DateTime,
}

/// Every kind, in the order the menu lists them.
pub(crate) const ALL: [Kind; 6] = [Kind::Text, Kind::List, Kind::Number, Kind::Checkbox, Kind::Date, Kind::DateTime];

impl Kind {
    /// What the menu calls this kind.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::List => "List",
            Self::Number => "Number",
            Self::Checkbox => "Checkbox",
            Self::Date => "Date",
            Self::DateTime => "Date and time",
        }
    }

    /// The name of this kind in element ids.
    pub(crate) fn slug(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::List => "list",
            Self::Number => "number",
            Self::Checkbox => "checkbox",
            Self::Date => "date",
            Self::DateTime => "datetime",
        }
    }

    /// The kind of `value`, and `None` for a value the index does not type.
    pub(crate) fn of(value: &PropertyValue) -> Option<Self> {
        match value {
            PropertyValue::Text(_) => Some(Self::Text),
            PropertyValue::List(_) => Some(Self::List),
            PropertyValue::Number(_) => Some(Self::Number),
            PropertyValue::Checkbox(_) => Some(Self::Checkbox),
            PropertyValue::Date(_) => Some(Self::Date),
            PropertyValue::DateTime(_) => Some(Self::DateTime),
            PropertyValue::Other(_) => None,
        }
    }
}

/// Whether the text the writer gives for `value` reads back as `value`: the
/// kind holds it, with nothing lost.
pub(crate) fn holds(value: &PropertyValue) -> bool {
    let edit = set_property("", "k", value);
    edit.range == (0..0) && properties(&edit.text).first().is_some_and(|property| property.value == *value)
}

/// `value` as a value of kind `to`, and `None` when the kinds do not meet
/// halfway: no change of kind invents text or throws text away.
pub(crate) fn convert(value: &PropertyValue, to: Kind) -> Option<PropertyValue> {
    if Kind::of(value) == Some(to) {
        return None;
    }
    let source = text(value)?;
    let converted = match to {
        Kind::Text => PropertyValue::Text(source),
        Kind::List => PropertyValue::List(vec![source]),
        Kind::Number => PropertyValue::Number(source.trim().parse::<f64>().ok().filter(|number| number.is_finite())?),
        Kind::Checkbox => match source.trim() {
            "true" => PropertyValue::Checkbox(true),
            "false" => PropertyValue::Checkbox(false),
            _ => return None,
        },
        Kind::Date => PropertyValue::Date(source),
        Kind::DateTime => PropertyValue::DateTime(source),
    };
    holds(&converted).then_some(converted)
}

/// The one piece of text a value is worth, and `None` when it holds several.
fn text(value: &PropertyValue) -> Option<String> {
    match value {
        PropertyValue::Text(text) | PropertyValue::Date(text) | PropertyValue::DateTime(text) => Some(text.clone()),
        PropertyValue::Number(number) => Some(number.to_string()),
        PropertyValue::Checkbox(on) => Some(on.to_string()),
        PropertyValue::List(items) => match items.as_slice() {
            [item] => Some(item.clone()),
            _ => None,
        },
        PropertyValue::Other(_) => None,
    }
}

#[cfg(test)]
#[path = "property_kind_tests.rs"]
mod property_kind_tests;
