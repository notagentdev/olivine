mod files;
mod lists;
mod text;

use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use olivin_vault::format;

use super::eval::{Eval, ResultValue};
use super::{DateValue, Duration, Expr, Value};

/// Check the name and the number of arguments before any of them is read, so
/// that a call which cannot work costs nothing.
pub(super) fn check(name: &str, count: usize) -> Result<(), String> {
    arity(
        name,
        count,
        match name {
            "if" => (2, 3),
            "link" => (1, 2),
            "now" | "today" | "random" => (0, 0),
            "max" | "min" => (1, usize::MAX),
            "escapeHTML" | "date" | "duration" | "file" | "html" | "image" | "icon" | "list" | "number" => (1, 1),
            _ => return Err(format!("unknown function: {name}")),
        },
    )
}

/// `if` reads its branches only as far as it needs them, so its arguments are
/// evaluated by the plain recursive path.
pub(super) fn lazy(name: &str) -> bool {
    name == "if"
}

pub(super) fn call(eval: &mut Eval<'_>, name: &str, args: &[Expr]) -> ResultValue {
    check(name, args.len())?;
    if name == "if" {
        let mut args = args.iter();
        let condition = eval.value(next(&mut args)?)?;
        let yes = next(&mut args)?;
        return if condition.truthy() {
            eval.value(yes)
        } else {
            args.next().map_or(Ok(Value::Null), |arg| eval.value(arg))
        };
    }
    let args = eager(eval, args)?;
    call_values(eval, name, args)
}

/// Apply a call whose arguments are already values.
pub(super) fn call_values(eval: &Eval<'_>, name: &str, args: Vec<Value>) -> ResultValue {
    let mut args = args.into_iter();
    let scope = eval.scope;
    match name {
        "escapeHTML" => {
            let mut out = String::new();
            for c in as_text(&next(&mut args)?)?.chars() {
                let mut buf = [0; 4];
                super::regex::push(
                    &mut out,
                    match c {
                        '&' => "&amp;",
                        '<' => "&lt;",
                        '>' => "&gt;",
                        '"' => "&quot;",
                        '\'' => "&#39;",
                        c => c.encode_utf8(&mut buf),
                    },
                )?;
            }
            Ok(Value::Text(out))
        }
        "date" => DateValue::parse(as_text(&next(&mut args)?)?).map(Value::Date).ok_or_else(|| "invalid date".into()),
        "duration" => {
            Duration::parse(as_text(&next(&mut args)?)?).map(Value::Duration).ok_or_else(|| "invalid duration".into())
        }
        "file" => Ok(files::file_path(scope, &next(&mut args)?, scope.origin())?.map_or(Value::Null, Value::File)),
        "html" => Ok(Value::Html(as_text(&next(&mut args)?)?.into())),
        "image" => Ok(Value::Image(files::image_path(&next(&mut args)?)?)),
        "icon" => Ok(Value::Icon(as_text(&next(&mut args)?)?.into())),
        "link" => {
            let mut link = match next(&mut args)? {
                Value::File(path) => super::properties::file_link(path, None),
                Value::Text(text) => scope.link(&text, scope.origin()),
                other @ (Value::Link(_) | Value::Url(_)) => other,
                _ => return Err("link expects text, a file, or a link".into()),
            };
            if let Some(display) = args.next() {
                match &mut link {
                    Value::Link(link) => link.display = Some(Arc::new(display)),
                    Value::Url(url) => url.display = Some(Arc::new(display)),
                    _ => {}
                }
            }
            Ok(link)
        }
        "list" => Ok(match next(&mut args)? {
            list @ Value::List(_) => list,
            value => Value::list([value]),
        }),
        "max" | "min" => {
            let mut best = as_number(&next(&mut args)?)?;
            for value in args {
                let value = as_number(&value)?;
                best = if name == "max" { best.max(value) } else { best.min(value) };
            }
            finite(best)
        }
        "now" => Ok(Value::Date(DateValue::from_moment(scope.now))),
        "today" => Ok(Value::Date(DateValue::midnight(scope.now.date))),
        "number" => number(next(&mut args)?),
        "random" => Ok(Value::Number((RandomState::new().hash_one(0u8) >> 11) as f64 / (1u64 << 53) as f64)),
        _ => Err(format!("unknown function: {name}")),
    }
}

