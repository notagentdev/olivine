use std::fmt;
use std::ops::Range;

use super::{RegexValue, Value};

#[derive(Debug, PartialEq)]
pub struct Expr {
    pub(crate) kind: Kind,
}

/// Copying a long chain recurses as little as dropping one does.
impl Clone for Expr {
    fn clone(&self) -> Self {
        enum Task<'a> {
            Visit(&'a Kind),
            Assemble(&'a Kind),
        }

        let mut todo = vec![Task::Visit(&self.kind)];
        let mut done: Vec<Kind> = Vec::new();
        while let Some(task) = todo.pop() {
            match task {
                Task::Visit(kind) => match kind {
                    Kind::Literal(value) => done.push(Kind::Literal(value.clone())),
                    Kind::Name(name) => done.push(Kind::Name(name.clone())),
                    Kind::List(items) | Kind::Call(_, items) => {
                        todo.push(Task::Assemble(kind));
                        todo.extend(items.iter().rev().map(|item| Task::Visit(&item.kind)));
                    }
                    Kind::Object(entries) => {
                        todo.push(Task::Assemble(kind));
                        todo.extend(entries.iter().rev().map(|(_, item)| Task::Visit(&item.kind)));
                    }
                    Kind::Unary(_, operand) | Kind::Member(operand, _) => {
                        todo.push(Task::Assemble(kind));
                        todo.push(Task::Visit(&operand.kind));
                    }
                    Kind::Binary(_, left, right) | Kind::Index(left, right) => {
                        todo.push(Task::Assemble(kind));
                        todo.push(Task::Visit(&right.kind));
                        todo.push(Task::Visit(&left.kind));
                    }
                    Kind::Method(receiver, _, args) => {
                        todo.push(Task::Assemble(kind));
                        todo.extend(args.iter().rev().map(|argument| Task::Visit(&argument.kind)));
                        todo.push(Task::Visit(&receiver.kind));
                    }
                },
                Task::Assemble(kind) => {
                    let cloned = match kind {
                        Kind::List(items) => Kind::List(gather(&mut done, items.len())),
                        Kind::Call(name, items) => Kind::Call(name.clone(), gather(&mut done, items.len())),
                        Kind::Object(entries) => {
                            let keys = entries.iter().map(|(key, _)| key.clone());
                            Kind::Object(keys.zip(gather(&mut done, entries.len())).collect())
                        }
                        Kind::Unary(op, _) => Kind::Unary(*op, Box::new(one(&mut done))),
                        Kind::Member(_, name) => Kind::Member(Box::new(one(&mut done)), name.clone()),
                        Kind::Binary(op, _, _) => {
                            let right = one(&mut done);
                            let left = one(&mut done);
                            Kind::Binary(*op, Box::new(left), Box::new(right))
                        }
                        Kind::Index(_, _) => {
                            let index = one(&mut done);
                            let receiver = one(&mut done);
                            Kind::Index(Box::new(receiver), Box::new(index))
                        }
                        Kind::Method(_, name, args) => {
                            let cloned = gather(&mut done, args.len());
                            Kind::Method(Box::new(one(&mut done)), name.clone(), cloned)
                        }
                        Kind::Literal(value) => Kind::Literal(value.clone()),
                        Kind::Name(name) => Kind::Name(name.clone()),
                    };
                    done.push(cloned);
                }
            }
        }
        let kind = done.pop().unwrap_or(Kind::Literal(Value::Null));
        Expr { kind }
    }
}

/// One copied node, off the worklist of [`Expr::clone`].
fn one(done: &mut Vec<Kind>) -> Expr {
    let kind = done.pop().unwrap_or(Kind::Literal(Value::Null));
    Expr { kind }
}

/// The last `count` copied nodes, in the order their source was visited.
fn gather(done: &mut Vec<Kind>, count: usize) -> Vec<Expr> {
    let at = done.len().saturating_sub(count);
    done.split_off(at).into_iter().map(|kind| Expr { kind }).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
    Literal(Value),
    Name(String),
    List(Vec<Expr>),
    Object(Vec<(String, Expr)>),
    Unary(Op, Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Method(Box<Expr>, String, Vec<Expr>),
}

/// A flat chain such as `1 + 1 + …` is one long left spine, so freeing the
/// tree one node at a time keeps the stack flat whatever the chain is.
impl Drop for Expr {
    fn drop(&mut self) {
        let mut work = Vec::new();
        take_children(&mut self.kind, &mut work);
        while let Some(mut kind) = work.pop() {
            take_children(&mut kind, &mut work);
        }
    }
}

/// Hand the children of one node to the worklist, leaving empty placeholders so
/// the node's own drop does not walk them a second time.
fn take_children(kind: &mut Kind, work: &mut Vec<Kind>) {
    fn take(expr: &mut Expr, work: &mut Vec<Kind>) {
        work.push(std::mem::replace(&mut expr.kind, Kind::Literal(Value::Null)));
    }
    match kind {
        Kind::List(items) | Kind::Call(_, items) => items.iter_mut().for_each(|item| take(item, work)),
        Kind::Object(entries) => entries.iter_mut().for_each(|(_, item)| take(item, work)),
        Kind::Unary(_, expr) | Kind::Member(expr, _) => take(expr, work),
        Kind::Binary(_, left, right) | Kind::Index(left, right) => {
            take(left, work);
            take(right, work);
        }
        Kind::Method(expr, _, args) => {
            take(expr, work);
            args.iter_mut().for_each(|argument| take(argument, work));
        }
        Kind::Literal(_) | Kind::Name(_) => {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Not,
}

const OPERATORS: [(&str, Op, u8); 13] = [
    ("||", Op::Or, 1),
    ("&&", Op::And, 2),
    ("==", Op::Eq, 3),
    ("!=", Op::Ne, 3),
    ("<=", Op::Le, 4),
    (">=", Op::Ge, 4),
    ("<", Op::Lt, 4),
    (">", Op::Gt, 4),
    ("+", Op::Add, 5),
    ("-", Op::Sub, 5),
    ("*", Op::Mul, 6),
    ("/", Op::Div, 6),
    ("%", Op::Rem, 6),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub range: Range<usize>,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at bytes {}..{}", self.message, self.range.start, self.range.end)
    }
}

impl std::error::Error for ParseError {}

pub fn parse(text: &str) -> Result<Expr, ParseError> {
    let mut parser = Parser { text, pos: 0 };
    let expr = parser.expression(1)?;
    parser.space();
    if parser.rest().is_empty() { Ok(expr) } else { Err(parser.here("unexpected token")) }
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
}

/// What the parser is still waiting for. The frames live on the heap, so the
/// depth of the syntax costs memory and not call stack: a chain of a million
/// operators and a hundred thousand pairs of parentheses are both fine.
enum Frame {
    /// An operand for a precedence level, then that level's operator loop.
    Scan { precedence: u8 },
    /// The operand of a level, whose operator loop still has to run.
    Await { precedence: u8 },
    /// The left operand of a level, with its operator loop running.
    Operators { left: Expr, precedence: u8 },
    /// The right operand of an operator that has a left one.
    Fold { op: Op, left: Expr, precedence: u8 },
    /// Prefix signs in front of the operand below.
    Unary { ops: Vec<Op> },
    /// A primary that may still take `.name`, `.name(…)` or `[key]`.
    Postfix { expr: Expr },
    /// The operand of `(…)`.
    Group,
    /// The key of `receiver[…]`.
    Index { receiver: Expr },
    /// A `,`-separated list of values for `[…]`, a call or a method.
    Items { items: Vec<Expr>, close: char, kind: Items },
    /// The entries of `{…}`.
    Object { entries: Vec<(String, Expr)> },
    /// One key of an object, and the value that follows it.
    Entry { entries: Vec<(String, Expr)>, key: String },
}

/// What the values of a `,`-separated list build when the list closes.
enum Items {
    List,
    Call(String),
    Method { receiver: Expr, name: String },
}

impl Items {
    fn build(self, items: Vec<Expr>) -> Kind {
        match self {
            Items::List => Kind::List(items),
            Items::Call(name) => Kind::Call(name, items),
            Items::Method { receiver, name } => Kind::Method(Box::new(receiver), name, items),
        }
    }
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        self.text.get(self.pos..).unwrap_or_default()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn space(&mut self) {
        self.pos = self.text.len() - self.rest().trim_start().len();
    }

    fn take(&mut self, symbol: char) -> bool {
        self.space();
        if self.peek() == Some(symbol) {
            self.pos += symbol.len_utf8();
            true
        } else {
            false
        }
    }

    fn require(&mut self, symbol: char) -> Result<(), ParseError> {
        self.take(symbol).then_some(()).ok_or_else(|| self.here(format!("expected '{symbol}'")))
    }

    fn here(&self, message: impl Into<String>) -> ParseError {
        self.error(self.pos..self.pos + self.peek().map_or(0, char::len_utf8), message)
    }

    fn error(&self, range: Range<usize>, message: impl Into<String>) -> ParseError {
        ParseError { range, message: message.into() }
    }

    fn expression(&mut self, precedence: u8) -> Result<Expr, ParseError> {
        let mut stack = vec![Frame::Scan { precedence }];
        let mut value: Option<Expr> = None;
        loop {
            let Some(frame) = stack.pop() else {
                return value.ok_or_else(|| self.here("expected an expression"));
            };
            match value.take() {
                Some(expr) => self.accept(frame, expr, &mut stack, &mut value)?,
                None => self.step(frame, &mut stack, &mut value)?,
            }
        }
    }

    /// Move a frame that is waiting for an operand one step forward.
    fn step(&mut self, frame: Frame, stack: &mut Vec<Frame>, value: &mut Option<Expr>) -> Result<(), ParseError> {
        match frame {
            Frame::Scan { precedence } => {
                self.space();
                let mut ops = Vec::new();
                while let Some(op) = self.take_unary() {
                    ops.push(op);
                }
                stack.push(Frame::Await { precedence });
                if !ops.is_empty() {
                    stack.push(Frame::Unary { ops });
                }
                self.primary(stack)
            }
            Frame::Operators { left, precedence } => {
                self.space();
                let found = OPERATORS.iter().find(|(text, _, _)| self.rest().starts_with(text));
                let Some(&(text, op, level)) = found else {
                    *value = Some(left);
                    return Ok(());
                };
                if level < precedence {
                    *value = Some(left);
                    return Ok(());
                }
                self.pos += text.len();
                stack.push(Frame::Fold { op, left, precedence });
                stack.push(Frame::Scan { precedence: level + 1 });
                Ok(())
            }
            Frame::Postfix { expr } => {
                if self.take('.') {
                    self.space();
                    let name = self.name()?;
                    if self.take('(') {
                        let kind = Items::Method { receiver: expr, name };
                        stack.push(Frame::Items { items: Vec::new(), close: ')', kind });
                        return Ok(());
                    }
                    stack.push(Frame::Postfix { expr: Expr { kind: Kind::Member(Box::new(expr), name) } });
                } else if self.take('[') {
                    stack.push(Frame::Index { receiver: expr });
                    stack.push(Frame::Scan { precedence: 1 });
                } else {
                    *value = Some(expr);
                }
                Ok(())
            }
            Frame::Items { items, close, kind } => {
                if self.take(close) {
                    stack.push(Frame::Postfix { expr: Expr { kind: kind.build(items) } });
                } else {
                    stack.push(Frame::Items { items, close, kind });
                    stack.push(Frame::Scan { precedence: 1 });
                }
                Ok(())
            }
            Frame::Object { entries } => {
                if self.take('}') {
                    stack.push(Frame::Postfix { expr: Expr { kind: Kind::Object(entries) } });
                } else {
                    let key = match self.peek() {
                        Some('\'' | '"') => self.string()?,
                        _ => self.name()?,
                    };
                    self.require(':')?;
                    stack.push(Frame::Entry { entries, key });
                    stack.push(Frame::Scan { precedence: 1 });
                }
                Ok(())
            }
            Frame::Await { .. }
            | Frame::Fold { .. }
            | Frame::Unary { .. }
            | Frame::Group
            | Frame::Index { .. }
            | Frame::Entry { .. } => Err(self.here("expected an expression")),
        }
    }

    /// Apply a finished operand to the frame that was waiting for it.
    fn accept(
        &mut self,
        frame: Frame,
        expr: Expr,
        stack: &mut Vec<Frame>,
        value: &mut Option<Expr>,
    ) -> Result<(), ParseError> {
        match frame {
            Frame::Await { precedence } => stack.push(Frame::Operators { left: expr, precedence }),
            Frame::Unary { ops } => {
                let mut expr = expr;
                for op in ops.into_iter().rev() {
                    expr = Expr { kind: Kind::Unary(op, Box::new(expr)) };
                }
                *value = Some(expr);
            }
            Frame::Group => {
                self.require(')')?;
                stack.push(Frame::Postfix { expr });
            }
            Frame::Index { receiver } => {
                self.require(']')?;
                stack.push(Frame::Postfix { expr: Expr { kind: Kind::Index(Box::new(receiver), Box::new(expr)) } });
            }
            Frame::Fold { op, left, precedence } => {
                let left = Expr { kind: Kind::Binary(op, Box::new(left), Box::new(expr)) };
                stack.push(Frame::Operators { left, precedence });
            }
            Frame::Items { mut items, close, kind } => {
                items.push(expr);
                if self.take(',') {
                    stack.push(Frame::Items { items, close, kind });
                } else {
                    self.require(close)?;
                    stack.push(Frame::Postfix { expr: Expr { kind: kind.build(items) } });
                }
            }
            Frame::Entry { mut entries, key } => {
                entries.push((key, expr));
                if self.take(',') {
                    stack.push(Frame::Object { entries });
                } else {
                    self.require('}')?;
                    stack.push(Frame::Postfix { expr: Expr { kind: Kind::Object(entries) } });
                }
            }
            Frame::Scan { .. } | Frame::Operators { .. } | Frame::Postfix { .. } | Frame::Object { .. } => {
                return Err(self.here("unexpected token"));
            }
        }
        Ok(())
    }

    /// One prefix sign, if there is one here.
    fn take_unary(&mut self) -> Option<Op> {
        if self.take('!') {
            Some(Op::Not)
        } else if self.take('-') {
            Some(Op::Sub)
        } else if self.take('+') {
            Some(Op::Add)
        } else {
            None
        }
    }

    /// Begin on one primary: a value, or the frames that read one.
    fn primary(&mut self, stack: &mut Vec<Frame>) -> Result<(), ParseError> {
        let kind = match self.peek() {
            Some('(') => {
                self.bump();
                stack.push(Frame::Group);
                stack.push(Frame::Scan { precedence: 1 });
                return Ok(());
            }
            Some('[') => {
                self.bump();
                stack.push(Frame::Items { items: Vec::new(), close: ']', kind: Items::List });
                return Ok(());
            }
            Some('{') => {
                self.bump();
                stack.push(Frame::Object { entries: Vec::new() });
                return Ok(());
            }
            Some('\'' | '"') => Kind::Literal(Value::Text(self.string()?)),
            Some('/') => Kind::Literal(Value::Regex(self.regex()?)),
            Some('0'..='9') => Kind::Literal(Value::Number(self.number()?)),
            Some('.') if self.rest().as_bytes().get(1).is_some_and(u8::is_ascii_digit) => {
                Kind::Literal(Value::Number(self.number()?))
            }
            Some(c) if c.is_alphabetic() || matches!(c, '_' | '$') => {
                let name = self.name()?;
                match name.as_str() {
                    "true" => Kind::Literal(Value::Bool(true)),
                    "false" => Kind::Literal(Value::Bool(false)),
                    "null" => Kind::Literal(Value::Null),
                    _ if self.take('(') => {
                        stack.push(Frame::Items { items: Vec::new(), close: ')', kind: Items::Call(name) });
                        return Ok(());
                    }
                    _ => Kind::Name(name),
                }
            }
            _ => return Err(self.here("expected an expression")),
        };
        stack.push(Frame::Postfix { expr: Expr { kind } });
        Ok(())
    }

    fn name(&mut self) -> Result<String, ParseError> {
        let start = self.pos;
        if !self.peek().is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$')) {
            return Err(self.here("expected a name"));
        }
        while self.peek().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$')) {
            self.bump();
        }
        Ok(self.text.get(start..self.pos).unwrap_or_default().to_owned())
    }

    fn number(&mut self) -> Result<f64, ParseError> {
        let start = self.pos;
        self.digits();
        // A dot before a name is a member/method access, not part of a number.
        if self.peek() == Some('.') && self.rest().as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
            self.bump();
            self.digits();
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            self.bump();
            if matches!(self.peek(), Some('+' | '-')) {
                self.bump();
            }
            self.digits();
        }
        self.text
            .get(start..self.pos)
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .ok_or_else(|| self.error(start..self.pos, "invalid number"))
    }

