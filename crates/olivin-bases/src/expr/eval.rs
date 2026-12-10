use std::collections::BTreeMap;

use olivin_core::VaultPath;
use olivin_vault::Moment;

use crate::{FileRecord, Files};

use super::parser::{Kind, MAX_DEPTH, Op};
use super::value::{MAX_BYTES, MAX_ITEMS};
use super::{Duration, Expr, Value, functions};

const EVALUATION_BUDGET: usize = 1_000_000;

pub struct Scope<'a> {
    pub files: &'a dyn Files,
    pub now: Moment,
    pub row: Option<&'a FileRecord>,
    pub this: Option<&'a FileRecord>,
    pub formulas: Option<&'a BTreeMap<String, Expr>>,
    pub variables: Option<&'a BTreeMap<String, Value>>,
}

impl<'a> Scope<'a> {
    pub fn new(files: &'a dyn Files, now: Moment) -> Self {
        Self { files, now, row: None, this: None, formulas: None, variables: None }
    }

    pub(super) fn origin(&self) -> Option<&VaultPath> {
        self.row.or(self.this).map(|file| &file.path)
    }
}

pub(super) type ResultValue = Result<Value, String>;

struct Iteration {
    value: Value,
    index: usize,
    acc: Option<Value>,
}

struct FormulaCache<'a> {
    invalid: &'a BTreeMap<String, String>,
    values: BTreeMap<&'a str, ResultValue>,
}

pub(crate) struct Eval<'a> {
    pub(super) scope: &'a Scope<'a>,
    formulas: Vec<&'a str>,
    iterations: Vec<Iteration>,
    cache: Option<FormulaCache<'a>>,
    depth: usize,
    remaining: usize,
}

impl Expr {
    pub fn eval(&self, scope: &Scope<'_>) -> Value {
        Eval::new(scope).eval(self)
    }
}

impl<'a> Eval<'a> {
    fn new(scope: &'a Scope<'a>) -> Self {
        Self {
            scope,
            formulas: Vec::new(),
            iterations: Vec::new(),
            cache: None,
            depth: 0,
            remaining: EVALUATION_BUDGET,
        }
    }

    pub(crate) fn for_row(scope: &'a Scope<'a>, invalid: &'a BTreeMap<String, String>) -> Self {
        Self { cache: Some(FormulaCache { invalid, values: BTreeMap::new() }), ..Self::new(scope) }
    }

    pub(crate) fn eval(&mut self, expr: &Expr) -> Value {
        self.remaining = EVALUATION_BUDGET;
        self.value(expr).unwrap_or_else(Value::Error)
    }

    pub(crate) fn property(&mut self, (namespace, name): (&str, &str)) -> Value {
        self.remaining = EVALUATION_BUDGET;
        let value = match namespace {
            "formula" => return self.formula(name).unwrap_or_else(Value::Error),
            "file" => self.scope.row.map_or(Value::Null, |row| self.scope.file_field(&row.path, name)),
            _ => self.scope.note_property(self.scope.row, name),
        };
        match value.check(&mut { MAX_ITEMS }, &mut { MAX_BYTES }, 0) {
            Ok(()) => value,
            Err(message) => Value::Error(message),
        }
    }

    pub(super) fn value(&mut self, expr: &Expr) -> ResultValue {
        if self.depth == MAX_DEPTH || self.remaining == 0 {
            return Err("expression exceeds evaluation limits".into());
        }
        self.depth += 1;
        self.remaining -= 1;
        let value = self.inner(expr);
        self.depth -= 1;
        let value = value?;
        value.check(&mut { MAX_ITEMS }, &mut { MAX_BYTES }, 0)?;
        Ok(value)
    }

    pub(super) fn iterate(&mut self, expr: &Expr, value: &Value, index: usize, acc: Option<Value>) -> ResultValue {
        self.iterations.push(Iteration { value: value.clone(), index, acc });
        let result = self.value(expr);
        self.iterations.pop();
        result
    }

