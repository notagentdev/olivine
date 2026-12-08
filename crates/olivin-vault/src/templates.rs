//! Template variables: `{{title}}`, `{{date}}`, `{{time}}`, `{{date:FORMAT}}`, `{{time:FORMAT}}`.

use crate::config::Templates;
use crate::dates::{Moment, format};

/// Fills the variables of `template`; everything else stays byte for byte.
pub fn fill(template: &str, title: &str, now: &Moment, templates: &Templates) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let value = after.split_once("}}").and_then(|(inner, tail)| {
            let (name, pattern) = match inner.split_once(':') {
                Some((name, pattern)) => (name, Some(pattern.trim()).filter(|pattern| !pattern.is_empty())),
                None => (inner, None),
            };
            let value = match name.trim().to_ascii_lowercase().as_str() {
                "title" if pattern.is_none() && !inner.contains(':') => title.to_string(),
                "date" => format(now, pattern.unwrap_or(&templates.date_format)),
                "time" => format(now, pattern.unwrap_or(&templates.time_format)),
                _ => return None,
            };
            Some((value, tail))
        });
        match value {
            Some((value, tail)) => {
                out.push_str(&value);
                rest = tail;
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}
