use std::cmp::Ordering;
use std::sync::Arc;

use olivin_core::VaultPath;

use super::{DateValue, Duration, RegexValue};

#[derive(Clone, Debug)]
pub struct LinkValue {
    pub target: String,
    pub heading: Option<String>,
    pub path: Option<VaultPath>,
    pub display: Option<Arc<Value>>,
}

#[derive(Clone, Debug)]
pub struct UrlValue {
    pub address: String,
    pub display: Option<Arc<Value>>,
}

#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Date(DateValue),
    Duration(Duration),
    List(Arc<[Value]>),
    Object(Arc<[(String, Value)]>),
    Link(LinkValue),
    Url(UrlValue),
    File(VaultPath),
    Regex(RegexValue),
    Html(String),
    Image(String),
    Icon(String),
    Error(String),
}

pub(super) const MAX_BYTES: usize = 1_000_000;
pub(super) const MAX_ITEMS: usize = 100_000;

impl Value {
    pub fn list(items: impl IntoIterator<Item = Value>) -> Self {
        Self::List(items.into_iter().collect())
    }

    pub fn truthy(&self) -> bool {
        match self {
            Self::Null | Self::Error(_) => false,
            Self::Bool(value) => *value,
            Self::Number(value) => *value != 0.0 && !value.is_nan(),
            Self::Text(value) => !value.is_empty(),
            _ => true,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "boolean",
            Self::Number(_) => "number",
            Self::Text(_) => "string",
            Self::Date(_) => "date",
            Self::Duration(_) => "duration",
            Self::List(_) => "list",
            Self::Object(_) => "object",
            Self::Link(_) => "link",
            Self::Url(_) => "url",
            Self::File(_) => "file",
            Self::Regex(_) => "regexp",
            Self::Html(_) => "html",
            Self::Image(_) => "image",
            Self::Icon(_) => "icon",
            Self::Error(_) => "error",
        }
    }

