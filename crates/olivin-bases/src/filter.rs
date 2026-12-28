//! The filter picker: one row of a filter as a property, an operator and a value, and back to its expression.
//!
//! A row the picker cannot show (`read` gives `None`) stays an expression.

use std::collections::BTreeSet;

use olivin_markdown::PropertyValue;

use crate::Files;
use crate::expr::{Expr, Node, Op, Value, parse};

/// The kind of a property: it decides the operators and the picker of the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Number,
    Date,
    Checkbox,
    List,
    File,
    Tags,
    Links,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Is,
    IsNot,
    Contains,
    DoesNotContain,
    StartsWith,
    EndsWith,
    IsEmpty,
    IsNotEmpty,
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    On,
    NotOn,
    Before,
    OnOrBefore,
    After,
    OnOrAfter,
    ContainsAny,
    ContainsAll,
    ContainsNone,
    LinksTo,
    DoesNotLinkTo,
    InFolder,
    NotInFolder,
    HasTag,
    DoesNotHaveTag,
    HasProperty,
    DoesNotHaveProperty,
}

/// One value of a row as the expression writes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    Text(String),
    Number(f64),
    Bool(bool),
    /// `date("…")`
    Date(String),
    /// `link("…")`
    Link(String),
    /// Anything else, as its source: `now() - "7 days"`.
    Expression(String),
}

/// What the value of a row is chosen with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picker {
    None,
    Text,
    Number,
    Date,
    Checkbox,
    /// The values the property has in the vault.
    Values,
    Folders,
    Tags,
    Files,
    Properties,
}

