use super::super::eval::ResultValue;
use super::super::regex::push;
use super::{Value, arity, as_number, as_text, next, slice_range, unknown};

pub(super) fn method(text: &str, name: &str, args: &[Value]) -> ResultValue {
    arity(
        name,
        args.len(),
        match name {
            "contains" | "endsWith" | "repeat" | "startsWith" => (1, 1),
            "containsAll" | "containsAny" => (1, usize::MAX),
            "replace" => (2, 2),
            "slice" | "split" => (1, 2),
            "isEmpty" | "lower" | "reverse" | "title" | "trim" => (0, 0),
            _ => return Err(unknown("string", name)),
        },
    )?;
    match name {
        "contains" => Ok(Value::Bool(text.contains(as_text(next(&mut args.iter())?)?))),
        "containsAll" | "containsAny" => {
            let needles = args.iter().map(as_text).collect::<Result<Vec<_>, _>>()?;
            let mut found = needles.into_iter().map(|part| text.contains(part));
            Ok(Value::Bool(if name == "containsAll" { found.all(|found| found) } else { found.any(|found| found) }))
        }
        "endsWith" => Ok(Value::Bool(text.ends_with(as_text(next(&mut args.iter())?)?))),
        "isEmpty" => Ok(Value::Bool(text.is_empty())),
        "lower" => Ok(Value::Text(text.to_lowercase())),
        "replace" => {
            let mut args = args.iter();
            let pattern = next(&mut args)?;
            let replacement = as_text(next(&mut args)?)?;
            let value = match pattern {
                Value::Regex(pattern) => pattern.replace(text, replacement)?,
                pattern => replace(text, as_text(pattern)?, replacement)?,
            };
            Ok(Value::Text(value))
        }
        "repeat" => {
            let count = as_number(next(&mut args.iter())?)?.trunc();
            if count < 0.0 {
                return Err("repeat count must not be negative".into());
            }
            if text.is_empty() {
                return Ok(Value::Text(String::new()));
            }
            // A count beyond the address space saturates, so the product is the
            // only place that can overflow; a reservation that cannot be met
            // is an ordinary error rather than an aborted process.
            let times = count as usize;
            let size = text.len().checked_mul(times).ok_or_else(|| "text result is too large".to_owned())?;
            let mut out = String::new();
            out.try_reserve_exact(size).map_err(|_| "text result is too large".to_owned())?;
            for _ in 0..times {
                out.push_str(text);
            }
            Ok(Value::Text(out))
        }
        "reverse" => Ok(Value::Text(text.chars().rev().collect())),
        "slice" => {
            let range = slice_range(text.chars().count(), args)?;
            Ok(Value::Text(text.chars().skip(range.start).take(range.len()).collect()))
        }
        "split" => split(text, args),
        "startsWith" => Ok(Value::Bool(text.starts_with(as_text(next(&mut args.iter())?)?))),
        "title" => {
            let mut first = true;
            let mut out = String::new();
            for c in text.chars() {
                if !c.is_alphanumeric() {
                    first = c != '\'' && c != '’';
                    out.push(c);
                } else if first {
                    first = false;
                    out.extend(c.to_uppercase());
                } else {
                    out.push(c);
                }
            }
            Ok(Value::Text(out))
        }
        "trim" => Ok(Value::Text(text.trim().to_owned())),
        _ => Err(unknown("string", name)),
    }
}

fn replace(text: &str, pattern: &str, replacement: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut start = 0;
    for (index, found) in text.match_indices(pattern) {
        push(&mut out, text.get(start..index).unwrap_or_default())?;
        push(&mut out, replacement)?;
        start = index + found.len();
    }
    push(&mut out, text.get(start..).unwrap_or_default())?;
    Ok(out)
}

fn split(text: &str, args: &[Value]) -> ResultValue {
    let mut args = args.iter();
    let separator = next(&mut args)?;
    let limit = args
        .next()
        .map_or(Ok(usize::MAX), |n| Ok::<usize, String>(as_number(n)?.trunc().rem_euclid(4_294_967_296.0) as usize))?;
    let items = match separator {
        Value::Regex(regex) => regex.split(text, limit)?,
        sep => {
            let sep = as_text(sep)?;
            if sep.is_empty() {
                text.chars().take(limit).map(|c| Value::Text(c.to_string())).collect()
            } else {
                text.split(sep).take(limit).map(|part| Value::Text(part.into())).collect()
            }
        }
    };
    Ok(Value::List(items.into()))
}