pub(super) fn method(eval: &mut Eval<'_>, receiver: Value, name: &str, args: &[Expr]) -> ResultValue {
    match name {
        "isTruthy" => {
            arity(name, args.len(), (0, 0))?;
            return Ok(Value::Bool(receiver.truthy()));
        }
        "isType" => {
            arity(name, args.len(), (1, 1))?;
            let expected = eval.value(next(&mut args.iter())?)?;
            return Ok(Value::Bool(receiver.type_name() == as_text(&expected)?));
        }
        "toString" => {
            arity(name, args.len(), (0, 0))?;
            return Ok(Value::Text(if matches!(receiver, Value::Null) { "null".into() } else { receiver.display() }));
        }
        _ => {}
    }
    if let Value::List(items) = &receiver {
        return lists::method(eval, items, name, args);
    }
    let args = eager(eval, args)?;
    match receiver {
        Value::Text(text) => text::method(&text, name, &args),
        Value::Url(url) => text::method(&url.address, name, &args),
        Value::Date(date) => date_method(date, eval.scope.now, name, &args),
        Value::Number(number) => number_method(number, name, &args),
        Value::Link(link) => files::link_method(eval.scope, link, name, &args),
        Value::File(path) => files::file_method(eval.scope, path, name, &args),
        Value::Object(items) => {
            arity(name, args.len(), (0, 0))?;
            match name {
                "isEmpty" => Ok(Value::Bool(items.is_empty())),
                "keys" => Ok(Value::list(items.iter().map(|(key, _)| Value::Text(key.clone())))),
                "values" => Ok(Value::list(items.iter().map(|(_, value)| value.clone()))),
                _ => Err(unknown("object", name)),
            }
        }
        Value::Regex(regex) if name == "matches" => {
            arity(name, args.len(), (1, 1))?;
            Ok(Value::Bool(regex.matches(as_text(next(&mut args.iter())?)?)?))
        }
        Value::Null if name == "isEmpty" => {
            arity(name, args.len(), (0, 0))?;
            Ok(Value::Bool(true))
        }
        _ => Err(unknown(receiver.type_name(), name)),
    }
}

fn date_method(date: DateValue, now: olivin_vault::Moment, name: &str, args: &[Value]) -> ResultValue {
    arity(name, args.len(), if name == "format" { (1, 1) } else { (0, 0) })?;
    match name {
        "date" => Ok(Value::Date(DateValue::midnight(date.moment.date))),
        "format" => Ok(Value::Text(format(&date.moment, as_text(next(&mut args.iter())?)?))),
        "time" => Ok(Value::Text(format(&date.moment, "HH:mm:ss"))),
        "relative" => Ok(Value::Text(date.relative(now))),
        "isEmpty" => Ok(Value::Bool(false)),
        _ => Err(unknown("date", name)),
    }
}

fn number(value: Value) -> ResultValue {
    let value = match value {
        Value::Number(number) => Some(number),
        Value::Date(date) => Some(date.milliseconds() as f64),
        Value::Bool(value) => Some(f64::from(u8::from(value))),
        Value::Text(value) => {
            let value = value.trim();
            [("0x", 16), ("0X", 16), ("0b", 2), ("0B", 2), ("0o", 8), ("0O", 8)]
                .into_iter()
                .find_map(|(prefix, radix)| {
                    value.strip_prefix(prefix).and_then(|digits| u64::from_str_radix(digits, radix).ok())
                })
                .map(|number| number as f64)
                .or_else(|| value.parse().ok())
        }
        _ => None,
    };
    finite(value.ok_or_else(|| "cannot convert to a number".to_owned())?)
}

