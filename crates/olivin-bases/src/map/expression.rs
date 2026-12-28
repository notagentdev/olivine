//! The expressions and the filters of the MapLibre style specification.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::{Color, Geometry};

/// What an expression can ask about.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub zoom: f64,
    pub geometry: Geometry,
    pub properties: &'a Map<String, Value>,
    pub id: Option<u64>,
    /// The density of a heatmap at the pixel that is coloured.
    pub density: f64,
}

/// Every operator this evaluator knows.
const OPERATORS: &[&str] = &[
    "!",
    "!=",
    "%",
    "*",
    "+",
    "-",
    "/",
    "<",
    "<=",
    "==",
    ">",
    ">=",
    "^",
    "abs",
    "acos",
    "all",
    "any",
    "array",
    "asin",
    "at",
    "atan",
    "boolean",
    "case",
    "ceil",
    "coalesce",
    "collator",
    "concat",
    "cos",
    "distance",
    "downcase",
    "e",
    "feature-state",
    "floor",
    "format",
    "geometry-type",
    "get",
    "has",
    "heatmap-density",
    "id",
    "image",
    "in",
    "index-of",
    "interpolate",
    "interpolate-hcl",
    "interpolate-lab",
    "is-supported-script",
    "length",
    "let",
    "line-progress",
    "literal",
    "ln",
    "ln2",
    "log10",
    "log2",
    "match",
    "max",
    "min",
    "number",
    "number-format",
    "object",
    "pi",
    "properties",
    "resolved-locale",
    "rgb",
    "rgba",
    "round",
    "sin",
    "slice",
    "sqrt",
    "step",
    "string",
    "tan",
    "to-boolean",
    "to-color",
    "to-number",
    "to-rgba",
    "to-string",
    "typeof",
    "upcase",
    "var",
    "within",
    "zoom",
    "none",
    "!in",
    "!has",
];

/// The operators of `value` this evaluator does not know.
pub fn unknown_operators(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Array(items) => {
            // A list of texts, such as the fonts of a layer, is data and no expression.
            let Some(Value::String(name)) = items.first() else {
                return items.iter().for_each(|item| unknown_operators(item, out));
            };
            if name == "literal" {
                return;
            }
            if !OPERATORS.contains(&name.as_str()) {
                if items.iter().any(|item| !item.is_string()) {
                    out.insert(name.clone());
                }
                return;
            }
            let labels = name == "match";
            for (index, item) in items.iter().enumerate().skip(1) {
                // The labels of `match` are data.
                if !(labels && index >= 2 && index % 2 == 0 && index + 1 < items.len()) {
                    unknown_operators(item, out);
                }
            }
        }
        Value::Object(entries) => entries.values().for_each(|value| unknown_operators(value, out)),
        _ => {}
    }
}

pub fn evaluate(value: &Value, context: &Context) -> Value {
    Evaluation { context, variables: Vec::new() }.value(value)
}

/// True when the feature passes the filter, in the old form or as an expression.
pub fn filter_matches(filter: &Value, context: &Context) -> bool {
    if is_expression_filter(filter) { truthy(&evaluate(filter, context)) } else { legacy(filter, context) }
}

/// The rule of MapLibre that tells the two forms of a filter apart.
fn is_expression_filter(filter: &Value) -> bool {
    let Value::Array(items) = filter else { return filter.is_boolean() };
    let Some(name) = items.first().and_then(Value::as_str) else { return false };
    let second = items.get(1);
    match name {
        "has" => second.is_some_and(|key| key != "$id" && key != "$type"),
        "in" => {
            items.len() >= 3 && (!second.is_some_and(Value::is_string) || items.get(2).is_some_and(Value::is_array))
        }
        "!in" | "!has" | "none" => false,
        "==" | "!=" | ">" | ">=" | "<" | "<=" => {
            items.len() != 3 || second.is_some_and(Value::is_array) || items.get(2).is_some_and(Value::is_array)
        }
        "any" | "all" => items.iter().skip(1).all(|item| item.is_boolean() || is_expression_filter(item)),
        _ => true,
    }
}

