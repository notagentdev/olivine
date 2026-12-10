use super::super::eval::{Eval, ResultValue};
use super::super::regex::push;
use super::super::value::{MAX_BYTES, MAX_ITEMS};
use super::{Expr, Value, arity, as_text, eager, finite, next, slice_range, unknown};

pub(super) fn method(eval: &mut Eval<'_>, items: &[Value], name: &str, args: &[Expr]) -> ResultValue {
    arity(
        name,
        args.len(),
        match name {
            "contains" | "filter" | "join" | "map" => (1, 1),
            "containsAll" | "containsAny" => (1, usize::MAX),
            "reduce" => (2, 2),
            "slice" => (1, 2),
            "flat" | "isEmpty" | "reverse" | "sort" | "unique" | "mean" => (0, 0),
            _ => return Err(unknown("list", name)),
        },
    )?;
    if matches!(name, "filter" | "map" | "reduce") {
        return transform(eval, items, name, args);
    }
    let args = eager(eval, args)?;
    match name {
        "contains" => Ok(Value::Bool(items.contains(next(&mut args.iter())?))),
        "containsAll" | "containsAny" => {
            let mut sorted: Vec<_> = items.iter().collect();
            sorted.sort_unstable_by(|a, b| a.compare(b));
            let mut found = args.iter().map(|value| sorted.binary_search_by(|item| item.compare(value)).is_ok());
            Ok(Value::Bool(if name == "containsAll" { found.all(|found| found) } else { found.any(|found| found) }))
        }
        "flat" => Ok(Value::list(
            items
                .iter()
                .flat_map(|item| match item {
                    Value::List(items) => items.iter(),
                    item => std::slice::from_ref(item).iter(),
                })
                .cloned(),
        )),
        "isEmpty" => Ok(Value::Bool(items.is_empty())),
        "join" => {
            let separator = as_text(next(&mut args.iter())?)?;
            let mut out = String::new();
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    push(&mut out, separator)?;
                }
                push(&mut out, &item.display())?;
            }
            Ok(Value::Text(out))
        }
        "reverse" => Ok(Value::list(items.iter().rev().cloned())),
        "slice" => Ok(Value::list(items.get(slice_range(items.len(), &args)?).unwrap_or_default().iter().cloned())),
        "sort" => {
            let mut items = items.to_vec();
            items.sort_by(Value::compare);
            Ok(Value::List(items.into()))
        }
        "unique" => {
            let mut indexed: Vec<_> = items.iter().enumerate().collect();
            indexed.sort_by(|(_, a), (_, b)| a.compare(b));
            indexed.dedup_by(|(_, a), (_, b)| a == b);
            indexed.sort_unstable_by_key(|(index, _)| *index);
            Ok(Value::list(indexed.into_iter().map(|(_, item)| item.clone())))
        }
        "mean" => {
            let (mut sum, mut count) = (0.0, 0.0);
            for item in items {
                if let Value::Number(number) = item {
                    sum += number;
                    count += 1.0;
                }
            }
            if count == 0.0 { Ok(Value::Null) } else { finite(sum / count) }
        }
        _ => Err(unknown("list", name)),
    }
}

fn transform(eval: &mut Eval<'_>, items: &[Value], name: &str, args: &[Expr]) -> ResultValue {
    let mut args = args.iter();
    let expression = next(&mut args)?;
    if name == "reduce" {
        let mut acc = eval.value(next(&mut args)?)?;
        for (index, item) in items.iter().enumerate() {
            acc = eval.iterate(expression, item, index, Some(acc))?;
        }
        return Ok(acc);
    }
    let mut output = Vec::new();
    let (mut items_left, mut bytes_left) = (MAX_ITEMS - 1, MAX_BYTES);
    for (index, item) in items.iter().enumerate() {
        let value = eval.iterate(expression, item, index, None)?;
        if name == "map" {
            value.check(&mut items_left, &mut bytes_left, 1)?;
            output.push(value);
        } else if value.truthy() {
            output.push(item.clone());
        }
    }
    Ok(Value::List(output.into()))
}
