//! Language grammars shared by the app, and token colours kept per fenced block.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use gpui::{Context, Global};
use olivin_markdown::syntax::{Line, LineKind, Syntax};
use olivin_ui::Hue;
use syntect::easy::ScopeRangeIterator;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use crate::Editor;
use crate::blocks::code;
use crate::buffer::Buffer;
use crate::inline::Tone;

const MAX_LINES: usize = 5_000;
type Tones = Vec<(Range<usize>, Tone)>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Punctuation,
    Operator,
    Keyword,
    Function,
    Type,
    RustStorage,
    Constant,
    Number,
    String,
    Property,
    Comment,
}

impl Kind {
    fn tone(self) -> Tone {
        match self {
            Self::Comment => Tone::Faint,
            Self::Function => Tone::Hue(Hue::Yellow),
            Self::Keyword => Tone::Hue(Hue::Pink),
            Self::String => Tone::Hue(Hue::Green),
            Self::Number | Self::Constant => Tone::Hue(Hue::Purple),
            Self::Type | Self::RustStorage => Tone::Hue(Hue::Red),
            Self::Property => Tone::Hue(Hue::Cyan),
            Self::Operator | Self::Punctuation => Tone::Muted,
        }
    }
}

struct Grammars {
    syntaxes: SyntaxSet,
    scopes: Vec<(Scope, Kind)>,
    #[cfg(test)]
    load_time: std::time::Duration,
}

impl Grammars {
    fn load() -> Self {
        #[cfg(test)]
        let started = std::time::Instant::now();
        use Kind::*;
        let scopes = [
            ("comment", Comment),
            ("string", String),
            ("constant.numeric", Number),
            ("constant", Constant),
            ("entity.name.type", Type),
            ("entity.name.tag", Type),
            ("entity.other.attribute-name", Property),
            ("support.type.property-name", Property),
            ("variable.other.property", Property),
            ("meta.mapping.key", Property),
            ("meta.structure.dictionary.key", Property),
            ("support.type", Type),
            ("support.class", Type),
            ("entity.name.function", Function),
            ("support.function", Function),
            ("keyword.operator", Operator),
            ("keyword", Keyword),
            ("storage.type.rust", RustStorage),
            ("storage", Keyword),
            ("punctuation", Punctuation),
        ]
        .into_iter()
        .filter_map(|(name, kind)| Scope::new(name).ok().map(|scope| (scope, kind)))
        .collect();
        Self {
            syntaxes: SyntaxSet::load_defaults_newlines(),
            scopes,
            #[cfg(test)]
            load_time: started.elapsed(),
        }
    }

    fn language(&self, name: &str) -> Option<&SyntaxReference> {
        let name = match name.to_ascii_lowercase().as_str() {
            "shell" => "sh",
            "javascript" => "js",
            "typescript" => "ts",
            "c++" => "cpp",
            "c#" => "cs",
            _ => name,
        };
        self.syntaxes.find_syntax_by_token(name).filter(|syntax| syntax.name != "Plain Text")
    }

    fn tone(&self, stack: &ScopeStack, token: &str) -> Option<Tone> {
        stack
            .scopes
            .iter()
            .filter_map(|&scope| self.scopes.iter().find(|(prefix, _)| prefix.is_prefix_of(scope)))
            .map(|&(_, kind)| match kind {
                // The Rust grammar gives declarations and primitive types the same scope.
                Kind::RustStorage if matches!(token, "let" | "const" | "static") => Kind::Keyword,
                _ => kind,
            })
            .max()
            .map(Kind::tone)
    }

    fn block(
        &self,
        language: &SyntaxReference,
        text: &str,
        start: usize,
        lines: &[Line],
    ) -> Option<Vec<(usize, Tones)>> {
        let mut parser = ParseState::new(language);
        let mut stack = ScopeStack::new();
        let mut input = String::new();
        lines
            .iter()
            .map(|line| {
                let content = text.get(line.range.clone())?;
                input.clear();
                input.push_str(content);
                input.push('\n');
                let ops = parser.parse_line(&input, &self.syntaxes).ok()?;
                let mut tones: Tones = Vec::new();
                for (range, op) in ScopeRangeIterator::new(&ops, &input) {
                    stack.apply(op).ok()?;
                    let end = range.end.min(content.len());
                    if range.start >= end {
                        continue;
                    }
                    let Some(token) = content.get(range.start..end) else { continue };
                    if let Some(tone) = self.tone(&stack, token) {
                        if let Some((last, previous)) = tones.last_mut()
                            && *previous == tone
                            && last.end == range.start
                        {
                            last.end = end;
                        } else {
                            tones.push((range.start..end, tone));
                        }
                    }
                }
                Some((line.range.start - start, tones))
            })
            .collect()
    }
}

#[derive(Default)]
struct Languages(Option<Arc<Grammars>>);
impl Global for Languages {}

pub(crate) fn attach(cx: &mut Context<Editor>) {
    if !cx.has_global::<Languages>() {
        cx.set_global(Languages::default());
        let load = cx.background_executor().spawn(async { Arc::new(Grammars::load()) });
        cx.to_async()
            .spawn(async move |cx| {
                let grammars = load.await;
                let _ = cx.update(|cx| cx.set_global(Languages(Some(grammars))));
            })
            .detach();
    }
    if matches!(cx.try_global::<Languages>(), Some(Languages(None))) {
        cx.observe_global::<Languages>(|_, cx| {
            if matches!(cx.try_global::<Languages>(), Some(Languages(Some(_)))) {
                cx.notify();
            }
        })
        .detach();
    }
}