fn geometry_name(geometry: Geometry) -> &'static str {
    match geometry {
        Geometry::Point => "Point",
        Geometry::Line => "LineString",
        Geometry::Polygon => "Polygon",
        Geometry::Unknown => "Unknown",
    }
}

fn legacy(filter: &Value, context: &Context) -> bool {
    let Value::Array(items) = filter else { return truthy(filter) };
    let name = items.first().and_then(Value::as_str).unwrap_or_default();
    let key = items.get(1).and_then(Value::as_str).unwrap_or_default();
    let found = match key {
        "$type" => Some(Value::from(geometry_name(context.geometry))),
        "$id" => context.id.map(Value::from),
        key => context.properties.get(key).cloned(),
    };
    let rest = || items.iter().skip(1);
    let wanted = items.get(2).unwrap_or(&Value::Null);
    let order = || found.as_ref().and_then(|found| compare(found, wanted));
    match name {
        "all" => rest().all(|item| legacy(item, context)),
        "any" => rest().any(|item| legacy(item, context)),
        "none" => !rest().any(|item| legacy(item, context)),
        "has" => found.is_some(),
        "!has" => found.is_none(),
        "==" => found.as_ref().is_some_and(|found| equal(found, wanted)),
        "!=" => !found.as_ref().is_some_and(|found| equal(found, wanted)),
        ">" => order().is_some_and(std::cmp::Ordering::is_gt),
        ">=" => order().is_some_and(std::cmp::Ordering::is_ge),
        "<" => order().is_some_and(std::cmp::Ordering::is_lt),
        "<=" => order().is_some_and(std::cmp::Ordering::is_le),
        "in" => found.is_some_and(|found| items.iter().skip(2).any(|item| equal(&found, item))),
        "!in" => !found.is_some_and(|found| items.iter().skip(2).any(|item| equal(&found, item))),
        _ => true,
    }
}

fn equal(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

fn compare(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
        _ => a.as_f64()?.partial_cmp(&b.as_f64()?),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0. && !number.is_nan()),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

fn number(value: f64) -> Value {
    serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number)
}

fn to_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(value) => value.as_f64().map_or_else(String::new, |value| value.to_string()),
        value => value.to_string(),
    }
}

fn color(value: &Value) -> Option<Color> {
    csscolorparser::parse(value.as_str()?).ok()
}

fn color_text(channels: [f64; 4]) -> Value {
    let [r, g, b, a] = channels;
    Value::from(format!("rgba({},{},{},{a})", r.round(), g.round(), b.round()))
}

fn channels(value: &Value) -> Option<[f64; 4]> {
    let [r, g, b, a] = color(value)?.to_rgba8();
    Some([f64::from(r), f64::from(g), f64::from(b), f64::from(a) / 255.])
}

/// The value between `a` and `b` at `t`: numbers, colours and lists of numbers.
fn mix(a: &Value, b: &Value, t: f64) -> Value {
    let lerp = |a: f64, b: f64| a + (b - a) * t;
    if let (Some(a), Some(b)) = (a.as_f64(), b.as_f64()) {
        return number(lerp(a, b));
    }
    if let (Some(a), Some(b)) = (channels(a), channels(b)) {
        let mut out = a;
        for (out, b) in out.iter_mut().zip(b) {
            *out = lerp(*out, b);
        }
        return color_text(out);
    }
    match (a, b) {
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            Value::Array(a.iter().zip(b).map(|(a, b)| mix(a, b, t)).collect())
        }
        _ => a.clone(),
    }
}

