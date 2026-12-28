use std::collections::BTreeMap;

use olivin_core::VaultPath;
use olivin_vault::Moment;

use crate::{FileRecord, Files};

use super::parser::{Kind, Op};
use super::{Duration, Expr, Value, functions};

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
}

/// One link of a left spine, applied from the innermost out. The children are
/// kept as the boxes they are, so a link holds a place in the tree and not a
/// copy of it.
#[derive(Clone, Copy)]
enum Step<'e> {
    Member(&'e str),
    Index(&'e Box<Expr>),
    Method(&'e str, &'e Vec<Expr>),
    Unary(Op),
    Binary(Op, &'e Box<Expr>),
}

/// What the evaluator still has to do once the value below a frame arrives.
/// The frames live on the heap, so a long chain or a deeply nested list costs
/// memory and not call stack.
enum Frame<'e> {
    /// The values of a list, and the items still to read.
    List { rest: &'e [Expr], values: Vec<Value> },
    /// The entries of an object; `key` is the entry being read.
    Object { rest: &'e [(String, Expr)], key: &'e str, values: BTreeMap<&'e str, Value>, order: Vec<&'e str> },
    /// A namespace read such as `note.<key>` or `formula.<key>`.
    Namespace { space: &'e str },
    /// The links of a left spine, applied from the innermost out.
    Steps { steps: Vec<Step<'e>> },
    /// The receiver of `receiver[key]`.
    Index { receiver: Value },
    /// The left operand of a binary operator.
    Binary { op: Op, left: Value },
    /// The condition of a short-circuit `&&` or `||`.
    Truthy,
    /// The arguments of a function call.
    Args { name: &'e str, rest: &'e [Expr], values: Vec<Value> },
}

/// The next thing to do: read an expression, or hand a value to a frame.
enum Task<'e> {
    Expr(&'e Expr),
    Value(Value),
}

impl Expr {
    pub fn eval(&self, scope: &Scope<'_>) -> Value {
        Eval::new(scope).eval(self)
    }
}

impl<'a> Eval<'a> {
    fn new(scope: &'a Scope<'a>) -> Self {
        Self { scope, formulas: Vec::new(), iterations: Vec::new(), cache: None }
    }

    pub(crate) fn for_row(scope: &'a Scope<'a>, invalid: &'a BTreeMap<String, String>) -> Self {
        Self { cache: Some(FormulaCache { invalid, values: BTreeMap::new() }), ..Self::new(scope) }
    }

    pub(crate) fn eval(&mut self, expr: &Expr) -> Value {
        self.value(expr).unwrap_or_else(Value::Error)
    }

    pub(crate) fn property(&mut self, (namespace, name): (&str, &str)) -> Value {
        match namespace {
            "formula" => self.formula(name).unwrap_or_else(Value::Error),
            "file" => self.scope.row.map_or(Value::Null, |row| self.scope.file_field(&row.path, name)),
            _ => self.scope.note_property(self.scope.row, name),
        }
    }

    /// Evaluate one expression.
    ///
    /// The work is a loop over an explicit stack of frames rather than a walk
    /// of the finished syntax, so a chain of a million operators, a list of a
    /// million items and a thousand nested brackets all stay off the call
    /// stack. An error, from a bad operands pair up to a property that cannot
    /// be read, ends the whole cell as it always did.
    pub(super) fn value<'e>(&mut self, expr: &'e Expr) -> ResultValue {
        let mut stack: Vec<Frame<'e>> = Vec::new();
        let mut task = Task::Expr(expr);
        loop {
            task = match task {
                Task::Expr(expr) => self.start(expr, &mut stack)?,
                Task::Value(value) => match value {
                    Value::Error(message) => return Err(message),
                    value => match stack.pop() {
                        Some(frame) => self.accept(frame, value, &mut stack)?,
                        None => return Ok(value),
                    },
                },
            };
        }
    }

    /// Begin on one node: a value straight away, or the frames that read one.
    fn start<'e>(&mut self, expr: &'e Expr, stack: &mut Vec<Frame<'e>>) -> Result<Task<'e>, String> {
        match &expr.kind {
            Kind::Literal(value) => Ok(Task::Value(value.clone())),
            Kind::Name(name) => Ok(Task::Value(self.name(name))),
            Kind::List(items) => Ok(match items.split_first() {
                None => Task::Value(Value::List(Vec::new().into())),
                Some((first, rest)) => {
                    stack.push(Frame::List { rest, values: Vec::new() });
                    Task::Expr(first)
                }
            }),
            Kind::Object(entries) => Ok(match entries.split_first() {
                None => Task::Value(Value::Object(Vec::new().into())),
                Some(((key, first), rest)) => {
                    stack.push(Frame::Object { rest, key: key.as_str(), values: BTreeMap::new(), order: Vec::new() });
                    Task::Expr(first)
                }
            }),
            Kind::Call(name, args) => self.call(name, args, stack),
            Kind::Unary(..) | Kind::Binary(..) | Kind::Member(..) | Kind::Index(..) | Kind::Method(..) => {
                self.chain(expr, stack)
            }
        }
    }

    /// Hand a value to the frame that was waiting for it.
    fn accept<'e>(&mut self, frame: Frame<'e>, value: Value, stack: &mut Vec<Frame<'e>>) -> Result<Task<'e>, String> {
        match frame {
            Frame::List { rest, mut values } => {
                values.push(value);
                match rest.split_first() {
                    None => Ok(Task::Value(Value::List(values.into()))),
                    Some((first, rest)) => {
                        stack.push(Frame::List { rest, values });
                        Ok(Task::Expr(first))
                    }
                }
            }
            Frame::Object { rest, key, mut values, mut order } => {
                if values.insert(key, value).is_none() {
                    order.push(key);
                }
                match rest.split_first() {
                    None => {
                        let mut entries: Vec<(String, Value)> = Vec::with_capacity(order.len());
                        for key in order {
                            if let Some(value) = values.remove(key) {
                                entries.push((key.to_owned(), value));
                            }
                        }
                        Ok(Task::Value(Value::Object(entries.into())))
                    }
                    Some(((key, first), rest)) => {
                        stack.push(Frame::Object { rest, key: key.as_str(), values, order });
                        Ok(Task::Expr(first))
                    }
                }
            }
            Frame::Namespace { space } => {
                let name = text_key(&value)?;
                Ok(Task::Value(if space == "formula" {
                    self.formula(name)?
                } else {
                    self.scope.note_property(self.scope.row, name)
                }))
            }
            Frame::Steps { steps } => self.steps(steps, value, stack),
            Frame::Index { receiver } => Ok(Task::Value(self.access(&receiver, &value)?)),
            Frame::Binary { op, left } => Ok(Task::Value(binary(op, left, value)?)),
            Frame::Truthy => Ok(Task::Value(Value::Bool(value.truthy()))),
            Frame::Args { name, rest, mut values } => {
                values.push(value);
                match rest.split_first() {
                    None => Ok(Task::Value(functions::call_values(self, name, values)?)),
                    Some((first, rest)) => {
                        stack.push(Frame::Args { name, rest, values });
                        Ok(Task::Expr(first))
                    }
                }
            }
        }
    }

    /// Apply the links of a left spine from the innermost out.
    fn steps<'e>(
        &mut self,
        mut steps: Vec<Step<'e>>,
        mut value: Value,
        stack: &mut Vec<Frame<'e>>,
    ) -> Result<Task<'e>, String> {
        while let Some(step) = steps.pop() {
            match step {
                Step::Member(name) => value = self.access(&value, &Value::Text(name.to_owned()))?,
                Step::Unary(op) => value = unary(op, value)?,
                Step::Method(name, args) => value = functions::method(self, value, name, args)?,
                Step::Index(index) => {
                    stack.push(Frame::Steps { steps });
                    stack.push(Frame::Index { receiver: value });
                    return Ok(Task::Expr(&**index));
                }
                Step::Binary(op, right) => match op {
                    Op::And if !value.truthy() => value = Value::Bool(false),
                    Op::Or if value.truthy() => value = Value::Bool(true),
                    Op::And | Op::Or => {
                        stack.push(Frame::Steps { steps });
                        stack.push(Frame::Truthy);
                        return Ok(Task::Expr(&**right));
                    }
                    _ => {
                        stack.push(Frame::Steps { steps });
                        stack.push(Frame::Binary { op, left: value });
                        return Ok(Task::Expr(&**right));
                    }
                },
            }
        }
        Ok(Task::Value(value))
    }

    /// Read a chain from its base and its left spine, without recursing along
    /// it: `1 + 1 + …` and `a.b.c…` are one long chain, not deeply nested syntax.
    fn chain<'e>(&mut self, expr: &'e Expr, stack: &mut Vec<Frame<'e>>) -> Result<Task<'e>, String> {
        let mut steps: Vec<Step<'e>> = Vec::new();
        let mut base = expr;
        loop {
            base = match &base.kind {
                Kind::Unary(op, operand) => {
                    steps.push(Step::Unary(*op));
                    &**operand
                }
                Kind::Binary(op, left, right) => {
                    steps.push(Step::Binary(*op, right));
                    &**left
                }
                Kind::Member(receiver, name) => {
                    steps.push(Step::Member(name.as_str()));
                    &**receiver
                }
                Kind::Index(receiver, index) => {
                    steps.push(Step::Index(index));
                    &**receiver
                }
                Kind::Method(receiver, name, args) => {
                    steps.push(Step::Method(name.as_str(), args));
                    &**receiver
                }
                _ => break,
            };
        }
        // The innermost link may read a namespace (`note.x`, `formula.x`)
        // rather than a value of its receiver.
        let namespace = match &base.kind {
            Kind::Name(space) if space.as_str() == "note" || space.as_str() == "formula" => Some(space.as_str()),
            _ => None,
        };
        if let Some(space) = namespace {
            match steps.last().copied() {
                Some(Step::Member(name)) => {
                    steps.pop();
                    stack.push(Frame::Steps { steps });
                    let value = if space == "formula" {
                        self.formula(name)?
                    } else {
                        self.scope.note_property(self.scope.row, name)
                    };
                    return Ok(Task::Value(value));
                }
                Some(Step::Index(key)) => {
                    steps.pop();
                    stack.push(Frame::Steps { steps });
                    stack.push(Frame::Namespace { space });
                    return Ok(Task::Expr(&**key));
                }
                _ => {}
            }
        }
        stack.push(Frame::Steps { steps });
        Ok(Task::Expr(base))
    }

    /// A function call: the arguments are read as ordinary expressions, one at
    /// a time, so nesting them costs frames and not stack.
    fn call<'e>(&mut self, name: &'e str, args: &'e [Expr], stack: &mut Vec<Frame<'e>>) -> Result<Task<'e>, String> {
        if functions::lazy(name) {
            return Ok(Task::Value(functions::call(self, name, args)?));
        }
        functions::check(name, args.len())?;
        match args.split_first() {
            None => Ok(Task::Value(functions::call_values(self, name, Vec::new())?)),
            Some((first, rest)) => {
                stack.push(Frame::Args { name, rest, values: Vec::new() });
                Ok(Task::Expr(first))
            }
        }
    }

    pub(super) fn iterate(&mut self, expr: &Expr, value: &Value, index: usize, acc: Option<Value>) -> ResultValue {
        self.iterations.push(Iteration { value: value.clone(), index, acc });
        let result = self.value(expr);
        self.iterations.pop();
        result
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

    fn access(&mut self, receiver: &Value, index: &Value) -> ResultValue {
        match (receiver, index) {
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

fn unary(op: Op, value: Value) -> ResultValue {
    match (op, value) {
        (Op::Not, value) => Ok(Value::Bool(!value.truthy())),
        (Op::Sub, Value::Number(value)) => Ok(Value::Number(-value)),
        (Op::Add, Value::Number(value)) => Ok(Value::Number(value)),
        (Op::Sub, Value::Duration(value)) => duration_value(value.scale(-1.0)),
        _ => Err("unary sign requires a number".into()),
    }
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
