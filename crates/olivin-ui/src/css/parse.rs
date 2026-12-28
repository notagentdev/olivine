//! The CSS a snippet is written in, read into rules: `docs/contracts.md`,
//! "Themes: code, Markdown, hues, cards, live reload, preview, CSS snippets".
//!
//! Olivine draws natively, so nothing here runs a browser: the text is read,
//! and what it says is applied to the elements of a note one by one. Strings,
//! comments and brackets are part of the language, so a `}` inside
//! `content: "}"` ends nothing.
//!
//! A rule Olivine has no counterpart for is not dropped in silence: it is a
//! [`Fault`] with the line it starts on, and the row of the snippet shows it.

/// The declarations of one block, in the order they are written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Declarations {
    entries: Vec<(String, String)>,
}

impl Declarations {
    /// The name and the value of every declaration, `!important` taken off.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// The value of a property. The last one written wins, as in CSS.
    pub fn get(&self, property: &str) -> Option<&str> {
        self.entries.iter().rev().find(|(name, _)| name == property).map(|(_, value)| value.as_str())
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    fn push(&mut self, name: &str, value: &str) {
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return;
        }
        let value = strip_important(value.trim());
        self.entries.push((name, value.to_owned()));
    }
}

/// `!important` in the middle of a value is not the value.
fn strip_important(value: &str) -> &str {
    let lower = value.to_ascii_lowercase();
    match lower.rfind("!important") {
        Some(at) => value.get(..at).map(str::trim_end).unwrap_or(""),
        None => value,
    }
}

/// When a rule holds, as the `@media` above it says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Media {
    /// Every time: no `@media`, or one that names nothing Olivine knows.
    #[default]
    All,
    /// On the screen only.
    Screen,
    /// In the export of a note only.
    Print,
    /// Neither: a print rule inside a screen block.
    Neither,
}

impl Media {
    /// The media of a condition such as `print, (max-width: 40em)`.
    pub fn of(condition: &str) -> Self {
        let condition = condition.to_ascii_lowercase();
        let print = condition.contains("print");
        let screen = condition.contains("screen");
        match (print, screen) {
            (true, false) => Self::Print,
            (false, true) => Self::Screen,
            (true, true) => Self::All,
            // A width or a colour scheme: it holds, and Olivine has no window
            // to measure it against.
            (false, false) => Self::All,
        }
    }

    /// The media of a block inside another one.
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Neither, _) | (_, Self::Neither) => Self::Neither,
            (Self::All, media) | (media, Self::All) => media,
            (one, other) if one == other => one,
            _ => Self::Neither,
        }
    }

    /// Whether the rule holds on the screen, or in the export.
    pub fn applies(self, print: bool) -> bool {
        match self {
            Self::All => true,
            Self::Print => print,
            Self::Screen => !print,
            Self::Neither => false,
        }
    }
}

/// One rule: its selectors, its declarations, and the line it starts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub selectors: Vec<String>,
    pub declarations: Declarations,
    /// The line of the file the rule starts on, counting from 1.
    pub line: usize,
    pub media: Media,
}

/// Something of the file Olivine does not read: an `@import`, a `@font-face`,
/// a `@media` it has no counterpart for. Shown with its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub line: usize,
    pub text: String,
}

/// A snippet file, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    pub faults: Vec<Fault>,
}

impl Sheet {
    /// Every rule that holds on the screen, or in the export.
    pub fn rules(&self, print: bool) -> impl Iterator<Item = &Rule> {
        self.rules.iter().filter(move |rule| rule.media.applies(print))
    }
}

/// Reads a snippet.
pub fn parse(text: &str) -> Sheet {
    let mut reader = Reader::new(text);
    let mut sheet = Sheet::default();
    read(&mut reader, Media::All, &mut sheet, 0);
    sheet
}

/// The declarations of a block, without the braces: `color: red; margin: 0`.
pub fn declarations(text: &str) -> Declarations {
    let mut reader = Reader::new(text);
    let mut declarations = Declarations::default();
    loop {
        reader.skip_space();
        if reader.peek().is_none() {
            return declarations;
        }
        let (part, stop) = reader.until_stop();
        read_declaration(&part, &mut declarations);
        if stop.is_none() {
            return declarations;
        }
    }
}

fn read_declaration(part: &str, declarations: &mut Declarations) {
    let Some((name, value)) = part.split_once(':') else {
        return;
    };
    // A property of a nested block that was read as text: `a { b: c }`.
    if value.contains('{') {
        return;
    }
    declarations.push(name, value);
}