/// How far `input` is from `low` to `high` on the curve of `interpolation`.
fn progress(interpolation: &Value, input: f64, low: f64, high: f64) -> f64 {
    let span = high - low;
    if span <= 0. {
        return 0.;
    }
    let linear = ((input - low) / span).clamp(0., 1.);
    let name = interpolation.get(0).and_then(Value::as_str);
    match name {
        Some("exponential") => {
            let base = interpolation.get(1).and_then(Value::as_f64).unwrap_or(1.);
            if (base - 1.).abs() < 1e-6 { linear } else { (base.powf(linear * span) - 1.) / (base.powf(span) - 1.) }
        }
        Some("cubic-bezier") => {
            let at = |index: usize| interpolation.get(index).and_then(Value::as_f64).unwrap_or(0.);
            let (x1, y1, x2, y2) = (at(1), at(2), at(3), at(4));
            let curve =
                |a: f64, b: f64, t: f64| 3. * (1. - t) * (1. - t) * t * a + 3. * (1. - t) * t * t * b + t * t * t;
            let (mut from, mut to) = (0., 1.);
            for _ in 0..30 {
                let middle = (from + to) / 2.;
                if curve(x1, x2, middle) < linear { from = middle } else { to = middle }
            }
            curve(y1, y2, (from + to) / 2.)
        }
        _ => linear,
    }
}

/// `interpolate` over pairs of a stop and a value, which `output` reads.
fn interpolate(
    interpolation: &Value,
    input: f64,
    stops: &[(f64, Value)],
    mut output: impl FnMut(&Value) -> Value,
) -> Value {
    let after = stops.iter().position(|(stop, _)| *stop > input);
    match after {
        Some(0) => stops.first().map_or(Value::Null, |(_, value)| output(value)),
        None => stops.last().map_or(Value::Null, |(_, value)| output(value)),
        Some(index) => match (stops.get(index - 1), stops.get(index)) {
            (Some((low, a)), Some((high, b))) => {
                let t = progress(interpolation, input, *low, *high);
                mix(&output(a), &output(b), t)
            }
            _ => Value::Null,
        },
    }
}

/// A function of the old form: `{"stops": […], "base": 1.2, "property": "rank"}`.
fn function(entries: &Map<String, Value>, context: &Context) -> Option<Value> {
    let stops = entries.get("stops")?.as_array()?;
    let property = entries.get("property").and_then(Value::as_str);
    let input = match property {
        Some(key) => context.properties.get(key).cloned().unwrap_or(Value::Null),
        None => number(context.zoom),
    };
    let fallback = entries.get("default").cloned().unwrap_or(Value::Null);
    let pairs = || stops.iter().filter_map(|stop| Some((stop.get(0)?, stop.get(1)?)));
    let kind = entries.get("type").and_then(Value::as_str);
    if kind == Some("identity") {
        return Some(input);
    }
    if kind == Some("categorical") || input.is_string() {
        return Some(pairs().find(|(stop, _)| equal(stop, &input)).map_or(fallback, |(_, value)| value.clone()));
    }
    let Some(at) = input.as_f64() else { return Some(fallback) };
    let numbers: Vec<(f64, Value)> =
        pairs().filter_map(|(stop, value)| Some((stop.as_f64()?, value.clone()))).collect();
    let smooth = numbers.first().is_some_and(|(_, value)| value.is_number() || color(value).is_some());
    if kind == Some("interval") || !smooth {
        let found = numbers.iter().take_while(|(stop, _)| *stop <= at).last().or_else(|| numbers.first());
        return Some(found.map_or(fallback, |(_, value)| value.clone()));
    }
    let base = entries.get("base").and_then(Value::as_f64).unwrap_or(1.);
    Some(interpolate(&json!(["exponential", base]), at, &numbers, Value::clone))
}

struct Evaluation<'a, 'b> {
    context: &'a Context<'b>,
    variables: Vec<(String, Value)>,
}

impl Evaluation<'_, '_> {
    fn value(&mut self, value: &Value) -> Value {
        match value {
            Value::Array(items) => match items.first().and_then(Value::as_str) {
                Some(name) if OPERATORS.contains(&name) => self.call(name, items.get(1..).unwrap_or_default()),
                _ => value.clone(),
            },
            Value::Object(entries) => function(entries, self.context).unwrap_or_else(|| value.clone()),
            value => value.clone(),
        }
    }

