use std::fmt;
use std::ops::Range;

use super::{RegexValue, Value};

// Check both the parser's recursion and the finished tree's depth: a flat
// chain of operators or accesses creates a deep tree without deep parsing.
pub(super) const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub(super) kind: Kind,
    depth: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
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

impl Kind {
    fn depth(&self) -> usize {
        let arguments = |args: &[Expr]| args.iter().map(|arg| arg.depth).max().unwrap_or(0);
        1 + match self {
            Self::Literal(_) | Self::Name(_) => 0,
            Self::List(args) | Self::Call(_, args) => arguments(args),
            Self::Object(entries) => entries.iter().map(|(_, expr)| expr.depth).max().unwrap_or(0),
            Self::Unary(_, expr) | Self::Member(expr, _) => expr.depth,
            Self::Binary(_, left, right) | Self::Index(left, right) => left.depth.max(right.depth),
            Self::Method(expr, _, args) => expr.depth.max(arguments(args)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Op {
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
    let expr = parser.expression(1, 0)?;
    parser.space();
    if parser.rest().is_empty() { Ok(expr) } else { Err(parser.here("unexpected token")) }
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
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

    fn node(&self, kind: Kind, start: usize) -> Result<Expr, ParseError> {
        let depth = kind.depth();
        if depth > MAX_DEPTH {
            Err(self.error(start..self.pos, "expression is nested too deeply"))
        } else {
            Ok(Expr { kind, depth })
        }
    }

    fn expression(&mut self, precedence: u8, depth: usize) -> Result<Expr, ParseError> {
        self.space();
        let start = self.pos;
        let mut left = self.prefix(depth)?;
        loop {
            self.space();
            let Some(&(text, op, level)) = OPERATORS.iter().find(|(text, _, _)| self.rest().starts_with(text)) else {
                break;
            };
            if level < precedence {
                break;
            }
            self.pos += text.len();
            let right = self.expression(level + 1, depth + 1)?;
            left = self.node(Kind::Binary(op, Box::new(left), Box::new(right)), start)?;
        }
        Ok(left)
    }

    fn prefix(&mut self, depth: usize) -> Result<Expr, ParseError> {
        if depth >= MAX_DEPTH {
            return Err(self.here("expression is nested too deeply"));
        }
        let start = self.pos;
        if self.take('!') || self.take('-') || self.take('+') {
            let op = match self.text.get(start..self.pos) {
                Some("!") => Op::Not,
                Some("-") => Op::Sub,
                _ => Op::Add,
            };
            self.space();
            let expr = self.prefix(depth + 1)?;
            return self.node(Kind::Unary(op, Box::new(expr)), start);
        }
        let mut expr = self.primary(depth)?;
        loop {
            let kind = if self.take('.') {
                self.space();
                let name = self.name()?;
                if self.take('(') {
                    Kind::Method(Box::new(expr), name, self.arguments(')', depth)?)
                } else {
                    Kind::Member(Box::new(expr), name)
                }
            } else if self.take('[') {
                let key = self.expression(1, depth + 1)?;
                self.require(']')?;
                Kind::Index(Box::new(expr), Box::new(key))
            } else {
                return Ok(expr);
            };
            expr = self.node(kind, start)?;
        }
    }

    fn primary(&mut self, depth: usize) -> Result<Expr, ParseError> {
        let start = self.pos;
        let kind = match self.peek() {
            Some('(') => {
                self.bump();
                let expr = self.expression(1, depth + 1)?;
                self.require(')')?;
                return Ok(expr);
            }
            Some('[') => {
                self.bump();
                Kind::List(self.arguments(']', depth)?)
            }
            Some('{') => {
                self.bump();
                let mut entries = Vec::new();
                while !self.take('}') {
                    let key = match self.peek() {
                        Some('\'' | '"') => self.string()?,
                        _ => self.name()?,
                    };
                    self.require(':')?;
                    entries.push((key, self.expression(1, depth + 1)?));
                    if !self.take(',') {
                        self.require('}')?;
                        break;
                    }
                }
                Kind::Object(entries)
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
                    _ if self.take('(') => Kind::Call(name, self.arguments(')', depth)?),
                    _ => Kind::Name(name),
                }
            }
            _ => return Err(self.here("expected an expression")),
        };
        self.node(kind, start)
    }

    fn arguments(&mut self, close: char, depth: usize) -> Result<Vec<Expr>, ParseError> {
        let mut args = Vec::new();
        while !self.take(close) {
            args.push(self.expression(1, depth + 1)?);
            if !self.take(',') {
                self.require(close)?;
                break;
            }
        }
        Ok(args)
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