/// Reads the rules of a block, up to its `}` or the end of the file.
fn read(reader: &mut Reader, media: Media, sheet: &mut Sheet, depth: usize) {
    // A snippet nested six blocks deep is a mistake, not a stylesheet.
    if depth > 6 {
        return;
    }
    loop {
        reader.skip_space();
        let line = reader.line;
        match reader.peek() {
            None => return,
            Some('}') => {
                reader.next();
                return;
            }
            Some(_) => {}
        }
        let (prelude, stop) = reader.until_stop();
        let prelude = prelude.trim();
        match stop {
            Some(';') | None => {
                if prelude.starts_with('@') {
                    sheet.faults.push(Fault { line, text: prelude.to_owned() });
                }
                if stop.is_none() {
                    return;
                }
            }
            Some('{') => match prelude.strip_prefix('@') {
                Some(at) => {
                    let (name, condition) = match at.split_once(char::is_whitespace) {
                        Some((name, condition)) => (name.trim(), condition.trim()),
                        None => (at.trim(), ""),
                    };
                    if name.eq_ignore_ascii_case("media") {
                        let inner = media.and(Media::of(condition));
                        if inner == Media::Neither {
                            reader.skip_block();
                        } else {
                            read(reader, inner, sheet, depth + 1);
                        }
                    } else {
                        reader.skip_block();
                        sheet.faults.push(Fault { line, text: format!("@{name}") });
                    }
                }
                None => {
                    let (body, _) = reader.block();
                    let selectors = selectors(prelude);
                    if selectors.is_empty() {
                        sheet.faults.push(Fault { line, text: prelude.to_owned() });
                    } else {
                        sheet.rules.push(Rule { selectors, declarations: declarations(&body), line, media });
                    }
                }
            },
            Some(_) => return,
        }
    }
}

/// The selectors of a rule: its text split on the commas between them, never
/// inside `:is(a, b)`.
pub fn selectors(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (at, ch) in text.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            _ if quote.is_some() => {
                if Some(ch) == quote {
                    quote = None;
                }
            }
            '"' | '\'' => quote = Some(ch),
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                if let Some(part) = text.get(start..at) {
                    parts.extend(push_selector(part));
                }
                start = at + ch.len_utf8();
            }
            _ => {}
        }
    }
    if let Some(part) = text.get(start..) {
        parts.extend(push_selector(part));
    }
    parts
}

fn push_selector(part: &str) -> Option<String> {
    let part = part.trim();
    if part.is_empty() { None } else { Some(part.to_owned()) }
}

/// A reader of CSS text that knows its line, its strings and its comments.
struct Reader {
    chars: Vec<char>,
    at: usize,
    line: usize,
}

impl Reader {
    fn new(text: &str) -> Self {
        Self { chars: text.chars().collect(), at: 0, line: 1 }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.at = self.at.saturating_add(1);
        if ch == '\n' {
            self.line = self.line.saturating_add(1);
        }
        Some(ch)
    }

    /// Steps over white space and comments.
    fn skip_space(&mut self) {
        loop {
            match self.peek() {
                Some(ch) if ch.is_whitespace() => {
                    self.next();
                }
                Some('/') if self.chars.get(self.at + 1) == Some(&'*') => {
                    self.next();
                    self.next();
                    while let Some(ch) = self.next() {
                        if ch == '*' && self.peek() == Some('/') {
                            self.next();
                            break;
                        }
                    }
                }
                _ => return,
            }
        }
    }

    /// Reads up to a `{`, a `;` or a `}`, outside strings and brackets, and
    /// takes the stop character. `None` at the end of the file.
    fn until_stop(&mut self) -> (String, Option<char>) {
        let mut text = String::new();
        let mut depth = 0usize;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        while let Some(ch) = self.next() {
            match ch {
                _ if escaped => {
                    escaped = false;
                    text.push(ch);
                }
                '\\' => {
                    escaped = true;
                    text.push(ch);
                }
                _ if quote.is_some() => {
                    if Some(ch) == quote {
                        quote = None;
                    }
                    text.push(ch);
                }
                '"' | '\'' => {
                    quote = Some(ch);
                    text.push(ch);
                }
                '(' | '[' => {
                    depth = depth.saturating_add(1);
                    text.push(ch);
                }
                ')' | ']' => {
                    depth = depth.saturating_sub(1);
                    text.push(ch);
                }
                '{' | ';' | '}' if depth == 0 => return (text, Some(ch)),
                _ => text.push(ch),
            }
        }
        (text, None)
    }