    fn argument(&mut self, args: &[Value], index: usize) -> Value {
        args.get(index).map_or(Value::Null, |arg| self.value(arg))
    }

    fn numbers(&mut self, args: &[Value]) -> Vec<f64> {
        args.iter().filter_map(|arg| self.value(arg).as_f64()).collect()
    }

    /// The object `get` and `has` look into: the second argument, else the feature.
    fn entry(&mut self, args: &[Value]) -> Option<Value> {
        let key = to_text(&self.argument(args, 0));
        if args.len() > 1 {
            return self.argument(args, 1).get(&key).cloned();
        }
        self.context.properties.get(&key).cloned()
    }

    fn call(&mut self, name: &str, args: &[Value]) -> Value {
        let context = self.context;
        match name {
            "literal" => args.first().cloned().unwrap_or(Value::Null),
            "zoom" => number(context.zoom),
            "heatmap-density" => number(context.density),
            "line-progress" => number(0.),
            "geometry-type" => Value::from(geometry_name(context.geometry)),
            "id" => context.id.map_or(Value::Null, Value::from),
            "properties" => Value::Object(context.properties.clone()),
            "feature-state" | "distance" => Value::Null,
            "within" => Value::Bool(false),
            "collator" => Value::Null,
            "resolved-locale" => Value::from("en"),
            "is-supported-script" => Value::Bool(true),
            "get" => self.entry(args).unwrap_or(Value::Null),
            "has" => Value::Bool(self.entry(args).is_some()),
            "!has" => Value::Bool(self.entry(args).is_none()),
            "!" => Value::Bool(!truthy(&self.argument(args, 0))),
            "all" => Value::Bool(args.iter().all(|arg| truthy(&self.value(arg)))),
            "any" => Value::Bool(args.iter().any(|arg| truthy(&self.value(arg)))),
            "none" => Value::Bool(!args.iter().any(|arg| truthy(&self.value(arg)))),
            "==" | "!=" => {
                let same = equal(&self.argument(args, 0), &self.argument(args, 1));
                Value::Bool(same == (name == "=="))
            }
            "<" | "<=" | ">" | ">=" => {
                let order = compare(&self.argument(args, 0), &self.argument(args, 1));
                Value::Bool(order.is_some_and(|order| match name {
                    "<" => order.is_lt(),
                    "<=" => order.is_le(),
                    ">" => order.is_gt(),
                    _ => order.is_ge(),
                }))
            }
            "in" | "!in" => {
                let needle = self.argument(args, 0);
                let hay = self.argument(args, 1);
                let found = match &hay {
                    Value::Array(items) => items.iter().any(|item| equal(item, &needle)),
                    Value::String(text) => !needle.is_null() && text.contains(&to_text(&needle)),
                    _ => false,
                };
                Value::Bool(found == (name == "in"))
            }
            "index-of" => {
                let needle = self.argument(args, 0);
                let from = self.argument(args, 2).as_u64().unwrap_or(0) as usize;
                let found = match self.argument(args, 1) {
                    Value::Array(items) => {
                        items.iter().enumerate().skip(from).find(|(_, item)| equal(item, &needle)).map(|(at, _)| at)
                    }
                    Value::String(text) => {
                        let needle: Vec<char> = to_text(&needle).chars().collect();
                        let text: Vec<char> = text.chars().collect();
                        (from..=text.len()).find(|at| text.get(*at..).is_some_and(|rest| rest.starts_with(&needle)))
                    }
                    _ => None,
                };
                found.map_or_else(|| Value::from(-1), Value::from)
            }
            "length" => match self.argument(args, 0) {
                Value::Array(items) => Value::from(items.len()),
                value => Value::from(to_text(&value).chars().count()),
            },
            "at" => {
                let index = self.argument(args, 0).as_f64().unwrap_or(-1.);
                let list = self.argument(args, 1);
                let item = (index >= 0.).then(|| list.get(index as usize)).flatten();
                item.cloned().unwrap_or(Value::Null)
            }
            "slice" => {
                let input = self.argument(args, 0);
                let length = match &input {
                    Value::Array(items) => items.len(),
                    value => to_text(value).chars().count(),
                } as i64;
                let place = |value: Option<i64>, or: i64| {
                    let value = value.unwrap_or(or);
                    (if value < 0 { value + length } else { value }).clamp(0, length) as usize
                };
                let start = place(self.argument(args, 1).as_i64(), 0);
                let end = place(self.argument(args, 2).as_i64(), length).max(start);
                match input {
                    Value::Array(items) => Value::Array(items.into_iter().skip(start).take(end - start).collect()),
                    value => Value::from(to_text(&value).chars().skip(start).take(end - start).collect::<String>()),
                }
            }
            "case" => {
                let mut pairs = args.chunks_exact(2);
                for pair in &mut pairs {
                    if let [test, result] = pair
                        && truthy(&self.value(test))
                    {
                        return self.value(result);
                    }
                }
                pairs.remainder().first().map_or(Value::Null, |last| self.value(last))
            }
            "match" => {
                let input = self.argument(args, 0);
                let mut pairs = args.get(1..).unwrap_or_default().chunks_exact(2);
                for pair in &mut pairs {
                    let [label, result] = pair else { continue };
                    let hit = match label {
                        Value::Array(labels) => labels.iter().any(|label| equal(label, &input)),
                        label => equal(label, &input),
                    };
                    if hit {
                        return self.value(result);
                    }
                }
                pairs.remainder().first().map_or(Value::Null, |last| self.value(last))
            }
            "coalesce" => args.iter().map(|arg| self.value(arg)).find(|value| !value.is_null()).unwrap_or(Value::Null),
            "step" => {
                let input = self.argument(args, 0).as_f64().unwrap_or(0.);
                let mut result = args.get(1);
                for pair in args.get(2..).unwrap_or_default().chunks_exact(2) {
                    if let [stop, value] = pair
                        && self.value(stop).as_f64().is_some_and(|stop| input >= stop)
                    {
                        result = Some(value);
                    }
                }
                result.map_or(Value::Null, |result| self.value(result))
            }
            "interpolate" | "interpolate-hcl" | "interpolate-lab" => {
                let curve = args.first().cloned().unwrap_or(Value::Null);
                let input = self.argument(args, 1).as_f64().unwrap_or(0.);
                let stops: Vec<(f64, Value)> = args
                    .get(2..)
                    .unwrap_or_default()
                    .chunks_exact(2)
                    .filter_map(|pair| match pair {
                        [stop, value] => Some((stop.as_f64()?, value.clone())),
                        _ => None,
                    })
                    .collect();
                interpolate(&curve, input, &stops, |value| self.value(value))
            }
            "let" => {
                let outer = self.variables.len();
                for pair in args.chunks_exact(2) {
                    if let [Value::String(name), value] = pair {
                        let value = self.value(value);
                        self.variables.push((name.clone(), value));
                    }
                }
                let result = args.last().map_or(Value::Null, |body| self.value(body));
                self.variables.truncate(outer);
                result
            }
            "var" => {
                let name = args.first().and_then(Value::as_str);
                self.variables
                    .iter()
                    .rev()
                    .find(|(key, _)| Some(key.as_str()) == name)
                    .map_or(Value::Null, |(_, value)| value.clone())
            }
            "concat" => Value::from(args.iter().map(|arg| to_text(&self.value(arg))).collect::<String>()),
            "upcase" => Value::from(to_text(&self.argument(args, 0)).to_uppercase()),
            "downcase" => Value::from(to_text(&self.argument(args, 0)).to_lowercase()),
            "to-string" => Value::from(to_text(&self.argument(args, 0))),
            "to-boolean" => Value::Bool(truthy(&self.argument(args, 0))),
            "to-number" => args
                .iter()
                .find_map(|arg| match self.value(arg) {
                    Value::Null => Some(0.),
                    Value::Bool(value) => Some(f64::from(u8::from(value))),
                    Value::String(text) => text.trim().parse().ok(),
                    value => value.as_f64(),
                })
                .map_or(Value::Null, number),
            "to-color" => args
                .iter()
                .map(|arg| self.value(arg))
                .find_map(|value| channels(&value).map(color_text))
                .unwrap_or(Value::Null),
            "to-rgba" => channels(&self.argument(args, 0))
                .map_or(Value::Null, |channels| Value::Array(channels.into_iter().map(number).collect())),
            "rgb" | "rgba" => {
                let values = self.numbers(args);
                let at = |index: usize, or: f64| values.get(index).copied().unwrap_or(or);
                color_text([at(0, 0.), at(1, 0.), at(2, 0.), at(3, 1.)])
            }
            "typeof" => Value::from(match self.argument(args, 0) {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Array(_) => "array",
                Value::Object(_) => "object",
            }),
            "number" | "string" | "boolean" | "object" => args
                .iter()
                .map(|arg| self.value(arg))
                .find(|value| match name {
                    "number" => value.is_number(),
                    "string" => value.is_string(),
                    "boolean" => value.is_boolean(),
                    _ => value.is_object(),
                })
                .unwrap_or(Value::Null),
            "array" => args.last().map_or(Value::Null, |arg| self.value(arg)),
            "format" => Value::from(
                args.iter().filter(|arg| !arg.is_object()).map(|arg| to_text(&self.value(arg))).collect::<String>(),
            ),
            "image" => self.argument(args, 0),
            "number-format" => {
                let value = self.argument(args, 0).as_f64().unwrap_or(0.);
                let options = args.get(1);
                let digits = |key: &str, or: u64| {
                    options.and_then(|options| options.get(key)).and_then(Value::as_u64).unwrap_or(or).min(20) as usize
                };
                let least = digits("min-fraction-digits", 0);
                let most = digits("max-fraction-digits", 3).max(least);
                let mut text = format!("{value:.most$}");
                while most > least && text.contains('.') && text.ends_with('0') {
                    let decimals = text.len() - text.find('.').map_or(0, |at| at + 1);
                    if decimals <= least {
                        break;
                    }
                    text.pop();
                }
                Value::from(text.trim_end_matches('.'))
            }
            "+" => number(self.numbers(args).iter().sum()),
            "*" => number(self.numbers(args).iter().product()),
            "-" => match self.numbers(args).as_slice() {
                [a] => number(-a),
                [a, b] => number(a - b),
                _ => Value::Null,
            },
            "/" | "%" | "^" => match self.numbers(args).as_slice() {
                [a, b] => number(match name {
                    "/" => a / b,
                    "%" => a % b,
                    _ => a.powf(*b),
                }),
                _ => Value::Null,
            },
            "min" => number(self.numbers(args).into_iter().fold(f64::INFINITY, f64::min)),
            "max" => number(self.numbers(args).into_iter().fold(f64::NEG_INFINITY, f64::max)),
            "e" => number(std::f64::consts::E),
            "pi" => number(std::f64::consts::PI),
            "ln2" => number(std::f64::consts::LN_2),
            "abs" | "ceil" | "floor" | "round" | "sqrt" | "ln" | "log10" | "log2" | "sin" | "cos" | "tan" | "asin"
            | "acos" | "atan" => {
                let Some(value) = self.argument(args, 0).as_f64() else { return Value::Null };
                number(match name {
                    "abs" => value.abs(),
                    "ceil" => value.ceil(),
                    "floor" => value.floor(),
                    "round" => value.round(),
                    "sqrt" => value.sqrt(),
                    "ln" => value.ln(),
                    "log10" => value.log10(),
                    "log2" => value.log2(),
                    "sin" => value.sin(),
                    "cos" => value.cos(),
                    "tan" => value.tan(),
                    "asin" => value.asin(),
                    "acos" => value.acos(),
                    _ => value.atan(),
                })
            }
            _ => Value::Null,
        }
    }
}
