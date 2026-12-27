//! The `FilterQuery` of TaskNotes' HTTP API: a group of conditions over the fields of a task, with an order and groups.
use serde_json::{Map, Value};
use std::cmp::Ordering;

pub const PROPERTIES: &[&str] = &[
    "title",
    "path",
    "status",
    "priority",
    "tags",
    "contexts",
    "projects",
    "blockedBy",
    "blocking",
    "due",
    "scheduled",
    "completedDate",
    "dateCreated",
    "dateModified",
    "archived",
    "hasSubtasks",
    "dependencies.isBlocked",
    "dependencies.isBlocking",
    "timeEstimate",
    "recurrence",
    "status.isCompleted",
];

pub const OPERATORS: &[&str] = &[
    "is",
    "is-not",
    "contains",
    "does-not-contain",
    "is-before",
    "is-after",
    "is-on-or-before",
    "is-on-or-after",
    "is-empty",
    "is-not-empty",
    "is-checked",
    "is-not-checked",
    "is-greater-than",
    "is-less-than",
    "is-greater-than-or-equal",
    "is-less-than-or-equal",
];

/// The key of a task's values that `property` names; `None` when there is no such property. `custom` are the other
/// properties the tasks have (`user:<key>`).
fn key<'a>(property: &'a str, custom: &[String]) -> Option<&'a str> {
    if PROPERTIES.contains(&property) {
        return Some(property);
    }
    let name = property.strip_prefix("user:").or_else(|| property.strip_prefix("user."))?;
    custom.iter().any(|k| k == name).then_some(name)
}

/// The whole query is checked before anything is matched, so a wrong part is told also when no task would reach it.
fn check(node: &Value, custom: &[String]) -> Result<(), String> {
    let text = |k: &str| node.get(k).and_then(Value::as_str).unwrap_or_default();
    match text("type") {
        "group" => {
            if !matches!(text("conjunction"), "and" | "or") {
                return Err("A group needs the conjunction \"and\" or \"or\"".into());
            }
            let children = node.get("children").and_then(Value::as_array).ok_or("A group needs children")?;
            children.iter().try_for_each(|c| check(c, custom))
        }
        "condition" => {
            let property = text("property");
            key(property, custom).ok_or_else(|| format!("Unknown property \"{property}\""))?;
            let operator = text("operator");
            if !OPERATORS.contains(&operator) {
                return Err(format!("Unknown operator \"{operator}\""));
            }
            let needs = !matches!(operator, "is-empty" | "is-not-empty" | "is-checked" | "is-not-checked");
            if needs && node.get("value").is_none_or(Value::is_null) {
                return Err(format!("The condition on \"{property}\" needs a value"));
            }
            Ok(())
        }
        other => Err(format!("Unknown node \"{other}\"")),
    }
}

fn texts(v: Option<&Value>) -> Vec<String> {
    match v {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) => a.iter().flat_map(|v| texts(Some(v))).collect(),
        Some(Value::String(s)) if s.is_empty() => vec![],
        Some(Value::String(s)) => vec![s.to_lowercase()],
        Some(Value::Object(o)) => texts(o.get("uid")),
        Some(other) => vec![other.to_string()],
    }
}

fn compare(a: &str, b: &str) -> Ordering {
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(a), Ok(b)) => a.total_cmp(&b),
        _ => a.cmp(b),
    }
}

/// A date compared with a day ignores the time of day.
fn dates(a: &str, b: &str) -> Ordering {
    compare(a.get(..b.len()).unwrap_or(a), b)
}

fn holds(node: &Value, task: &Map<String, Value>, custom: &[String]) -> bool {
    let text = |k: &str| node.get(k).and_then(Value::as_str).unwrap_or_default();
    if text("type") == "group" {
        let mut children = node.get("children").and_then(Value::as_array).into_iter().flatten().peekable();
        if children.peek().is_none() {
            return true;
        }
        return if text("conjunction") == "or" {
            children.any(|c| holds(c, task, custom))
        } else {
            children.all(|c| holds(c, task, custom))
        };
    }
    let Some(field) = key(text("property"), custom).and_then(|k| Some((k, task.get(k)))) else { return false };
    let have = texts(field.1);
    let want = texts(node.get("value"));
    let checked = field.1.and_then(Value::as_bool).unwrap_or(false);
    let ordered = |test: fn(Ordering) -> bool| have.iter().any(|a| want.first().is_some_and(|b| test(dates(a, b))));
    let same = || have.iter().any(|a| want.contains(a));
    let part = || have.iter().any(|a| want.iter().any(|b| a.contains(b.as_str())));
    match text("operator") {
        "is" => same(),
        "is-not" => !same(),
        "contains" => part(),
        "does-not-contain" => !part(),
        "is-before" => ordered(Ordering::is_lt),
        "is-after" => ordered(Ordering::is_gt),
        "is-on-or-before" => ordered(Ordering::is_le),
        "is-on-or-after" => ordered(Ordering::is_ge),
        "is-empty" => have.is_empty(),
        "is-not-empty" => !have.is_empty(),
        "is-checked" => checked,
        "is-not-checked" => !checked,
        "is-greater-than" => ordered(Ordering::is_gt),
        "is-less-than" => ordered(Ordering::is_lt),
        "is-greater-than-or-equal" => ordered(Ordering::is_ge),
        _ => ordered(Ordering::is_le),
    }
}

