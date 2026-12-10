use std::collections::BTreeMap;

use olivin_vault::Moment;

use crate::expr::{DateValue, Duration, Expr, Scope, Value};

#[derive(Clone)]
pub(super) enum Calculation {
    BuiltIn(BuiltIn),
    Custom(Expr),
    Error(String),
}

impl Calculation {
    pub(super) fn evaluate(&self, values: Vec<&Value>, scope: &Scope<'_>) -> Value {
        match self {
            Self::BuiltIn(builtin) => builtin.evaluate(values),
            Self::Custom(expr) => {
                let variables = BTreeMap::from([("values".into(), Value::list(values.into_iter().cloned()))]);
                expr.eval(&Scope { variables: Some(&variables), ..*scope })
            }
            Self::Error(message) => Value::Error(message.clone()),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum BuiltIn {
    Average,
    Min,
    Max,
    Sum,
    Range,
    Median,
    Stddev,
    Earliest,
    Latest,
    Checked,
    Unchecked,
    Empty,
    Filled,
    Unique,
}

impl BuiltIn {
    pub(super) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "Average" => Self::Average,
            "Min" => Self::Min,
            "Max" => Self::Max,
            "Sum" => Self::Sum,
            "Range" => Self::Range,
            "Median" => Self::Median,
            "Stddev" => Self::Stddev,
            "Earliest" => Self::Earliest,
            "Latest" => Self::Latest,
            "Checked" => Self::Checked,
            "Unchecked" => Self::Unchecked,
            "Empty" => Self::Empty,
            "Filled" => Self::Filled,
            "Unique" => Self::Unique,
            _ => return None,
        })
    }

    fn evaluate(self, mut values: Vec<&Value>) -> Value {
        let count = |predicate: fn(&Value) -> bool| {
            Value::Number(values.iter().filter(|value| predicate(value)).count() as f64)
        };
        match self {
            Self::Checked => count(|value| matches!(value, Value::Bool(true))),
            Self::Unchecked => count(|value| matches!(value, Value::Bool(false))),
            Self::Empty => count(|value| matches!(value, Value::Null)),
            Self::Filled => count(|value| !matches!(value, Value::Null)),
            Self::Unique => {
                values.sort_unstable_by(|a, b| a.compare(b));
                values.dedup();
                Value::Number(values.len() as f64)
            }
            Self::Earliest | Self::Latest => date_summary(self, &values),
            Self::Range if !values.iter().any(|value| matches!(value, Value::Number(_))) => date_summary(self, &values),
            _ => number_summary(self, &values),
        }
    }
}

fn date_summary(builtin: BuiltIn, values: &[&Value]) -> Value {
    let dates = values.iter().copied().filter(|value| matches!(value, Value::Date(_)));
    let earliest = || dates.clone().min_by(|a, b| a.compare(b)).cloned().unwrap_or(Value::Null);
    let latest = || dates.clone().max_by(|a, b| a.compare(b)).cloned().unwrap_or(Value::Null);
    match builtin {
        BuiltIn::Earliest => earliest(),
        BuiltIn::Latest => latest(),
        _ => match (earliest(), latest()) {
            (Value::Date(first), Value::Date(last)) => {
                let milliseconds = (milliseconds(last) - milliseconds(first)) as f64;
                Value::Duration(Duration { months: 0.0, milliseconds })
            }
            _ => Value::Null,
        },
    }
}

fn milliseconds(value: DateValue) -> i128 {
    let Moment { date, hour, minute, second } = value.moment;
    i128::from(date.days()) * 86_400_000
        + i128::from(hour) * 3_600_000
        + i128::from(minute) * 60_000
        + i128::from(second) * 1000
        + i128::from(value.millisecond)
}

fn number_summary(builtin: BuiltIn, values: &[&Value]) -> Value {
    let numbers = values.iter().filter_map(|value| match value {
        Value::Number(number) => Some(*number),
        _ => None,
    });
    let n = numbers.clone().count();
    if n == 0 && !matches!(builtin, BuiltIn::Sum) {
        return Value::Null;
    }
    let sum = || numbers.clone().sum::<f64>();
    let min = || numbers.clone().reduce(f64::min).unwrap_or_default();
    let max = || numbers.clone().reduce(f64::max).unwrap_or_default();
    let result = match builtin {
        BuiltIn::Average => sum() / n as f64,
        BuiltIn::Min => min(),
        BuiltIn::Max => max(),
        BuiltIn::Sum => sum(),
        BuiltIn::Range => max() - min(),
        BuiltIn::Median => {
            let mut numbers = numbers.collect::<Vec<_>>();
            let (lower, mid, _) = numbers.select_nth_unstable_by(n / 2, f64::total_cmp);
            if n.is_multiple_of(2) {
                lower.iter().copied().max_by(f64::total_cmp).map_or(*mid, |low| low.midpoint(*mid))
            } else {
                *mid
            }
        }
        BuiltIn::Stddev => {
            let mean = sum() / n as f64;
            (numbers.map(|number| (number - mean).powi(2)).sum::<f64>() / n as f64).sqrt()
        }
        _ => return Value::Null,
    };
    Value::Number(result)
}
