use olivin_core::VaultPath;
use olivin_markdown::PropertyValue;
use saphyr::{LoadableYamlNode, Scalar, Yaml};

use crate::{FileRecord, LinkRef};

use super::{DateValue, LinkValue, Scope, UrlValue, Value};

impl Scope<'_> {
    pub(super) fn record(&self, path: &VaultPath) -> Option<&FileRecord> {
        [self.row, self.this].into_iter().flatten().find(|record| &record.path == path).or_else(|| self.files.get(path))
    }

    pub(super) fn resolve(&self, target: &str, from: Option<&VaultPath>) -> Option<VaultPath> {
        if target.is_empty() {
            return from.cloned();
        }
        from.or_else(|| self.files.all().first().map(|file| &file.path))
            .and_then(|origin| self.files.resolve(target, origin))
            .or_else(|| VaultPath::new(target).filter(|path| self.record(path).is_some()))
    }

    pub(super) fn note_property(&self, record: Option<&FileRecord>, key: &str) -> Value {
        record
            .and_then(|record| {
                record
                    .properties
                    .iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| self.property(value, &record.path))
            })
            .unwrap_or(Value::Null)
    }

    pub(super) fn link(&self, target: &str, from: Option<&VaultPath>) -> Value {
        if is_url(target) {
            return Value::Url(UrlValue { address: target.into(), display: None });
        }
        let (target, display) = wiki(target).map_or((target, None), |content| {
            content.split_once('|').map_or((content, None), |(target, display)| (target, Some(display)))
        });
        let (target, heading) =
            target.split_once('#').map_or((target, None), |(target, heading)| (target, Some(heading)));
        Value::Link(LinkValue {
            target: target.into(),
            heading: heading.map(str::to_owned),
            path: self.resolve(target, from),
            display: display.map(|display| Value::Text(display.into()).into()),
        })
    }

    pub(super) fn file_field(&self, path: &VaultPath, name: &str) -> Value {
        let record = self.record(path);
        match name {
            "file" => Value::File(path.clone()),
            "name" => Value::Text(path.file_name().into()),
            "basename" => Value::Text(path.stem().into()),
            "path" => Value::Text(path.as_str().into()),
            "folder" => Value::Text(path.parent().map_or_else(String::new, String::from)),
            "ext" => Value::Text(path.extension().unwrap_or_default().into()),
            "size" => record.map_or(Value::Null, |file| Value::Number(file.size as f64)),
            "properties" | "note" => Value::Object(
                record
                    .into_iter()
                    .flat_map(|file| &file.properties)
                    .map(|(key, value)| (key.clone(), self.property(value, path)))
                    .collect(),
            ),
            "tags" => Value::list(record.into_iter().flat_map(|file| &file.tags).cloned().map(Value::Text)),
            "links" | "embeds" => Value::list(
                record
                    .into_iter()
                    .flat_map(|file| &file.links)
                    .filter(|link| name == "links" || link.embed)
                    .map(link_ref),
            ),
            "ctime" => record
                .and_then(|file| file.created)
                .map_or(Value::Null, |time| Value::Date(DateValue::from_moment(time))),
            "mtime" => record
                .and_then(|file| file.modified)
                .map_or(Value::Null, |time| Value::Date(DateValue::from_moment(time))),
            "backlinks" => Value::list(self.files.backlinks(path).into_iter().map(|path| file_link(path, None))),
            _ => self.note_property(record, name),
        }
    }

    fn property(&self, value: &PropertyValue, from: &VaultPath) -> Value {
        match value {
            PropertyValue::Text(text) => self.property_text(text, from),
            PropertyValue::List(items) => Value::list(items.iter().map(|text| self.property_text(text, from))),
            PropertyValue::Checkbox(value) => Value::Bool(*value),
            PropertyValue::Number(value) => Value::Number(*value),
            PropertyValue::Date(text) | PropertyValue::DateTime(text) => {
                DateValue::parse(text).map_or_else(|| Value::Error(format!("invalid date: {text}")), Value::Date)
            }
            PropertyValue::Other(text) => {
                // The Markdown front matter API retains unsupported nested YAML as raw text.
                // Keep parsing bounded and don't expand YAML aliases.
                if text.len() <= 16_384
                    && text.lines().count() <= 64
                    && text.matches(['[', '{']).count() <= 32
                    && !text.contains(['&', '*'])
                    && let Ok(docs) = Yaml::load_from_str(text)
                    && let Some(doc @ (Yaml::Mapping(_) | Yaml::Sequence(_))) = docs.first()
                {
                    return self.yaml(doc, from);
                }
                Value::Text(text.clone())
            }
        }
    }

    fn property_text(&self, text: &str, from: &VaultPath) -> Value {
        if wiki(text).is_some() || is_url(text) { self.link(text, Some(from)) } else { Value::Text(text.into()) }
    }

    fn yaml(&self, value: &Yaml<'_>, from: &VaultPath) -> Value {
        match value {
            Yaml::Value(Scalar::String(text)) | Yaml::Representation(text, ..) => self.property_text(text, from),
            Yaml::Value(Scalar::Integer(value)) => Value::Number(*value as f64),
            Yaml::Value(Scalar::FloatingPoint(value)) => Value::Number(value.0),
            Yaml::Value(Scalar::Boolean(value)) => Value::Bool(*value),
            Yaml::Sequence(items) => Value::list(items.iter().map(|item| self.yaml(item, from))),
            Yaml::Mapping(entries) => Value::Object(
                entries
                    .iter()
                    .filter_map(|(key, value)| Some((key.as_str()?.to_owned(), self.yaml(value, from))))
                    .collect(),
            ),
            _ => Value::Null,
        }
    }
}

pub(super) fn file_link(path: VaultPath, display: Option<Value>) -> Value {
    Value::Link(LinkValue {
        target: path.as_str().into(),
        heading: None,
        path: Some(path),
        display: display.map(Into::into),
    })
}

fn link_ref(link: &LinkRef) -> Value {
    Value::Link(LinkValue {
        target: link.target.clone(),
        heading: None,
        path: link.path.clone(),
        display: link.display.as_ref().map(|display| Value::Text(display.clone()).into()),
    })
}

fn wiki(text: &str) -> Option<&str> {
    let content = text.strip_prefix("[[")?.strip_suffix("]]")?;
    (!content.is_empty() && !content.contains(['[', ']', '\r', '\n'])).then_some(content)
}

fn is_url(text: &str) -> bool {
    let Some((scheme, rest)) = text.split_once("://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && !authority.is_empty()
        && !text.contains(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '\\' | '"'))
}