    /// Reads the body of a block, after its `{`, up to the matching `}`.
    fn block(&mut self) -> (String, bool) {
        let mut text = String::new();
        let mut depth = 0usize;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        while let Some(ch) = self.next() {
            match ch {
                _ if escaped => {
                    escaped = false;
                    text.push(ch);
                }
                '\\' => {
                    escaped = true;
                    text.push(ch);
                }
                _ if quote.is_some() => {
                    if Some(ch) == quote {
                        quote = None;
                    }
                    text.push(ch);
                }
                '"' | '\'' => {
                    quote = Some(ch);
                    text.push(ch);
                }
                '{' => {
                    depth = depth.saturating_add(1);
                    text.push(ch);
                }
                '}' if depth == 0 => return (text, true),
                '}' => {
                    depth = depth.saturating_sub(1);
                    text.push(ch);
                }
                _ => text.push(ch),
            }
        }
        (text, false)
    }

    /// Throws the body of a block away, after its `{`.
    fn skip_block(&mut self) {
        let _ = self.block();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_keeps_its_selectors_its_declarations_and_its_line() {
        let sheet = parse("/* the look */\nh1, .head {\n  color: #112233;\n  margin: 0 0 4px;\n}\n");
        assert!(sheet.faults.is_empty());
        let Some(rule) = sheet.rules.first() else { panic!("the rule") };
        assert_eq!(rule.selectors, ["h1", ".head"]);
        assert_eq!(rule.line, 2);
        assert_eq!(rule.declarations.get("color"), Some("#112233"));
        assert_eq!(rule.declarations.get("margin"), Some("0 0 4px"));
        assert_eq!(rule.declarations.len(), 2);
    }

    #[test]
    fn a_brace_inside_a_string_ends_nothing() {
        let sheet = parse("p::after { content: \"}\"; color: red }\nul { color: blue }");
        assert_eq!(sheet.rules.len(), 2);
        let Some(first) = sheet.rules.first() else { panic!("the rule") };
        assert_eq!(first.declarations.get("content"), Some("\"}\""));
        assert_eq!(first.declarations.get("color"), Some("red"));
        assert_eq!(sheet.rules.get(1).and_then(|rule| rule.declarations.get("color")), Some("blue"));
    }

    #[test]
    fn the_last_of_two_declarations_wins_and_important_is_not_the_value() {
        let sheet = parse("p { color: red; color: blue !important; }");
        let Some(rule) = sheet.rules.first() else { panic!("the rule") };
        assert_eq!(rule.declarations.get("color"), Some("blue"));
    }

    #[test]
    fn print_holds_in_the_export_and_screen_on_the_screen() {
        let sheet = parse("@media print { h1 { color: black } }\n@media screen { p { color: white } }");
        assert!(sheet.faults.is_empty());
        let print: Vec<_> = sheet.rules(true).filter_map(|rule| rule.selectors.first().cloned()).collect();
        let screen: Vec<_> = sheet.rules(false).filter_map(|rule| rule.selectors.first().cloned()).collect();
        assert!(print.contains(&"h1".to_owned()) && !print.contains(&"p".to_owned()));
        assert!(screen.contains(&"p".to_owned()) && !screen.contains(&"h1".to_owned()));
    }

    #[test]
    fn an_at_rule_it_does_not_read_is_a_fault_with_its_line() {
        let sheet = parse("@import url(other.css);\n@font-face { font-family: X; src: url(x.ttf); }\np { color: red }");
        assert_eq!(sheet.faults.len(), 2);
        assert_eq!(sheet.faults.first().map(|fault| fault.line), Some(1));
        assert_eq!(sheet.faults.get(1).map(|fault| fault.text.as_str()), Some("@font-face"));
        assert_eq!(sheet.rules.len(), 1, "the rule after them is still read");
    }

    #[test]
    fn a_selector_list_keeps_its_commas_inside_a_function() {
        assert_eq!(selectors("p, :is(h1, h2)"), ["p", ":is(h1, h2)"]);
        assert_eq!(selectors("a[href=\"a,b\"]"), ["a[href=\"a,b\"]"]);
        assert_eq!(selectors("  "), Vec::<String>::new());
    }

    #[test]
    fn a_line_inside_a_comment_counts_and_so_does_one_in_a_string() {
        let sheet = parse("/* one\ntwo\nthree */\np { color: red }\nq {\n content: \"a\nb\";\n}");
        assert_eq!(sheet.rules.first().map(|rule| rule.line), Some(4));
        assert_eq!(sheet.rules.get(1).map(|rule| rule.line), Some(5));
    }

    #[test]
    fn declarations_are_read_from_text() {
        let found = declarations(" color : #fff ; font-weight: 600; broken; ");
        assert_eq!(found.get("color"), Some("#fff"));
        assert_eq!(found.get("font-weight"), Some("600"));
        assert_eq!(found.len(), 2);
    }
}
