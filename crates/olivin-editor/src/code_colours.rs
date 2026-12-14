//! Language grammars shared by the app, and token colours kept per fenced block.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Context, Global, WeakEntity};
use olivin_markdown::syntax::{Line, LineKind, Syntax};
use olivin_ui::Hue;
use syntect::easy::ScopeRangeIterator;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use crate::Editor;
use crate::blocks::{code, content_start};
use crate::buffer::Buffer;
use crate::inline::Tone;

const MAX_LINES: usize = 5_000;
type Tones = Vec<(Range<usize>, Tone)>;

struct ColouredRow {
    range: Range<usize>,
    tones: Tones,
}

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

    fn block(&self, language: &str, text: &str, mut offset: usize, prefixes: &[usize]) -> Option<Vec<ColouredRow>> {
        let mut parser = ParseState::new(self.language(language)?);
        let mut stack = ScopeStack::new();
        let mut input = String::new();
        let mut coloured = Vec::new();
        let mut lines = text.split('\n').peekable();
        let mut prefixes = prefixes.iter().copied();
        while let Some(line) = lines.next() {
            let raw = if lines.peek().is_some() { line.strip_suffix('\r').unwrap_or(line) } else { line };
            let prefix = prefixes.next().unwrap_or_default();
            let content = raw.get(prefix..)?;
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
                    let shifted = prefix + range.start..prefix + end;
                    if let Some((last, previous)) = tones.last_mut()
                        && *previous == tone
                        && last.end == shifted.start
                    {
                        last.end = shifted.end;
                    } else {
                        tones.push((shifted, tone));
                    }
                }
            }
            if !tones.is_empty() {
                coloured.push(ColouredRow { range: offset..offset + raw.len(), tones });
            }
            offset += line.len() + 1;
        }
        Some(coloured)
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

#[derive(Default)]
struct Block {
    // The running job follows this opener when a preceding edit moves it.
    key: Rc<Cell<usize>>,
    // Offsets inside a block are relative to its opener.
    end: usize,
    body: Range<usize>,
    prefixes: Vec<usize>,
    lines: usize,
    language: Option<String>,
    rows: Vec<ColouredRow>,
    seen: u64,
    dirty: bool,
    pending: bool,
    // A job keeps its slot until completion, even after its snapshot goes stale.
    running: Option<bool>,
}

#[test]
fn an_empty_fence_does_not_schedule_colouring_until_code_is_added() {
    let mut block = Block { language: Some("rust".into()), ..Block::default() };
    let empty = olivin_markdown::syntax::syntax("```rust\n```");
    assert!(block.matches(&empty, 0, 0));
    assert!(block.snapshot("```rust\n```").is_none());
    let filled = olivin_markdown::syntax::syntax("```rust\nfn f() {}\n```");
    assert!(!block.matches(&filled, 0, 0));
}

#[test]
fn folded_code_retains_colours_unless_buffer_versions_were_skipped() {
    let mut cache = Cache::default();
    let mut buffer = Buffer::new("```rust\n```".into());
    cache.advance(&buffer);
    cache.blocks.insert(0, Block::default());
    cache.begin();
    cache.end(std::slice::from_ref(&(0..buffer.text().len())));
    assert!(cache.blocks.contains_key(&0));
    buffer.insert("a");
    buffer.insert("b");
    cache.advance(&buffer);
    assert!(cache.blocks.is_empty());
}

impl Block {
    fn matches(&self, syntax: &Syntax, index: usize, start: usize) -> bool {
        if self.dirty {
            return false;
        }
        if self.lines == 0 {
            return self.language.is_none()
                || syntax.lines.get(index + 1).is_none_or(|line| line.kind != LineKind::Code);
        }
        let last = index + self.lines;
        syntax
            .lines
            .get(index + 1)
            .is_some_and(|line| line.kind == LineKind::Code && line.range.start == start + self.body.start)
            && syntax
                .lines
                .get(last)
                .is_some_and(|line| line.kind == LineKind::Code && line.range.end == start + self.body.end)
            && (self.lines > MAX_LINES || syntax.lines.get(last + 1).is_none_or(|line| line.kind != LineKind::Code))
    }

    fn edit(&mut self, old: Range<usize>, new_len: usize) {
        self.dirty = true;
        self.pending = false;
        self.invalidate();
        self.end = self.end.max(old.end) - old.len() + new_len;
        self.rows.retain_mut(|row| {
            if row.range.end <= old.start {
                true
            } else if old.end <= row.range.start {
                row.range = row.range.start - old.len() + new_len..row.range.end - old.len() + new_len;
                true
            } else {
                false
            }
        });
    }

    fn invalidate(&mut self) {
        if let Some(current) = &mut self.running {
            *current = false;
        }
    }

    fn snapshot(&mut self, text: &str) -> Option<Snapshot> {
        if self.running.is_some() || !self.pending {
            return None;
        }
        let language = self.language.clone()?;
        let start = self.key.get();
        let text = text.get(start + self.body.start..start + self.body.end)?.to_owned();
        self.running = Some(true);
        self.pending = false;
        Some(Snapshot { text, language, offset: self.body.start, prefixes: self.prefixes.clone() })
    }
}