/// The groups of a result: a name and the positions in `tasks`, in the order asked for.
pub type Groups = Vec<(String, Vec<usize>)>;

/// The tasks that `query` takes, sorted by `sortKey`, in the groups of `groupKey` (one group named "all" without it;
/// with `subgroupKey` the name is `group / subgroup`).
pub fn run(query: &Value, tasks: &[Map<String, Value>]) -> Result<Groups, String> {
    let mut custom: Vec<String> = tasks.iter().flat_map(|t| t.keys().cloned()).collect();
    custom.sort();
    custom.dedup();
    check(query, &custom)?;
    let option = |k: &str| query.get(k).and_then(Value::as_str).filter(|s| !s.is_empty() && *s != "none");
    let field = |k: &str| match option(k) {
        Some(name) => key(name, &custom).map(Some).ok_or_else(|| format!("Unknown {k} \"{name}\"")),
        None => Ok(None),
    };
    let (sort, group, sub) = (field("sortKey")?, field("groupKey")?, field("subgroupKey")?);
    let mut found: Vec<(usize, &Map<String, Value>)> =
        tasks.iter().enumerate().filter(|(_, t)| holds(query, t, &custom)).collect();
    if let Some(sort) = sort {
        let descending = option("sortDirection") == Some("desc");
        found.sort_by(|(_, a), (_, b)| {
            let (a, b) = (texts(a.get(sort)), texts(b.get(sort)));
            // A task without the value comes last in both directions.
            match (a.first(), b.first()) {
                (Some(a), Some(b)) if descending => compare(b, a),
                (Some(a), Some(b)) => compare(a, b),
                (a, b) => b.is_some().cmp(&a.is_some()),
            }
        });
    }
    let mut groups: Groups = vec![];
    for (i, task) in found {
        let name =
            |key: Option<&str>| key.map(|k| texts(task.get(k)).first().cloned().unwrap_or_else(|| "none".into()));
        let label = match (name(group), name(sub)) {
            (Some(a), Some(b)) => format!("{a} / {b}"),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => "all".into(),
        };
        match groups.iter_mut().find(|(l, _)| *l == label) {
            Some((_, items)) => items.push(i),
            None => groups.push((label, vec![i])),
        }
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tasks() -> Vec<Map<String, Value>> {
        [
            json!({"title":"A","status":"open","due":"2025-03-05T10:00","contexts":["@office"],"mood":"good","archived":false}),
            json!({"title":"B","status":"done","due":"2025-03-01","archived":true}),
            json!({"title":"C","status":"open","archived":false}),
        ]
        .into_iter()
        .filter_map(|v| v.as_object().cloned())
        .collect()
    }
    fn titles(query: Value) -> Result<Vec<(String, Vec<usize>)>, String> {
        run(&query, &tasks())
    }
    fn group(children: Value) -> Value {
        json!({"type":"group","conjunction":"and","children":children,"sortKey":"due"})
    }
    fn when(property: &str, operator: &str, value: Value) -> Value {
        json!({"type":"condition","property":property,"operator":operator,"value":value})
    }

    #[test]
    fn conditions_order_and_groups() {
        let all = |q| titles(q).unwrap().into_iter().flat_map(|(_, i)| i).collect::<Vec<_>>();
        assert_eq!(all(group(json!([]))), [1, 0, 2]);
        assert_eq!(all(group(json!([when("archived", "is-not-checked", Value::Null)]))), [0, 2]);
        assert_eq!(all(group(json!([when("due", "is-on-or-before", json!("2025-03-05"))]))), [1, 0]);
        assert_eq!(all(group(json!([when("contexts", "contains", json!("office"))]))), [0]);
        assert_eq!(all(group(json!([when("user:mood", "is", json!("Good"))]))), [0]);
        assert_eq!(all(group(json!([when("due", "is-empty", Value::Null)]))), [2]);
        let mut grouped = group(json!([]));
        grouped["groupKey"] = "status".into();
        assert_eq!(titles(grouped).unwrap(), [("done".into(), vec![1]), ("open".into(), vec![0, 2])]);
    }

    #[test]
    fn a_wrong_query_is_told_even_when_nothing_would_reach_it() {
        for bad in [
            group(json!([when("mood", "is", json!("x"))])),
            group(json!([when("title", "like", json!("x"))])),
            group(json!([when("title", "is", Value::Null)])),
            json!({"type":"group","conjunction":"xor","children":[]}),
        ] {
            assert!(run(&bad, &[]).is_err(), "{bad}");
        }
    }
}
