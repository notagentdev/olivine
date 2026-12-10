use std::path::Path;

use olivin_core::VaultPath;

use super::super::eval::ResultValue;
use super::super::properties::file_link;
use super::super::{LinkValue, Scope};
use super::{Value, arity, as_text, next, unknown};

pub(super) fn file_path(
    scope: &Scope<'_>,
    value: &Value,
    from: Option<&VaultPath>,
) -> Result<Option<VaultPath>, String> {
    let path = match value {
        Value::File(path) => return Ok(Some(path.clone())),
        Value::Link(link) => link.path.clone(),
        Value::Text(text) => match scope.link(text, from) {
            Value::Link(link) => link.path,
            _ => None,
        },
        Value::Url(_) => None,
        _ => return Err(format!("expected a file or path, got {}", value.type_name())),
    };
    Ok(path.filter(|path| scope.record(path).is_some()))
}

pub(super) fn image_path(value: &Value) -> Result<String, String> {
    match value {
        Value::File(path) | Value::Link(LinkValue { path: Some(path), .. }) => Ok(path.as_str().into()),
        Value::Link(link) => Ok(link.target.clone()),
        Value::Text(text) => Ok(text.clone()),
        Value::Url(url) => Ok(url.address.clone()),
        _ => Err("image expects a file, path, or URL".into()),
    }
}

pub(super) fn link_method(scope: &Scope<'_>, link: LinkValue, name: &str, args: &[Value]) -> ResultValue {
    match name {
        "asFile" => {
            arity(name, args.len(), (0, 0))?;
            Ok(file_path(scope, &Value::Link(link), scope.origin())?.map_or(Value::Null, Value::File))
        }
        "linksTo" => {
            arity(name, args.len(), (1, 1))?;
            let other = next(&mut args.iter())?;
            match link.path {
                Some(path) => has_link(scope, &path, other),
                None => Ok(Value::Bool(false)),
            }
        }
        _ => Err(unknown("link", name)),
    }
}

pub(super) fn file_method(scope: &Scope<'_>, path: VaultPath, name: &str, args: &[Value]) -> ResultValue {
    arity(
        name,
        args.len(),
        match name {
            "asLink" => (0, 1),
            "hasTag" => (1, usize::MAX),
            "hasLink" | "hasProperty" | "inFolder" => (1, 1),
            _ => return Err(unknown("file", name)),
        },
    )?;
    let record = scope.record(&path);
    match name {
        "asLink" => {
            let display = args.first().map(as_text).transpose()?.map(|display| Value::Text(display.into()));
            Ok(file_link(path, display))
        }
        "hasLink" => has_link(scope, &path, next(&mut args.iter())?),
        "hasProperty" => {
            let name = as_text(next(&mut args.iter())?)?;
            Ok(Value::Bool(record.is_some_and(|file| file.properties.iter().any(|(key, _)| key == name))))
        }
        "hasTag" => {
            let tags = args.iter().map(|tag| Ok(normal_tag(as_text(tag)?))).collect::<Result<Vec<_>, String>>()?;
            Ok(Value::Bool(record.is_some_and(|file| {
                file.tags.iter().map(|tag| normal_tag(tag)).any(|tag| {
                    tags.iter().any(|check| {
                        !check.is_empty()
                            && (tag == *check || tag.strip_prefix(check).is_some_and(|rest| rest.starts_with('/')))
                    })
                })
            })))
        }
        "inFolder" => {
            let raw = as_text(next(&mut args.iter())?)?;
            let in_folder = if raw.split(['/', '\\']).all(|part| part.is_empty() || part == ".") {
                true
            } else if let Some(folder) = VaultPath::new(raw) {
                path.parent().is_some_and(|parent| Path::new(parent.as_str()).starts_with(folder.as_str()))
            } else {
                false
            };
            Ok(Value::Bool(in_folder))
        }
        _ => Err(unknown("file", name)),
    }
}

fn has_link(scope: &Scope<'_>, from: &VaultPath, other: &Value) -> ResultValue {
    let to = file_path(scope, other, Some(from))?;
    Ok(Value::Bool(to.is_some_and(|to| {
        scope.record(from).is_some_and(|record| record.links.iter().any(|link| link.path.as_ref() == Some(&to)))
    })))
}

fn normal_tag(tag: &str) -> String {
    tag.strip_prefix('#').unwrap_or(tag).to_lowercase()
}