fn number_method(number: f64, name: &str, args: &[Value]) -> ResultValue {
    arity(
        name,
        args.len(),
        match name {
            "round" => (0, 1),
            "toFixed" => (1, 1),
            _ => (0, 0),
        },
    )?;
    match name {
        "abs" => finite(number.abs()),
        "ceil" => finite(number.ceil()),
        "floor" => finite(number.floor()),
        "isEmpty" => Ok(Value::Bool(false)),
        "round" => {
            let precision = args.first().map_or(Ok(0.0), as_number)?.trunc();
            if !(-100.0..=100.0).contains(&precision) {
                return Err("round precision out of range".into());
            }
            let scale = 10f64.powi(precision as i32);
            let scaled = number * scale;
            let lower = scaled.floor();
            let rounded = if scaled - lower >= 0.5 { lower + 1.0 } else { lower };
            finite(if scaled.is_finite() { rounded / scale } else { number })
        }
        "toFixed" => {
            let precision = as_number(next(&mut args.iter())?)?.trunc();
            if !(0.0..=100.0).contains(&precision) {
                return Err("toFixed precision out of range".into());
            }
            let precision = precision as usize;
            if number.abs() >= 1e21 {
                return Ok(Value::Text(format!("{number:e}").replace("e", "e+")));
            }
            // Rust's formatter uses half-even; JS chooses the greater magnitude at an exact tie.
            let abs = number.abs();
            let scaled_by_two = abs * 2f64.powi(precision as i32);
            let sign = if number < 0.0 { "-" } else { "" };
            let mut out = format!("{sign}{abs:.precision$}");
            // Multiplication by 5^precision preserves the parity of the tie's lower integer.
            if scaled_by_two.fract() == 0.5
                && (scaled_by_two * 2.0) % 4.0 == 1.0
                && let Some(last) = out.pop()
                && let Some(next) = char::from_u32(u32::from(last) + 1)
            {
                out.push(next);
            }
            Ok(Value::Text(out))
        }
        _ => Err(unknown("number", name)),
    }
}

fn eager(eval: &mut Eval<'_>, args: &[Expr]) -> Result<Vec<Value>, String> {
    args.iter().map(|arg| eval.value(arg)).collect()
}

fn next<T>(args: &mut impl Iterator<Item = T>) -> Result<T, String> {
    args.next().ok_or_else(|| "missing argument".into())
}

fn as_text(value: &Value) -> Result<&str, String> {
    match value {
        Value::Text(value) => Ok(value),
        Value::Url(url) => Ok(&url.address),
        _ => Err(format!("expected text, got {}", value.type_name())),
    }
}

fn as_number(value: &Value) -> Result<f64, String> {
    match value {
        Value::Number(value) if value.is_finite() => Ok(*value),
        _ => Err(format!("expected a finite number, got {}", value.type_name())),
    }
}

pub(super) fn finite(number: f64) -> ResultValue {
    if number.is_finite() { Ok(Value::Number(number)) } else { Err("number is not finite".into()) }
}

fn arity(name: &str, count: usize, (min, max): (usize, usize)) -> Result<(), String> {
    if (min..=max).contains(&count) { Ok(()) } else { Err(format!("wrong number of arguments for {name}")) }
}

fn unknown(kind: &str, name: &str) -> String {
    format!("unknown {kind} method: {name}")
}

fn slice_range(len: usize, args: &[Value]) -> Result<std::ops::Range<usize>, String> {
    let bound = |value: &Value| {
        let value = as_number(value)?.trunc();
        let value = if value < 0.0 { len as f64 + value } else { value };
        Ok::<usize, String>(value.clamp(0.0, len as f64) as usize)
    };
    let start = bound(next(&mut args.iter())?)?;
    let end = args.get(1).map_or(Ok(len), bound)?.max(start);
    Ok(start..end)
}