/// A filter row of the picker.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    /// As the base writes it: `status`, `note.status`, `file.name`, `formula.price`.
    pub property: String,
    pub operator: Operator,
    pub values: Vec<Operand>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arity {
    None,
    One,
    Many,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Call {
    Compare(Op),
    Method(&'static str, Arity),
}

const FILE_METHODS: [&str; 4] = ["hasTag", "hasLink", "inFolder", "hasProperty"];

pub fn operators(kind: Kind) -> &'static [Operator] {
    use Operator::*;
    match kind {
        Kind::Text => &[Is, IsNot, Contains, DoesNotContain, StartsWith, EndsWith, IsEmpty, IsNotEmpty],
        Kind::Number => &[Equal, NotEqual, Less, LessOrEqual, Greater, GreaterOrEqual, IsEmpty, IsNotEmpty],
        Kind::Date => &[On, NotOn, Before, OnOrBefore, After, OnOrAfter, IsEmpty, IsNotEmpty],
        Kind::Checkbox => &[Is, IsNot],
        Kind::List => &[Contains, DoesNotContain, ContainsAny, ContainsAll, ContainsNone, IsEmpty, IsNotEmpty],
        Kind::File => &[Is, IsNot, InFolder, NotInFolder, HasProperty, DoesNotHaveProperty],
        Kind::Tags => &[HasTag, DoesNotHaveTag, ContainsAny, ContainsAll, ContainsNone, IsEmpty, IsNotEmpty],
        Kind::Links => &[LinksTo, DoesNotLinkTo, ContainsAny, ContainsAll, ContainsNone, IsEmpty, IsNotEmpty],
    }
}

impl Operator {
    /// The words of the menu.
    pub fn word(self) -> &'static str {
        use Operator::*;
        match self {
            Is => "is",
            IsNot => "is not",
            Contains => "contains",
            DoesNotContain => "does not contain",
            StartsWith => "starts with",
            EndsWith => "ends with",
            IsEmpty => "is empty",
            IsNotEmpty => "is not empty",
            Equal => "=",
            NotEqual => "≠",
            Less => "<",
            LessOrEqual => "≤",
            Greater => ">",
            GreaterOrEqual => "≥",
            On => "on",
            NotOn => "not on",
            Before => "before",
            OnOrBefore => "on or before",
            After => "after",
            OnOrAfter => "on or after",
            ContainsAny => "contains any of",
            ContainsAll => "contains all of",
            ContainsNone => "contains none of",
            LinksTo => "links to",
            DoesNotLinkTo => "does not link to",
            InFolder => "is in folder",
            NotInFolder => "is not in folder",
            HasTag => "has tag",
            DoesNotHaveTag => "does not have tag",
            HasProperty => "has property",
            DoesNotHaveProperty => "does not have property",
        }
    }

    /// True when the row takes a list of values.
    pub fn many(self) -> bool {
        matches!(self, Self::ContainsAny | Self::ContainsAll | Self::ContainsNone)
    }

    pub fn picker(self, kind: Kind) -> Picker {
        use Operator::*;
        match self {
            IsEmpty | IsNotEmpty => Picker::None,
            InFolder | NotInFolder => Picker::Folders,
            HasProperty | DoesNotHaveProperty => Picker::Properties,
            HasTag | DoesNotHaveTag => Picker::Tags,
            LinksTo | DoesNotLinkTo => Picker::Files,
            _ => match kind {
                Kind::Number => Picker::Number,
                Kind::Date => Picker::Date,
                Kind::Checkbox => Picker::Checkbox,
                Kind::File | Kind::Links => Picker::Files,
                Kind::Tags => Picker::Tags,
                Kind::List => Picker::Values,
                Kind::Text if matches!(self, Is | IsNot) => Picker::Values,
                Kind::Text => Picker::Text,
            },
        }
    }

    /// `(negated, call)`: the shape of the expression for a row of this property.
    fn form(self, property: &str) -> (bool, Call) {
        use Operator::*;
        let method = |name, arity| Call::Method(name, arity);
        match self {
            Is | Equal | On => (false, Call::Compare(Op::Eq)),
            IsNot | NotEqual | NotOn => (false, Call::Compare(Op::Ne)),
            Less | Before => (false, Call::Compare(Op::Lt)),
            LessOrEqual | OnOrBefore => (false, Call::Compare(Op::Le)),
            Greater | After => (false, Call::Compare(Op::Gt)),
            GreaterOrEqual | OnOrAfter => (false, Call::Compare(Op::Ge)),
            Contains => (false, method("contains", Arity::One)),
            DoesNotContain => (true, method("contains", Arity::One)),
            StartsWith => (false, method("startsWith", Arity::One)),
            EndsWith => (false, method("endsWith", Arity::One)),
            IsEmpty => (false, method("isEmpty", Arity::None)),
            IsNotEmpty => (true, method("isEmpty", Arity::None)),
            ContainsAny => (false, method("containsAny", Arity::Many)),
            ContainsAll => (false, method("containsAll", Arity::Many)),
            ContainsNone => (true, method("containsAny", Arity::Many)),
            LinksTo | DoesNotLinkTo => {
                let name = if property == "file.links" { "hasLink" } else { "contains" };
                (self == DoesNotLinkTo, method(name, Arity::One))
            }
            InFolder => (false, method("inFolder", Arity::One)),
            NotInFolder => (true, method("inFolder", Arity::One)),
            HasTag | DoesNotHaveTag => {
                let name = if property == "file.tags" { "hasTag" } else { "contains" };
                (self == DoesNotHaveTag, method(name, Arity::One))
            }
            HasProperty => (false, method("hasProperty", Arity::One)),
            DoesNotHaveProperty => (true, method("hasProperty", Arity::One)),
        }
    }
}

impl Condition {
    /// The expression of the row, as Obsidian writes it.
    pub fn expression(&self) -> String {
        let (negated, call) = self.operator.form(&self.property);
        let values = || self.values.iter().map(Operand::source).collect::<Vec<_>>().join(", ");
        let first = || self.values.first().map_or_else(|| "\"\"".to_owned(), Operand::source);
        let text = match call {
            Call::Compare(op) => format!("{} {} {}", property_source(&self.property), op_text(op), first()),
            Call::Method(name, arity) => {
                let receiver =
                    if FILE_METHODS.contains(&name) { "file".to_owned() } else { property_source(&self.property) };
                let arguments = match arity {
                    Arity::None => String::new(),
                    Arity::One => first(),
                    Arity::Many => values(),
                };
                format!("{receiver}.{name}({arguments})")
            }
        };
        if negated { format!("!{text}") } else { text }
    }
}