    /// Text a cell can display without rendering HTML, images, or icons.
    pub fn display(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(value) => value.to_string(),
            Self::Number(value) => {
                if *value == 0.0 {
                    "0".into()
                } else {
                    value.to_string()
                }
            }
            Self::Text(value) | Self::Html(value) | Self::Image(value) | Self::Icon(value) | Self::Error(value) => {
                value.clone()
            }
            Self::Date(value) => value.display(),
            Self::Duration(value) => value.display(),
            Self::List(items) => items.iter().map(Self::display).collect::<Vec<_>>().join(", "),
            Self::Object(items) => {
                let items = items.iter().map(|(key, value)| format!("{key}: {}", value.display()));
                format!("{{{}}}", items.collect::<Vec<_>>().join(", "))
            }
            Self::Link(link) => link.display.as_ref().map_or_else(
                || match &link.heading {
                    None => link.target.clone(),
                    Some(heading) => format!("{}#{heading}", link.target),
                },
                |value| value.display(),
            ),
            Self::Url(url) => url.display.as_ref().map_or_else(|| url.address.clone(), |value| value.display()),
            Self::File(path) => path.as_str().to_owned(),
            Self::Regex(regex) => format!("/{}/{}", regex.pattern.replace('/', r"\/"), regex.flags),
        }
    }

    /// Ascending order, with null last and a fixed rank for unlike types.
    pub fn compare(&self, other: &Self) -> Ordering {
        self.rank().cmp(&other.rank()).then_with(|| match (self, other) {
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Number(a), Self::Number(b)) => number_cmp(*a, *b),
            (Self::Date(a), Self::Date(b)) => a.milliseconds().cmp(&b.milliseconds()),
            (Self::Duration(a), Self::Duration(b)) => number_cmp(a.total_milliseconds(), b.total_milliseconds())
                .then_with(|| number_cmp(a.months, b.months))
                .then_with(|| number_cmp(a.milliseconds, b.milliseconds)),
            (Self::List(a), Self::List(b)) => compare_lists(a, b),
            (Self::Object(a), Self::Object(b)) => compare_objects(a, b),
            (Self::Link(_) | Self::File(_), Self::Link(_) | Self::File(_)) => {
                let (a, a_heading, a_resolved) = self.link_key();
                let (b, b_heading, b_resolved) = other.link_key();
                alphabetic(a, b).then_with(|| a_heading.cmp(&b_heading)).then_with(|| a_resolved.cmp(&b_resolved))
            }
            (Self::Url(a), Self::Url(b)) => alphabetic(&a.address, &b.address),
            (Self::Regex(a), Self::Regex(b)) => a.pattern.cmp(&b.pattern).then_with(|| a.flags.cmp(&b.flags)),
            (Self::Null, Self::Null) => Ordering::Equal,
            _ => alphabetic(&self.display(), &other.display()),
        })
    }

    fn rank(&self) -> u8 {
        match self {
            Self::Bool(_) => 0,
            Self::Number(_) => 1,
            Self::Text(_) => 2,
            Self::Date(_) => 3,
            Self::Duration(_) => 4,
            Self::Link(_) | Self::File(_) => 5,
            Self::Url(_) => 6,
            Self::List(_) => 7,
            Self::Object(_) => 8,
            Self::Regex(_) => 9,
            Self::Html(_) => 10,
            Self::Image(_) => 11,
            Self::Icon(_) => 12,
            Self::Error(_) => 13,
            Self::Null => 14,
        }
    }

    fn link_key(&self) -> (&str, Option<&str>, bool) {
        match self {
            Self::File(path) | Self::Link(LinkValue { path: Some(path), .. }) => (path.as_str(), None, true),
            Self::Link(link) => (&link.target, link.heading.as_deref(), false),
            _ => ("", None, false),
        }
    }

    pub(super) fn check(&self, items: &mut usize, bytes: &mut usize, depth: usize) -> Result<(), String> {
        if depth == super::parser::MAX_DEPTH || *items == 0 {
            return Err("value is too large or deeply nested".into());
        }
        *items -= 1;
        let use_bytes = |bytes: &mut usize, used| {
            *bytes = bytes.checked_sub(used).ok_or_else(|| "value is too large".to_owned())?;
            Ok::<(), String>(())
        };
        match self {
            Self::List(items_list) => {
                for item in items_list.iter() {
                    item.check(items, bytes, depth + 1)?;
                }
            }
            Self::Object(entries) => {
                for (key, value) in entries.iter() {
                    use_bytes(bytes, key.len())?;
                    value.check(items, bytes, depth + 1)?;
                }
            }
            Self::Link(link) => {
                use_bytes(bytes, link.target.len())?;
                use_bytes(bytes, link.heading.as_ref().map_or(0, String::len))?;
                if let Some(value) = &link.display {
                    value.check(items, bytes, depth + 1)?;
                }
            }
            Self::Url(url) => {
                use_bytes(bytes, url.address.len())?;
                if let Some(value) = &url.display {
                    value.check(items, bytes, depth + 1)?;
                }
            }
            Self::Text(text) | Self::Html(text) | Self::Image(text) | Self::Icon(text) => use_bytes(bytes, text.len())?,
            Self::Error(message) => return Err(message.clone()),
            _ => {}
        }
        Ok(())
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        self.compare(other).is_eq()
    }
}

fn number_cmp(a: f64, b: f64) -> Ordering {
    if a == b { Ordering::Equal } else { a.total_cmp(&b) }
}

fn alphabetic(a: &str, b: &str) -> Ordering {
    a.chars().flat_map(char::to_lowercase).cmp(b.chars().flat_map(char::to_lowercase)).then_with(|| a.cmp(b))
}

fn compare_lists(a: &[Value], b: &[Value]) -> Ordering {
    a.iter().zip(b).map(|(a, b)| a.compare(b)).find(|order| !order.is_eq()).unwrap_or_else(|| a.len().cmp(&b.len()))
}

fn compare_objects(a: &[(String, Value)], b: &[(String, Value)]) -> Ordering {
    let mut a: Vec<_> = a.iter().collect();
    let mut b: Vec<_> = b.iter().collect();
    a.sort_by(|(a, _), (b, _)| a.cmp(b));
    b.sort_by(|(a, _), (b, _)| a.cmp(b));
    a.iter()
        .zip(&b)
        .map(|((ak, av), (bk, bv))| ak.cmp(bk).then_with(|| av.compare(bv)))
        .find(|order| !order.is_eq())
        .unwrap_or_else(|| a.len().cmp(&b.len()))
}