    fn inner(&mut self, expr: &Expr) -> ResultValue {
        match &expr.kind {
            Kind::Literal(value) => Ok(value.clone()),
            Kind::Name(name) => Ok(self.name(name)),
            Kind::List(items) => {
                let mut values = Vec::new();
                let (mut items_left, mut bytes_left) = (MAX_ITEMS - 1, MAX_BYTES);
                for item in items {
                    let value = self.value(item)?;
                    value.check(&mut items_left, &mut bytes_left, 1)?;
                    values.push(value);
                }
                Ok(Value::List(values.into()))
            }
            Kind::Object(items) => {
                let mut values = BTreeMap::new();
                let mut order = Vec::new();
                let (mut items_left, mut bytes_left) = (MAX_ITEMS - 1, MAX_BYTES);
                for (key, expr) in items {
                    let value = self.value(expr)?;
                    value.check(&mut items_left, &mut bytes_left, 1)?;
                    if values.insert(key, value).is_none() {
                        order.push(key);
                    }
                }
                Ok(Value::Object(
                    order.into_iter().filter_map(|key| Some((key.clone(), values.remove(key)?))).collect(),
                ))
            }
            Kind::Unary(op, operand) => {
                let value = self.value(operand)?;
                match (op, value) {
                    (Op::Not, value) => Ok(Value::Bool(!value.truthy())),
                    (Op::Sub, Value::Number(value)) => Ok(Value::Number(-value)),
                    (Op::Add, Value::Number(value)) => Ok(Value::Number(value)),
                    (Op::Sub, Value::Duration(value)) => duration_value(value.scale(-1.0)),
                    _ => Err("unary sign requires a number".into()),
                }
            }
            Kind::Binary(op, left, right) => {
                let left = self.value(left)?;
                match op {
                    Op::And if !left.truthy() => Ok(Value::Bool(false)),
                    Op::Or if left.truthy() => Ok(Value::Bool(true)),
                    Op::And | Op::Or => Ok(Value::Bool(self.value(right)?.truthy())),
                    _ => binary(*op, left, self.value(right)?),
                }
            }
            Kind::Member(receiver, name) => self.access(receiver, &Value::Text(name.clone())),
            Kind::Index(receiver, index) => {
                let index = self.value(index)?;
                self.access(receiver, &index)
            }
            Kind::Call(name, args) => functions::call(self, name, args),
            Kind::Method(receiver, name, args) => {
                let receiver = self.value(receiver)?;
                functions::method(self, receiver, name, args)
            }
        }
    }

    fn name(&self, name: &str) -> Value {
        for iteration in self.iterations.iter().rev() {
            match name {
                "value" => return iteration.value.clone(),
                "index" => return Value::Number(iteration.index as f64),
                "acc" if iteration.acc.is_some() => return iteration.acc.clone().unwrap_or(Value::Null),
                _ => {}
            }
        }
        if let Some(value) = self.scope.variables.and_then(|variables| variables.get(name)) {
            return value.clone();
        }
        let file = |record: Option<&FileRecord>| record.map_or(Value::Null, |row| Value::File(row.path.clone()));
        match name {
            "file" => file(self.scope.row),
            "this" => file(self.scope.this),
            _ => self.scope.note_property(self.scope.row, name),
        }
    }

    fn access(&mut self, expr: &Expr, index: &Value) -> ResultValue {
        if let Kind::Name(namespace) = &expr.kind {
            match namespace.as_str() {
                "note" => return Ok(self.scope.note_property(self.scope.row, text_key(index)?)),
                "formula" => return self.formula(text_key(index)?),
                _ => {}
            }
        }
        let receiver = self.value(expr)?;
        match (&receiver, index) {
            (Value::List(items), Value::Number(index)) => {
                items.get(array_index(*index)?).cloned().ok_or_else(out_of_range)
            }
            (Value::Text(text), Value::Number(index)) => char_at(text, *index),
            (Value::Url(url), Value::Number(index)) => char_at(&url.address, *index),
            (Value::List(items), Value::Text(name)) if name == "length" => Ok(Value::Number(items.len() as f64)),
            (Value::Text(text), Value::Text(name)) if name == "length" => {
                Ok(Value::Number(text.chars().count() as f64))
            }
            (Value::Url(url), Value::Text(name)) if name == "length" => {
                Ok(Value::Number(url.address.chars().count() as f64))
            }
            (Value::Date(date), Value::Text(name)) => {
                date.field(name).ok_or_else(|| format!("unknown date field {name}"))
            }
            (Value::Duration(duration), Value::Text(name)) => {
                duration.field(name).ok_or_else(|| format!("unknown duration field {name}"))
            }
            (Value::File(path), Value::Text(name)) => Ok(self.scope.file_field(path, name)),
            (Value::Object(entries), Value::Text(name)) => {
                Ok(entries.iter().find(|(key, _)| key == name).map_or(Value::Null, |(_, value)| value.clone()))
            }
            _ => Err(format!("cannot access {} on {}", index.display(), receiver.type_name())),
        }
    }