    fn digits(&mut self) {
        self.pos += self.rest().bytes().take_while(u8::is_ascii_digit).count();
    }

    fn string(&mut self) -> Result<String, ParseError> {
        let start = self.pos;
        let quote = self.bump();
        let mut result = String::new();
        while let Some(c) = self.bump() {
            match c {
                c if Some(c) == quote => return Ok(result),
                '\\' => match self.bump() {
                    Some('n') => result.push('\n'),
                    Some('r') => result.push('\r'),
                    Some('t') => result.push('\t'),
                    Some('b') => result.push('\u{0008}'),
                    Some('f') => result.push('\u{000c}'),
                    Some('u') => result.push(self.escape_char(4)?),
                    Some('x') => result.push(self.escape_char(2)?),
                    Some(c) => result.push(c),
                    None => break,
                },
                _ => result.push(c),
            }
        }
        Err(self.error(start..self.pos, "unterminated string"))
    }

    fn escape_char(&mut self, digits: usize) -> Result<char, ParseError> {
        let start = self.pos;
        let mut code = 0;
        for _ in 0..digits {
            let Some(digit) = self.bump().and_then(|c| c.to_digit(16)) else {
                return Err(self.error(start..self.pos, "invalid hexadecimal escape"));
            };
            code = code * 16 + digit;
        }
        char::from_u32(code).ok_or_else(|| self.error(start..self.pos, "invalid Unicode character"))
    }

    fn regex(&mut self) -> Result<RegexValue, ParseError> {
        let start = self.pos;
        self.bump();
        let mut pattern = String::new();
        let mut class = false;
        while let Some(c) = self.bump() {
            match c {
                '/' if !class => {
                    let flags_start = self.pos;
                    while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                        self.bump();
                    }
                    let flags = self.text.get(flags_start..self.pos).unwrap_or_default();
                    return RegexValue::compile(&pattern, flags)
                        .map_err(|message| self.error(start..self.pos, message));
                }
                '\\' => {
                    let Some(escaped) = self.bump() else { break };
                    if escaped != '/' {
                        pattern.push('\\');
                    }
                    pattern.push(escaped);
                }
                '[' => {
                    class = true;
                    pattern.push(c);
                }
                ']' => {
                    class = false;
                    pattern.push(c);
                }
                _ => pattern.push(c),
            }
        }
        Err(self.error(start..self.pos, "unterminated regular expression"))
    }
}