/// The row an expression is, if the picker can show it. `kind_of` gives the kind of a property.
pub fn read(text: &str, kind_of: impl Fn(&str) -> Kind) -> Option<Condition> {
    let expr = parse(text).ok()?;
    let (negated, inner) = match &expr.kind {
        Node::Unary(Op::Not, inner) => (true, inner.as_ref()),
        _ => (false, &expr),
    };
    let (property, call, values) = match &inner.kind {
        Node::Binary(op, left, right) if matches!(op, Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge) => {
            (property(left)?, Call::Compare(*op), vec![operand(right)])
        }
        Node::Method(receiver, name, args) => {
            let name = METHODS.iter().copied().find(|known| known == name)?;
            let property = match (&receiver.kind, name) {
                (Node::Name(file), "hasTag") if file == "file" => "file.tags".to_owned(),
                (Node::Name(file), "hasLink") if file == "file" => "file.links".to_owned(),
                (Node::Name(file), "inFolder" | "hasProperty") if file == "file" => "file".to_owned(),
                (_, name) if FILE_METHODS.contains(&name) => return None,
                _ => property(receiver)?,
            };
            let arity = match args.len() {
                0 => Arity::None,
                1 => Arity::One,
                _ => Arity::Many,
            };
            (property, Call::Method(name, arity), args.iter().map(operand).collect())
        }
        _ => return None,
    };
    let kind = kind_of(&property);
    let operator = operators(kind).iter().copied().find(|operator| {
        let (want_negated, want) = operator.form(&property);
        want_negated == negated
            && match (want, call) {
                (Call::Method(a, Arity::Many), Call::Method(b, Arity::One | Arity::Many)) => a == b,
                (want, call) => want == call,
            }
    })?;
    Some(Condition { property, operator, values })
}

const METHODS: [&str; 10] = [
    "contains",
    "startsWith",
    "endsWith",
    "isEmpty",
    "containsAny",
    "containsAll",
    "hasTag",
    "hasLink",
    "inFolder",
    "hasProperty",
];

fn op_text(op: Op) -> &'static str {
    match op {
        Op::Or => "||",
        Op::And => "&&",
        Op::Eq => "==",
        Op::Ne => "!=",
        Op::Lt => "<",
        Op::Le => "<=",
        Op::Gt => ">",
        Op::Ge => ">=",
        Op::Add => "+",
        Op::Sub => "-",
        Op::Mul => "*",
        Op::Div => "/",
        Op::Rem => "%",
        Op::Not => "!",
    }
}

fn identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$'))
        && chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
        && !matches!(name, "true" | "false" | "null")
}

/// A property as an expression: `status`, `note["due date"]`, `formula.price`.
fn property_source(property: &str) -> String {
    let (namespace, name) = match property.split_once('.') {
        Some((namespace @ ("note" | "file" | "formula"), name)) => (namespace, name),
        _ if property == "file" => return "file".to_owned(),
        _ => ("", property),
    };
    match (namespace, identifier(name)) {
        ("", true) => name.to_owned(),
        ("", false) => format!("note[{}]", quote(name)),
        (namespace, true) => format!("{namespace}.{name}"),
        (namespace, false) => format!("{namespace}[{}]", quote(name)),
    }
}

fn property(expr: &Expr) -> Option<String> {
    match &expr.kind {
        Node::Name(name) if !matches!(name.as_str(), "note" | "formula" | "this") => Some(name.clone()),
        Node::Member(namespace, name) => match &namespace.kind {
            Node::Name(space) if matches!(space.as_str(), "note" | "file" | "formula") => {
                Some(format!("{space}.{name}"))
            }
            _ => None,
        },
        Node::Index(namespace, key) => match (&namespace.kind, &key.kind) {
            (Node::Name(space), Node::Literal(Value::Text(name)))
                if matches!(space.as_str(), "note" | "file" | "formula") =>
            {
                Some(format!("{space}.{name}"))
            }
            _ => None,
        },
        _ => None,
    }
}

fn operand(expr: &Expr) -> Operand {
    match &expr.kind {
        Node::Literal(Value::Text(text)) => Operand::Text(text.clone()),
        Node::Literal(Value::Number(number)) => Operand::Number(*number),
        Node::Literal(Value::Bool(value)) => Operand::Bool(*value),
        Node::Unary(Op::Sub, inner) if matches!(inner.kind, Node::Literal(Value::Number(_))) => match inner.kind {
            Node::Literal(Value::Number(number)) => Operand::Number(-number),
            _ => Operand::Expression(print(expr)),
        },
        Node::Call(name, args) if matches!(name.as_str(), "date" | "link") && args.len() == 1 => {
            match args.first().map(|arg| &arg.kind) {
                Some(Node::Literal(Value::Text(text))) if name == "date" => Operand::Date(text.clone()),
                Some(Node::Literal(Value::Text(text))) => Operand::Link(text.clone()),
                _ => Operand::Expression(print(expr)),
            }
        }
        _ => Operand::Expression(print(expr)),
    }
}