    fn formula(&mut self, name: &str) -> ResultValue {
        if let Some(cache) = &self.cache {
            if let Some(value) = cache.values.get(name) {
                return value.clone();
            }
            if let Some(message) = cache.invalid.get(name) {
                return Err(message.clone());
            }
        }
        let (key, expr) = self
            .scope
            .formulas
            .and_then(|formulas| formulas.get_key_value(name))
            .ok_or_else(|| format!("unknown formula: {name}"))?;
        if let Some(start) = self.formulas.iter().position(|active| *active == name) {
            let cycle =
                self.formulas.iter().skip(start).copied().chain(std::iter::once(name)).collect::<Vec<_>>().join(" -> ");
            return Err(format!("circular formula reference: {cycle}"));
        }
        self.formulas.push(key);
        // A row formula belongs to the row, not to the list iteration that happens to read it first.
        let iterations = self.cache.as_ref().map(|_| std::mem::take(&mut self.iterations));
        let result = self.value(expr);
        if let Some(iterations) = iterations {
            self.iterations = iterations;
        }
        self.formulas.pop();
        if let Some(cache) = &mut self.cache {
            cache.values.insert(key, result.clone());
        }
        result
    }
}

fn text_key(index: &Value) -> Result<&str, String> {
    match index {
        Value::Text(text) => Ok(text),
        _ => Err("expected a text property name".into()),
    }
}

fn char_at(text: &str, index: f64) -> ResultValue {
    text.chars().nth(array_index(index)?).map(|value| Value::Text(value.to_string())).ok_or_else(out_of_range)
}

fn array_index(index: f64) -> Result<usize, String> {
    if index < 0.0 || index.fract() != 0.0 || index >= usize::MAX as f64 {
        Err(out_of_range())
    } else {
        Ok(index as usize)
    }
}

fn out_of_range() -> String {
    "index out of range".into()
}

fn duration_value(duration: Option<Duration>) -> ResultValue {
    duration.map(Value::Duration).ok_or_else(|| "invalid duration arithmetic".into())
}

fn binary(op: Op, left: Value, right: Value) -> ResultValue {
    match op {
        Op::Eq => return Ok(Value::Bool(left == right)),
        Op::Ne => return Ok(Value::Bool(left != right)),
        Op::Lt | Op::Le | Op::Gt | Op::Ge
            if matches!((&left, &right), (Value::Number(_), Value::Number(_)) | (Value::Date(_), Value::Date(_))) =>
        {
            let order = left.compare(&right);
            return Ok(Value::Bool(match op {
                Op::Lt => order.is_lt(),
                Op::Le => order.is_le(),
                Op::Gt => order.is_gt(),
                _ => order.is_ge(),
            }));
        }
        _ => {}
    }
    match (op, &left, &right) {
        (Op::Add | Op::Sub, Value::Date(date), Value::Text(_) | Value::Duration(_)) => {
            let duration = match right {
                Value::Duration(duration) => Some(duration),
                Value::Text(text) => Duration::parse(&text),
                _ => None,
            };
            duration
                .and_then(|duration| duration.scale(if matches!(op, Op::Add) { 1.0 } else { -1.0 }))
                .and_then(|duration| date.add(duration))
                .map(Value::Date)
                .ok_or_else(|| "invalid date arithmetic".into())
        }
        (Op::Sub, Value::Date(a), Value::Date(b)) => {
            duration_value(Duration::new(0.0, (a.milliseconds() - b.milliseconds()) as f64))
        }
        (Op::Add | Op::Sub, Value::Duration(a), Value::Duration(b)) => {
            let sign = if matches!(op, Op::Add) { 1.0 } else { -1.0 };
            duration_value(Duration::new(a.months + sign * b.months, a.milliseconds + sign * b.milliseconds))
        }
        (Op::Mul, Value::Duration(a), Value::Number(b)) => duration_value(a.scale(*b)),
        (Op::Div, Value::Duration(a), Value::Number(b)) => duration_value(a.scale(1.0 / b)),
        (Op::Add, Value::Text(_), _) | (Op::Add, _, Value::Text(_)) => {
            Ok(Value::Text(left.display() + &right.display()))
        }
        (Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem, Value::Number(a), Value::Number(b)) => {
            let value = match op {
                Op::Add => a + b,
                Op::Sub => a - b,
                Op::Mul => a * b,
                Op::Div => a / b,
                _ => a % b,
            };
            functions::finite(value)
        }
        _ => Err(format!("invalid {op:?} operands: {} and {}", left.type_name(), right.type_name())),
    }
}