pub(crate) fn sync(editor: &Editor, cx: &Context<Editor>) {
    let mut state = editor.state.borrow_mut();
    if state.code.grammars.is_none()
        && let Some(Languages(Some(grammars))) = cx.try_global::<Languages>()
    {
        state.code.grammars = Some(grammars.clone());
        state.code.ready = true;
    }
}

struct Block {
    // Offsets relative to the opener let the whole cache survive an edit before it.
    end: usize,
    body_end: usize,
    lines: usize,
    tones: Vec<(usize, Tones)>,
    seen: u64,
}

impl Block {
    fn matches(&self, syntax: &Syntax, index: usize, start: usize) -> bool {
        if self.lines == 0 {
            return true; // An unsupported language cannot gain colours by editing its body.
        }
        let last = index + self.lines;
        syntax
            .lines
            .get(last)
            .is_some_and(|line| line.kind == LineKind::Code && line.range.end == start + self.body_end)
            && (self.lines > MAX_LINES || syntax.lines.get(last + 1).is_none_or(|line| line.kind != LineKind::Code))
    }
}

/// The syntax-derived faces a code block keeps between frames.
#[derive(Default)]
pub struct Cache {
    grammars: Option<Arc<Grammars>>,
    blocks: BTreeMap<usize, Block>,
    version: u64,
    generation: u64,
    ready: bool,
    #[cfg(test)]
    pub(crate) highlights: usize,
}

impl Cache {
    /// Drop changed blocks and move the ones after the splice without visiting their rows.
    pub(crate) fn advance(&mut self, buffer: &Buffer) {
        let version = buffer.version();
        if version == self.version {
            return;
        }
        let previous = std::mem::replace(&mut self.version, version);
        if self.blocks.is_empty() {
            return;
        }
        let Some(splice) = buffer.last_splice.as_ref().filter(|_| previous + 1 == version) else {
            self.blocks.clear();
            return;
        };
        let (old, new_len) = splice.change();
        if self.blocks.last_key_value().is_some_and(|(start, block)| start + block.end < old.start) {
            return;
        }
        self.blocks = std::mem::take(&mut self.blocks)
            .into_iter()
            .filter_map(|(start, block)| {
                if start + block.end < old.start {
                    Some((start, block))
                } else if old.end <= start && old.start < start {
                    Some((start - old.len() + new_len, block))
                } else {
                    None
                }
            })
            .collect();
    }

    pub(crate) fn became_ready(&mut self) -> bool {
        std::mem::take(&mut self.ready)
    }

    pub(crate) fn begin(&mut self) {
        self.generation += 1;
    }

    /// Called only for a fence encountered in the existing paragraph rebuild.
    pub(crate) fn fence(&mut self, syntax: &Syntax, text: &str, index: usize, line: &Line) {
        let Some(grammars) = &self.grammars else { return };
        let start = line.range.start;
        if let Some(block) = self.blocks.get_mut(&start)
            && block.matches(syntax, index, start)
        {
            block.seen = self.generation;
            return;
        }
        let Some(language) = text.get(line.range.clone()).and_then(|text| code::language(syntax, line, text)) else {
            return;
        };
        let mut block =
            Block { end: line.range.end - start, body_end: 0, lines: 0, tones: Vec::new(), seen: self.generation };
        if let Some(language) = grammars.language(language) {
            let first = index + 1;
            let mut rows =
                syntax.lines.iter().skip(first).take(MAX_LINES + 1).take_while(|line| line.kind == LineKind::Code);
            let Some(first_row) = rows.next() else { return };
            block.lines = 1;
            block.body_end = first_row.range.end - start;
            for row in rows {
                block.lines += 1;
                block.body_end = row.range.end - start;
            }
            block.end = block.body_end;
            if block.lines <= MAX_LINES {
                let after = first + block.lines;
                if let Some(close) = syntax.lines.get(after).filter(|line| line.kind == LineKind::Fence) {
                    block.end = close.range.end - start;
                }
                if let Some(lines) = syntax.lines.get(first..after) {
                    #[cfg(test)]
                    {
                        self.highlights += 1;
                    }
                    block.tones = grammars.block(language, text, start, lines).unwrap_or_default();
                }
            }
        }
        self.blocks.insert(start, block);
    }

    pub(crate) fn end(&mut self, hidden: &[Range<usize>]) {
        self.blocks.retain(|start, block| {
            block.seen == self.generation
                || hidden
                    .get(hidden.partition_point(|range| range.end <= *start))
                    .is_some_and(|range| range.contains(start))
        });
    }

    pub(crate) fn tones(&self, line: &Line) -> &[(Range<usize>, Tone)] {
        let offset = line.range.start;
        let Some((&start, block)) = self.blocks.range(..offset).next_back() else { return &[] };
        if block.seen != self.generation || block.tones.is_empty() || offset > start + block.body_end {
            return &[];
        }
        block
            .tones
            .binary_search_by_key(&(offset - start), |(offset, _)| *offset)
            .ok()
            .and_then(|index| block.tones.get(index))
            .map_or(&[], |(_, tones)| tones.as_slice())
    }

    #[cfg(test)]
    pub(crate) fn load_time(&self) -> Option<std::time::Duration> {
        self.grammars.as_ref().map(|grammars| grammars.load_time)
    }
}