impl Operand {
    pub fn source(&self) -> String {
        match self {
            Self::Text(text) => quote(text),
            Self::Number(number) => number_text(*number),
            Self::Bool(value) => value.to_string(),
            Self::Date(date) => format!("date({})", quote(date)),
            Self::Link(target) => format!("link({})", quote(target)),
            Self::Expression(source) if source.trim().is_empty() => "\"\"".to_owned(),
            // An expression that binds weaker than a comparison must keep its own parentheses.
            Self::Expression(source) => match parse(source) {
                Ok(expr) if matches!(expr.kind, Node::Binary(op, ..) if precedence(op) < 5) => format!("({source})"),
                _ => source.clone(),
            },
        }
    }

    /// What the value field shows.
    pub fn label(&self) -> String {
        match self {
            Self::Text(text) | Self::Date(text) | Self::Expression(text) => text.clone(),
            Self::Number(number) => number_text(*number),
            Self::Bool(value) => value.to_string(),
            Self::Link(target) => format!("[[{target}]]"),
        }
    }

    /// The value a picker gives as text: `[[x]]` is a link, a number for a number, a date for a date.
    pub fn from_picked(text: &str, picker: Picker) -> Self {
        if let Some(link) = text.strip_prefix("[[").and_then(|rest| rest.strip_suffix("]]")) {
            return Self::Link(link.to_owned());
        }
        match picker {
            Picker::Number => {
                text.trim().parse::<f64>().map_or_else(|_| Self::Expression(text.to_owned()), Self::Number)
            }
            Picker::Date if is_date(text.trim()) => Self::Date(text.trim().to_owned()),
            Picker::Date => Self::Expression(text.to_owned()),
            Picker::Checkbox => Self::Bool(text == "true"),
            Picker::Files => Self::Link(text.strip_suffix(".md").unwrap_or(text).to_owned()),
            _ => Self::Text(text.to_owned()),
        }
    }
}

fn is_date(text: &str) -> bool {
    let parts = text.split('-').collect::<Vec<_>>();
    matches!(parts.as_slice(), [y, m, d] if y.len() == 4 && m.len() == 2 && d.len() == 2
        && parts.iter().all(|part| part.bytes().all(|b| b.is_ascii_digit())))
}

fn number_text(number: f64) -> String {
    if number == 0.0 { "0".to_owned() } else { number.to_string() }
}

fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn precedence(op: Op) -> u8 {
    match op {
        Op::Or => 1,
        Op::And => 2,
        Op::Eq | Op::Ne => 3,
        Op::Lt | Op::Le | Op::Gt | Op::Ge => 4,
        Op::Add | Op::Sub => 5,
        Op::Mul | Op::Div | Op::Rem => 6,
        Op::Not => 7,
    }
}

/// An expression as text that parses to the same tree.
pub fn print(expr: &Expr) -> String {
    print_at(expr, 0)
}

fn print_at(expr: &Expr, outer: u8) -> String {
    let list = |items: &[Expr]| items.iter().map(print).collect::<Vec<_>>().join(", ");
    match &expr.kind {
        Node::Literal(value) => match value {
            Value::Text(text) => quote(text),
            Value::Number(number) => number_text(*number),
            Value::Null => "null".to_owned(),
            other => other.display(),
        },
        Node::Name(name) => name.clone(),
        Node::List(items) => format!("[{}]", list(items)),
        Node::Object(entries) => {
            let entries = entries.iter().map(|(key, value)| format!("{}: {}", quote(key), print(value)));
            format!("{{{}}}", entries.collect::<Vec<_>>().join(", "))
        }
        Node::Unary(op, inner) => format!("{}{}", op_text(*op), print_at(inner, 7)),
        Node::Binary(op, left, right) => {
            let level = precedence(*op);
            let text = format!("{} {} {}", print_at(left, level), op_text(*op), print_at(right, level + 1));
            if level < outer { format!("({text})") } else { text }
        }
        Node::Member(inner, name) => format!("{}.{name}", print_at(inner, 8)),
        Node::Index(inner, key) => format!("{}[{}]", print_at(inner, 8), print(key)),
        Node::Call(name, args) => format!("{name}({})", list(args)),
        Node::Method(inner, name, args) => format!("{}.{name}({})", print_at(inner, 8), list(args)),
    }
}