struct Snapshot {
    text: String,
    language: String,
    offset: usize,
    prefixes: Vec<usize>,
}

pub(crate) fn launch(editor: &Editor, view: WeakEntity<Editor>, cx: &App) {
    let mut state = editor.state.borrow_mut();
    let cache = &mut state.code;
    for key in std::mem::take(&mut cache.queued) {
        if let Some((grammars, snapshot)) = cache.snapshot(&key, editor.text()) {
            run(view.clone(), key, grammars, snapshot, cx);
        }
    }
}

fn run(view: WeakEntity<Editor>, key: Rc<Cell<usize>>, grammars: Arc<Grammars>, snapshot: Snapshot, cx: &App) {
    let task = cx.background_executor().spawn(async move {
        grammars.block(&snapshot.language, &snapshot.text, snapshot.offset, &snapshot.prefixes).unwrap_or_default()
    });
    cx.spawn(async move |cx| {
        let rows = task.await;
        let _ = view.update(cx, |editor, cx| {
            let mut state = editor.state.borrow_mut();
            let cache = &mut state.code;
            cache.advance(&editor.buffer);
            let Some(block) = cache.block(&key) else { return };
            if block.running.take() == Some(true) {
                block.rows = rows;
                cx.notify();
            } else if let Some((grammars, snapshot)) = cache.snapshot(&key, editor.text()) {
                run(view.clone(), key, grammars, snapshot, cx);
            }
        });
    })
    .detach();
}

/// The syntax-derived faces a code block keeps between frames.
#[derive(Default)]
pub struct Cache {
    grammars: Option<Arc<Grammars>>,
    blocks: BTreeMap<usize, Block>,
    queued: Vec<Rc<Cell<usize>>>,
    version: u64,
    generation: u64,
    ready: bool,
    #[cfg(test)]
    pub(crate) highlights: usize,
}

impl Cache {
    /// Invalidate touched snapshots, keeping the colours of rows outside the splice.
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
            .filter_map(|(start, mut block)| {
                if start + block.end < old.start {
                    Some((start, block))
                } else if old.end <= start && old.start < start {
                    let start = start - old.len() + new_len;
                    block.key.set(start);
                    Some((start, block))
                } else if old.start >= start && (old.start > start || new_len > 0 || old.end <= start + block.end) {
                    block.edit(old.start - start..old.end - start, new_len);
                    Some((start, block))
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
        let name = text.get(line.range.clone()).and_then(|text| code::language(syntax, line, text));
        if name.is_none() && !self.blocks.contains_key(&start) {
            return;
        }
        let end = line.range.end - start;
        let block =
            self.blocks.entry(start).or_insert_with(|| Block { key: Rc::new(Cell::new(start)), ..Block::default() });
        block.invalidate();
        block.seen = self.generation;
        block.dirty = false;
        block.end = end;
        block.body = 0..0;
        block.prefixes.clear();
        block.lines = 0;
        block.language = name.filter(|name| grammars.language(name).is_some()).map(str::to_owned);
        if block.language.is_some() {
            let first = index + 1;
            let mut rows =
                syntax.lines.iter().skip(first).take(MAX_LINES + 1).take_while(|line| line.kind == LineKind::Code);
            if let Some(row) = rows.next() {
                let prefixed = !line.prefix.is_empty();
                block.body.start = row.range.start - start;
                for row in std::iter::once(row).chain(rows) {
                    block.lines += 1;
                    block.body.end = row.range.end - start;
                    if prefixed {
                        block.prefixes.push(content_start(row) - row.range.start);
                    }
                }
                block.end = block.body.end;
                if block.lines <= MAX_LINES
                    && let Some(close) =
                        syntax.lines.get(first + block.lines).filter(|line| line.kind == LineKind::Fence)
                {
                    block.end = close.range.end - start;
                }
            }
        }
        block.pending = (1..=MAX_LINES).contains(&block.lines);
        if block.pending {
            if block.running.is_none() {
                self.queued.push(block.key.clone());
            }
        } else {
            block.rows.clear();
        }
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
        if block.seen != self.generation || offset < start + block.body.start || offset > start + block.body.end {
            return &[];
        }
        block
            .rows
            .binary_search_by_key(&(offset - start), |row| row.range.start)
            .ok()
            .and_then(|index| block.rows.get(index))
            .filter(|row| row.range.end == line.range.end - start)
            .map_or(&[], |row| row.tones.as_slice())
    }

    fn block(&mut self, key: &Rc<Cell<usize>>) -> Option<&mut Block> {
        self.blocks.get_mut(&key.get()).filter(|block| Rc::ptr_eq(&block.key, key))
    }

    fn snapshot(&mut self, key: &Rc<Cell<usize>>, text: &str) -> Option<(Arc<Grammars>, Snapshot)> {
        let grammars = self.grammars.as_ref()?.clone();
        let snapshot = self.block(key)?.snapshot(text)?;
        #[cfg(test)]
        {
            self.highlights += 1;
        }
        Some((grammars, snapshot))
    }

    #[cfg(test)]
    pub(crate) fn load_time(&self) -> Option<std::time::Duration> {
        self.grammars.as_ref().map(|grammars| grammars.load_time)
    }
}
