//! The expression language of filters, formulas and summaries.

mod calendar;
mod eval;
mod functions;
mod parser;
mod properties;
mod regex;
mod value;

pub use calendar::{DateValue, Duration};
pub(crate) use eval::Eval;
pub use eval::Scope;
pub use parser::{Expr, ParseError, parse};
pub(crate) use parser::{Kind as Node, Op};
pub use regex::RegexValue;
pub use value::{LinkValue, UrlValue, Value};

#[cfg(test)]
mod expr_tests;
#[cfg(test)]
mod function_tests;