/// The kind of a property from its name and the values the vault has for it.
pub fn kind(property: &str, files: &dyn Files) -> Kind {
    match property {
        "file" | "file.file" => return Kind::File,
        "file.size" => return Kind::Number,
        "file.ctime" | "file.mtime" => return Kind::Date,
        "file.tags" => return Kind::Tags,
        "file.links" | "file.embeds" | "file.backlinks" => return Kind::Links,
        _ if property.starts_with("file.") || property.starts_with("formula.") => return Kind::Text,
        _ => {}
    }
    let name = property.strip_prefix("note.").unwrap_or(property);
    if name == "tags" {
        return Kind::Tags;
    }
    // Every note with a value counts: one empty or odd value must not decide for all.
    let mut kinds = files
        .all()
        .iter()
        .filter_map(|file| file.properties.iter().find(|(key, _)| key == name))
        .filter_map(|(_, value)| value_kind(value));
    let Some(first) = kinds.next() else { return Kind::Text };
    kinds.fold(first, |all, one| match (all, one) {
        (a, b) if a == b => a,
        (Kind::List, Kind::Links) | (Kind::Links, Kind::List) => Kind::List,
        _ => Kind::Text,
    })
}

/// The kind one value shows; `None` for an empty one.
fn value_kind(value: &PropertyValue) -> Option<Kind> {
    let link = |text: &str| text.starts_with("[[") && text.ends_with("]]");
    Some(match value {
        PropertyValue::Number(_) => Kind::Number,
        PropertyValue::Checkbox(_) => Kind::Checkbox,
        PropertyValue::Date(_) | PropertyValue::DateTime(_) => Kind::Date,
        PropertyValue::List(items) if items.is_empty() => return None,
        PropertyValue::List(items) if items.iter().all(|item| link(item)) => Kind::Links,
        PropertyValue::List(_) => Kind::List,
        PropertyValue::Text(text) | PropertyValue::Other(text) if text.trim().is_empty() => return None,
        PropertyValue::Text(text) if link(text) => Kind::Links,
        PropertyValue::Text(_) | PropertyValue::Other(_) => Kind::Text,
    })
}

/// The values a picker offers, in order, each once.
pub fn choices(picker: Picker, property: &str, files: &dyn Files) -> Vec<String> {
    let mut out = BTreeSet::new();
    let name = property.strip_prefix("note.").unwrap_or(property);
    for file in files.all() {
        match picker {
            Picker::Folders => {
                let mut folder = file.path.parent();
                while let Some(path) = folder {
                    out.insert(path.as_str().to_owned());
                    folder = path.parent();
                }
            }
            Picker::Tags => out.extend(file.tags.iter().cloned()),
            Picker::Files => {
                out.insert(file.path.as_str().to_owned());
            }
            Picker::Properties => out.extend(file.properties.iter().map(|(key, _)| key.clone())),
            Picker::Values => {
                for (_, value) in file.properties.iter().filter(|(key, _)| key == name) {
                    match value {
                        PropertyValue::List(items) => out.extend(items.iter().cloned()),
                        PropertyValue::Text(text) | PropertyValue::Other(text) => {
                            out.insert(text.clone());
                        }
                        PropertyValue::Number(number) => {
                            out.insert(number_text(*number));
                        }
                        PropertyValue::Checkbox(value) => {
                            out.insert(value.to_string());
                        }
                        PropertyValue::Date(text) | PropertyValue::DateTime(text) => {
                            out.insert(text.clone());
                        }
                    }
                }
            }
            Picker::None | Picker::Text | Picker::Number | Picker::Date | Picker::Checkbox => {}
        }
    }
    out.into_iter().filter(|value| !value.is_empty()).collect()
}

#[cfg(test)]
#[path = "filter_tests.rs"]
mod filter_tests;
