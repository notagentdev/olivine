//! What the Vim keys remember between commands and between editors: the
//! registers, the macros, the last search and the last `:` command.

use std::collections::BTreeMap;

use gpui::{App, Global};

use super::Key;

/// The text of a register, and whether it stands on lines of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Clip {
    pub(crate) text: String,
    pub(crate) lines: bool,
}

impl Clip {
    pub(crate) fn new(text: String, lines: bool) -> Self {
        Self { text, lines }
    }
}

/// The registers, macros and options of the Vim keys of one window.
#[derive(Clone, Default)]
pub(crate) struct Session {
    /// The register a `p` puts without a register named.
    pub(crate) unnamed: Clip,
    /// `"0` is the last yank, `"1` to `"9` the last deletes, newest first.
    numbered: Vec<Clip>,
    named: BTreeMap<char, Clip>,
    /// `"-`: a delete of less than a line.
    pub(crate) small: Clip,
    /// `"/`: the last search, and its direction, forward for `/`.
    pub(crate) search: String,
    pub(crate) search_forward: bool,
    /// `":"`: the last `:` command, as it was typed.
    pub(crate) command: String,
    /// `"."`: the text the last Insert mode typed.
    pub(crate) inserted: String,
    pub(crate) macros: BTreeMap<char, Vec<Key>>,
    /// `@@`: the macro `@` played last.
    pub(crate) last_macro: Option<char>,
    /// Ex commands and search patterns have independent histories, newest last.
    pub(crate) command_history: Vec<String>,
    pub(crate) search_history: Vec<String>,
    pub(crate) ignorecase: bool,
    pub(crate) smartcase: bool,
    /// The last substitution, for `&` and `:s` without a pattern.
    pub(crate) substitute: Option<(String, String)>,
}

impl Global for Session {}

/// The session of this window, made empty the first time it is asked for.
pub(crate) fn of(cx: &mut App) -> &mut Session {
    cx.default_global::<Session>()
}

/// A copy of the session of this window, empty the first time it is asked for.
pub(crate) fn get(cx: &App) -> Session {
    cx.try_global::<Session>().cloned().unwrap_or_default()
}

impl Session {
    pub(crate) fn history(&self, kind: super::cmdline::Kind) -> &[String] {
        match kind {
            super::cmdline::Kind::Ex => &self.command_history,
            super::cmdline::Kind::Search { .. } => &self.search_history,
        }
    }

    pub(crate) fn remember_line(&mut self, kind: super::cmdline::Kind, text: &str) {
        if text.is_empty() {
            return;
        }
        let history = match kind {
            super::cmdline::Kind::Ex => &mut self.command_history,
            super::cmdline::Kind::Search { .. } => &mut self.search_history,
        };
        if history.last().is_none_or(|last| last != text) {
            history.push(text.to_owned());
        }
    }

    /// The text of `register`; `None` for the black hole, the clipboard and an
    /// empty register. The caller reads the clipboard.
    pub(crate) fn read(&self, register: Option<char>) -> Option<Clip> {
        let clip = match register {
            Some('_') | Some('+') | Some('*') => return None,
            Some('/') => Clip::new(self.search.clone(), false),
            Some(':') => Clip::new(self.command.clone(), false),
            Some('.') => Clip::new(self.inserted.clone(), false),
            Some('%') => return None,
            Some('-') => self.small.clone(),
            Some(digit @ '0'..='9') => self.numbered.get(digit as usize - '0' as usize).cloned().unwrap_or_default(),
            Some(name @ 'A'..='Z') => self.named.get(&name.to_ascii_lowercase()).cloned().unwrap_or_default(),
            Some(name @ 'a'..='z') => self.named.get(&name).cloned().unwrap_or_default(),
            _ => self.unnamed.clone(),
        };
        (!clip.text.is_empty()).then_some(clip)
    }

    /// Writes `clip` into `register`, appending to a named register whose name is
    /// an upper case letter. The unnamed register always takes it too.
    pub(crate) fn write(&mut self, register: Option<char>, clip: Clip) {
        let append = matches!(register, Some('A'..='Z'));
        match register {
            Some('_') | Some('+') | Some('*') => return,
            Some(name @ ('a'..='z' | 'A'..='Z')) => {
                let name = name.to_ascii_lowercase();
                let entry = self.named.entry(name).or_default();
                if append {
                    if entry.lines || clip.lines {
                        if !entry.text.ends_with('\n') && !entry.text.is_empty() {
                            entry.text.push('\n');
                        }
                        entry.text.push_str(&clip.text);
                    } else {
                        entry.text.push_str(&clip.text);
                    }
                    entry.lines |= clip.lines;
                } else {
                    *entry = clip.clone();
                }
            }
            Some(digit @ '0'..='9') => {
                let index = digit as usize - '0' as usize;
                if self.numbered.len() <= index {
                    self.numbered.resize(index + 1, Clip::default());
                }
                if let Some(entry) = self.numbered.get_mut(index) {
                    *entry = clip.clone();
                }
            }
            _ => {}
        }
        self.unnamed = clip;
    }

    /// A yank: `"0` and the unnamed register.
    pub(crate) fn yanked(&mut self, clip: Clip) {
        self.numbered.insert(0, clip.clone());
        self.numbered.truncate(10);
        self.unnamed = clip;
    }

    /// A delete: the small delete register for less than a line, `"1` and up for
    /// whole lines, the unnamed register for both.
    pub(crate) fn deleted(&mut self, clip: Clip) {
        if clip.lines {
            // `"0` stays the last yank: the deletes start at `"1`.
            let at = usize::from(!self.numbered.is_empty());
            self.numbered.insert(at, clip.clone());
            self.numbered.truncate(10);
        } else {
            self.small = clip.clone();
        }
        self.unnamed = clip;
    }

    pub(crate) fn macro_keys(&self, name: char) -> Option<&Vec<Key>> {
        self.macros.get(&name)
    }

    pub(crate) fn start_macro(&mut self, name: char) {
        self.macros.insert(name, Vec::new());
    }

    pub(crate) fn record(&mut self, name: char, key: Key) {
        if let Some(keys) = self.macros.get_mut(&name) {
            keys.push(key);
        }
    }

    /// The registers as `:reg` shows them, one a line.
    pub(crate) fn describe(&self) -> String {
        let mut text = String::new();
        let mut push = |name: &str, clip: &Clip| {
            if clip.text.is_empty() {
                return;
            }
            let lines = if clip.lines { "" } else { "\"" };
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&format!("{lines}{name}{lines} {}", clip.text.replace('\n', "^J")));
        };
        push("\"", &self.unnamed);
        for (index, clip) in self.numbered.iter().enumerate() {
            push(&index.to_string(), clip);
        }
        for (name, clip) in &self.named {
            push(&name.to_string(), clip);
        }
        push("-", &self.small);
        if !self.search.is_empty() {
            push("/", &Clip::new(self.search.clone(), false));
        }
        if !self.command.is_empty() {
            push(":", &Clip::new(self.command.clone(), false));
        }
        if !self.inserted.is_empty() {
            push(".", &Clip::new(self.inserted.clone(), false));
        }
        text
    }

    /// Whether `pattern` is searched without case, from `:set ignorecase` and
    /// `:set smartcase`.
    pub(crate) fn caseless(&self, pattern: &str) -> bool {
        self.ignorecase && (!self.smartcase || !pattern.chars().any(char::is_uppercase))
    }
}
