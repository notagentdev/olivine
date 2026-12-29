//! Export a note to a PDF file: the Markdown source becomes a paginated PDF in memory.
//!
//! The export mirrors the "Export to PDF" dialog of Obsidian: the note's file name can be the
//! title, the paper is one of six sizes, portrait or landscape, the margins are one of three
//! levels, and the content scale shrinks the writing so more fits on a page. The writing is
//! always dark on a light page, whatever the app theme is, because a PDF is a file the reader
//! may print; every colour can be replaced explicitly with [`PdfExportOptions::colors`].
//!
//! The produced bytes are returned in memory. The export never reads a file, never fetches
//! anything, and never writes to disk: the caller asks for a path and saves the bytes.
//!
//! Text is written with the PDF base-14 fonts (Helvetica for the writing, Courier for code) in
//! the WinAnsi encoding, so German and the rest of Latin-1, the typographic quotes and dashes,
//! the bullet and the euro sign are exact. A character those fonts cannot show is an
//! [`PdfExportError::UnsupportedCharacter`] error, never a quiet question mark.

use std::fmt;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// Smallest content scale the export accepts, in percent.
pub const MIN_SCALE_PERCENT: u8 = 50;
/// Full content scale, in percent.
pub const MAX_SCALE_PERCENT: u8 = 100;

/// Points per millimetre, `72 / 25.4`.
const POINTS_PER_MILLIMETRE: f32 = 72.0 / 25.4;

/// Writing size of a paragraph, in points, at full scale.
const BODY_SIZE: f32 = 11.0;
/// Distance between two baselines of a paragraph, as a multiple of the size.
const BODY_LEADING: f32 = 1.5;
/// Writing size of a code block, in points, at full scale.
const CODE_SIZE: f32 = 9.5;
/// Padding around the writing of a code block, in points, at full scale.
const CODE_PADDING: f32 = 6.0;
/// Indentation of one list level, in points, at full scale.
const LIST_INDENT: f32 = 18.0;
/// Indentation of one block quote level, in points, at full scale.
const QUOTE_INDENT: f32 = 14.0;
/// Writing size of the file name title, in points, at full scale.
const TITLE_SIZE: f32 = 26.0;
/// Space kept between a block quote bar and its writing, in points, at full scale.
const QUOTE_BAR_GAP: f32 = 6.0;

/// The paper of the exported pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSize {
    A3,
    A4,
    A5,
    Legal,
    Letter,
    Tabloid,
}

impl PageSize {
    /// Every page size, in the order the dialog offers them.
    pub const ALL: [PageSize; 6] =
        [PageSize::A3, PageSize::A4, PageSize::A5, PageSize::Legal, PageSize::Letter, PageSize::Tabloid];

    /// The size as width and height in points, portrait.
    pub fn points(self) -> (f32, f32) {
        match self {
            PageSize::A3 => (millimetres(297.0), millimetres(420.0)),
            PageSize::A4 => (millimetres(210.0), millimetres(297.0)),
            PageSize::A5 => (millimetres(148.0), millimetres(210.0)),
            PageSize::Legal => (612.0, 1008.0),
            PageSize::Letter => (612.0, 792.0),
            PageSize::Tabloid => (792.0, 1224.0),
        }
    }

    /// The name shown to the user.
    pub fn name(self) -> &'static str {
        match self {
            PageSize::A3 => "A3",
            PageSize::A4 => "A4",
            PageSize::A5 => "A5",
            PageSize::Legal => "Legal",
            PageSize::Letter => "Letter",
            PageSize::Tabloid => "Tabloid",
        }
    }
}

/// The white space kept around the writing of every page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMargins {
    /// Room for a binder and a comfortable read.
    Default,
    /// Narrow margins, for a page full of writing.
    Minimal,
    /// No margin at all: the writing starts at the paper edge.
    None,
}

impl PageMargins {
    /// Every level, in the order the dialog offers them.
    pub const ALL: [PageMargins; 3] = [PageMargins::Default, PageMargins::Minimal, PageMargins::None];

    /// The margin on every side, in points.
    pub fn points(self) -> f32 {
        match self {
            PageMargins::Default => millimetres(20.0),
            PageMargins::Minimal => millimetres(5.0),
            PageMargins::None => 0.0,
        }
    }

    /// The name shown to the user.
    pub fn name(self) -> &'static str {
        match self {
            PageMargins::Default => "Default",
            PageMargins::Minimal => "Minimal",
            PageMargins::None => "None",
        }
    }
}

/// A colour of the export, one channel per field, `0` to `1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
}

impl Rgb {
    pub const fn new(red: f32, green: f32, blue: f32) -> Self {
        Self { red, green, blue }
    }

    /// The channels as written in the PDF: outside `0` to `1`, or not a number, becomes `0`.
    fn clamped(self) -> Rgb {
        Rgb { red: clamp_unit(self.red), green: clamp_unit(self.green), blue: clamp_unit(self.blue) }
    }
}

/// Every colour of the exported page.
///
/// [`PdfColors::light`] is the default: dark writing on white paper, the same in both app
/// themes. Assign a field to replace that colour alone.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfColors {
    /// The paper.
    pub page_background: Rgb,
    /// A paragraph.
    pub text: Rgb,
    /// A heading and the file name title.
    pub heading: Rgb,
    /// The writing of a link.
    pub link: Rgb,
    /// The writing of code, in a block or inline.
    pub code: Rgb,
    /// The panel behind a code block.
    pub code_background: Rgb,
    /// A horizontal rule.
    pub rule: Rgb,
    /// The bar beside a block quote.
    pub quote: Rgb,
}

impl PdfColors {
    /// The light colours the export uses when nothing is overridden.
    pub const fn light() -> Self {
        Self {
            page_background: Rgb::new(1.0, 1.0, 1.0),
            text: Rgb::new(0.13, 0.13, 0.13),
            heading: Rgb::new(0.05, 0.05, 0.05),
            link: Rgb::new(0.21, 0.34, 0.62),
            code: Rgb::new(0.16, 0.16, 0.16),
            code_background: Rgb::new(0.96, 0.96, 0.96),
            rule: Rgb::new(0.78, 0.78, 0.78),
            quote: Rgb::new(0.72, 0.72, 0.72),
        }
    }
}

impl Default for PdfColors {
    fn default() -> Self {
        Self::light()
    }
}

/// What the export writes and on which paper.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfExportOptions {
    pub page_size: PageSize,
    /// Wide instead of tall.
    pub landscape: bool,
    pub margins: PageMargins,
    /// Content scale in percent, [`MIN_SCALE_PERCENT`] to [`MAX_SCALE_PERCENT`].
    pub scale_percent: u8,
    /// Draw the note's file name as a title on the first page.
    pub include_file_name_title: bool,
    pub colors: PdfColors,
}

impl Default for PdfExportOptions {
    fn default() -> Self {
        Self {
            page_size: PageSize::A4,
            landscape: false,
            margins: PageMargins::Default,
            scale_percent: MAX_SCALE_PERCENT,
            include_file_name_title: false,
            colors: PdfColors::light(),
        }
    }
}

/// Why an export stopped.
#[derive(Debug)]
pub enum PdfExportError {
    /// The content scale is outside [`MIN_SCALE_PERCENT`] to [`MAX_SCALE_PERCENT`].
    InvalidScale { percent: u8 },
    /// A character has no glyph in the built-in fonts, so it cannot be written as itself.
    UnsupportedCharacter { character: char },
    /// The PDF bytes could not be produced.
    Write { detail: String },
}

impl fmt::Display for PdfExportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PdfExportError::InvalidScale { percent } => write!(
                formatter,
                "the content scale must be {MIN_SCALE_PERCENT} to {MAX_SCALE_PERCENT} percent, not {percent}"
            ),
            PdfExportError::UnsupportedCharacter { character } => write!(
                formatter,
                "the character {character:?} cannot be shown with the built-in fonts: replace it or remove it from the note"
            ),
            PdfExportError::Write { detail } => write!(formatter, "writing the PDF failed: {detail}"),
        }
    }
}

impl std::error::Error for PdfExportError {}

/// Export one note: its Markdown source becomes the bytes of a PDF file.
///
/// `file_name` is the name of the note on disk, with or without its `.md`, and is drawn as the
/// title of the first page when [`PdfExportOptions::include_file_name_title`] is set and the
/// name is not blank. The bytes are the whole file: the caller saves them.
pub fn export_markdown(
    markdown: &str,
    file_name: Option<&str>,
    options: &PdfExportOptions,
) -> Result<Vec<u8>, PdfExportError> {
    if !(MIN_SCALE_PERCENT..=MAX_SCALE_PERCENT).contains(&options.scale_percent) {
        return Err(PdfExportError::InvalidScale { percent: options.scale_percent });
    }
    let title = match file_name {
        Some(name) if options.include_file_name_title => note_title(name),
        _ => None,
    };
    let mut renderer = Renderer::new(options);
    if let Some(title) = title.as_deref() {
        renderer.render_title(title)?;
    }
    renderer.render(markdown)?;
    let pages = renderer.finish();
    build_document(options, pages, title.as_deref())
}

/// The title drawn for a note name: the name without its Markdown extension, trimmed.
fn note_title(file_name: &str) -> Option<String> {
    let trimmed = file_name.trim();
    let without_extension =
        trimmed.strip_suffix(".md").or_else(|| trimmed.strip_suffix(".MD")).unwrap_or(trimmed).trim();
    if without_extension.is_empty() { None } else { Some(without_extension.to_string()) }
}

/// One of the fonts of the export. The base-14 fonts are built into every PDF reader, so no
/// font file is embedded and no file is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Face {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    Mono,
}

impl Face {
    const ALL: [Face; 5] = [Face::Regular, Face::Bold, Face::Italic, Face::BoldItalic, Face::Mono];

    fn from_style(bold: bool, italic: bool) -> Face {
        match (bold, italic) {
            (true, true) => Face::BoldItalic,
            (true, false) => Face::Bold,
            (false, true) => Face::Italic,
            (false, false) => Face::Regular,
        }
    }

    /// The name of the font in the page resources.
    fn resource(self) -> &'static str {
        match self {
            Face::Regular => "F1",
            Face::Bold => "F2",
            Face::Italic => "F3",
            Face::BoldItalic => "F4",
            Face::Mono => "F5",
        }
    }

    /// The PostScript name of the built-in font.
    fn base_font(self) -> &'static str {
        match self {
            Face::Regular => "Helvetica",
            Face::Bold => "Helvetica-Bold",
            Face::Italic => "Helvetica-Oblique",
            Face::BoldItalic => "Helvetica-BoldOblique",
            Face::Mono => "Courier",
        }
    }
}

/// One stretch of writing with a single font and colour.
#[derive(Clone, Debug)]
struct Run {
    face: Face,
    color: Rgb,
    text: String,
}

/// One line of writing, ready to be drawn.
type Line = Vec<Run>;

/// What the renderer is in the middle of writing.
#[derive(Clone, Copy, Debug)]
struct BlockStyle {
    size: f32,
    leading: f32,
    indent: f32,
    space_before: f32,
    space_after: f32,
}

/// Something drawn around every line of a block: a code panel, a block quote bar.
#[derive(Clone, Copy, Debug)]
struct LineChrome {
    /// Colour, distance from the left margin, and width of the panel.
    background: Option<(Rgb, f32, f32)>,
    bar: Option<Rgb>,
}

/// One list being written.
#[derive(Clone, Copy, Debug)]
struct ListState {
    ordered: bool,
    next: u64,
}

impl ListState {
    fn new(start: Option<u64>) -> Self {
        Self { ordered: start.is_some(), next: start.unwrap_or(1) }
    }

    /// The marker of the item starting now.
    fn marker(&mut self) -> String {
        if self.ordered {
            let number = self.next;
            self.next += 1;
            format!("{number}. ")
        } else {
            "\u{2022} ".to_string()
        }
    }
}

/// Turns Markdown events into drawn pages.
struct Renderer<'a> {
    painter: Painter,
    colors: &'a PdfColors,
    content_width: f32,
    scale: f32,
    spans: Vec<Run>,
    block_color: Rgb,
    heading: Option<u8>,
    bold: usize,
    italic: usize,
    link: usize,
    lists: Vec<ListState>,
    indent: f32,
    quotes: usize,
    code_block: Option<String>,
    table_cells: usize,
}

impl<'a> Renderer<'a> {
    fn new(options: &'a PdfExportOptions) -> Self {
        let (width, height) = page_dimensions(options);
        let margin = options.margins.points();
        Self {
            painter: Painter::new(width, height, margin, options.colors.page_background),
            colors: &options.colors,
            content_width: width - margin * 2.0,
            scale: f32::from(options.scale_percent) / 100.0,
            spans: Vec::new(),
            block_color: options.colors.text,
            heading: None,
            bold: 0,
            italic: 0,
            link: 0,
            lists: Vec::new(),
            indent: 0.0,
            quotes: 0,
            code_block: None,
            table_cells: 0,
        }
    }

    fn render(&mut self, markdown: &str) -> Result<(), PdfExportError> {
        let mut flags = Options::empty();
        flags.insert(Options::ENABLE_TABLES);
        flags.insert(Options::ENABLE_STRIKETHROUGH);
        flags.insert(Options::ENABLE_TASKLISTS);
        for event in Parser::new_ext(markdown, flags) {
            self.event(event)?;
        }
        self.flush_block()
    }

    fn finish(self) -> Vec<Page> {
        self.painter.into_pages()
    }

    fn scaled(&self, points: f32) -> f32 {
        points * self.scale
    }

    fn event(&mut self, event: Event<'_>) -> Result<(), PdfExportError> {
        match event {
            Event::Start(tag) => self.start(tag)?,
            Event::End(tag) => self.end(tag)?,
            Event::Text(text) => self.text(&text),
            Event::Code(code) => {
                let color = self.colors.code;
                self.push_styled(&code, Face::Mono, color);
            }
            Event::InlineMath(math) => {
                let color = self.colors.text;
                self.push_styled(&math, Face::Italic, color);
            }
            Event::DisplayMath(math) => {
                let color = self.colors.text;
                self.push_styled(&math, Face::Italic, color);
            }
            Event::SoftBreak => self.text(" "),
            Event::HardBreak => {
                let color = self.colors.text;
                self.push_styled("\n", Face::Regular, color);
            }
            Event::Rule => self.rule()?,
            Event::FootnoteReference(label) => {
                let text = format!("[{label}]");
                let color = self.colors.text;
                self.push_styled(&text, Face::Regular, color);
            }
            Event::TaskListMarker(checked) => {
                let text = if checked { "[x] " } else { "[ ] " };
                let color = self.colors.text;
                self.push_styled(text, Face::Regular, color);
            }
            Event::Html(_) | Event::InlineHtml(_) => {}
        }
        Ok(())
    }

    fn start(&mut self, tag: Tag<'_>) -> Result<(), PdfExportError> {
        match tag {
            Tag::Paragraph => self.block_color = self.colors.text,
            Tag::Heading { level, .. } => {
                self.flush_block()?;
                self.heading = Some(heading_level(level));
                self.block_color = self.colors.heading;
            }
            Tag::BlockQuote(_) => {
                self.flush_block()?;
                self.quotes += 1;
            }
            Tag::CodeBlock(_) => {
                self.flush_block()?;
                self.code_block = Some(String::new());
            }
            Tag::List(start) => {
                self.flush_block()?;
                self.lists.push(ListState::new(start));
            }
            Tag::Item => {
                self.flush_block()?;
                self.start_item();
            }
            Tag::Table(_) | Tag::TableHead | Tag::TableRow => self.flush_block()?,
            Tag::TableCell => {
                if self.table_cells > 0 {
                    let color = self.colors.text;
                    self.push_styled(" | ", Face::Regular, color);
                }
                self.table_cells += 1;
            }
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Link { .. } => self.link += 1,
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self, tag: TagEnd) -> Result<(), PdfExportError> {
        match tag {
            TagEnd::Paragraph => self.flush_block()?,
            TagEnd::Heading(_) => {
                self.flush_block()?;
                self.heading = None;
                self.block_color = self.colors.text;
            }
            TagEnd::BlockQuote(_) => {
                self.flush_block()?;
                self.quotes = self.quotes.saturating_sub(1);
            }
            TagEnd::CodeBlock => {
                if let Some(code) = self.code_block.take() {
                    self.code(&code)?;
                }
            }
            TagEnd::List(_) => {
                self.flush_block()?;
                self.lists.pop();
                self.indent = self.item_indent();
            }
            TagEnd::Item => {
                self.flush_block()?;
                self.indent = self.item_indent();
            }
            TagEnd::Table | TagEnd::TableHead | TagEnd::TableRow => {
                self.flush_block()?;
                self.table_cells = 0;
            }
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Link => self.link = self.link.saturating_sub(1),
            _ => {}
        }
        Ok(())
    }

    /// The indentation a list item at the current depth gets.
    fn item_indent(&self) -> f32 {
        (self.lists.len() as f32) * self.scaled(LIST_INDENT)
    }

    fn quote_indent(&self) -> f32 {
        (self.quotes as f32) * self.scaled(QUOTE_INDENT)
    }

    fn current_indent(&self) -> f32 {
        self.quote_indent() + self.indent
    }

    fn start_item(&mut self) {
        self.indent = self.item_indent();
        let marker = match self.lists.last_mut() {
            Some(state) => state.marker(),
            None => "\u{2022} ".to_string(),
        };
        let color = self.colors.text;
        self.block_color = color;
        self.push_styled(&marker, Face::Regular, color);
    }

    fn current_face(&self) -> Face {
        Face::from_style(self.bold > 0 || self.heading.is_some(), self.italic > 0)
    }

    fn current_color(&self) -> Rgb {
        if self.link > 0 { self.colors.link } else { self.block_color }
    }

    fn text(&mut self, text: &str) {
        if self.code_block.is_some() {
            if let Some(code) = self.code_block.as_mut() {
                code.push_str(text);
            }
            return;
        }
        let face = self.current_face();
        let color = self.current_color();
        self.push_styled(text, face, color);
    }

    fn push_styled(&mut self, text: &str, face: Face, color: Rgb) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = self.spans.last_mut() {
            if last.face == face && last.color == color {
                last.text.push_str(text);
                return;
            }
        }
        self.spans.push(Run { face, color, text: text.to_string() });
    }

    /// Draw the pending writing as a block of its own kind.
    fn flush_block(&mut self) -> Result<(), PdfExportError> {
        if self.spans.is_empty() {
            return Ok(());
        }
        let style = match self.heading {
            Some(level) => BlockStyle {
                size: self.scaled(heading_size(level)),
                leading: 1.25,
                indent: self.quote_indent(),
                space_before: if self.painter.at_top() { 0.0 } else { self.scaled(heading_space_before(level)) },
                space_after: self.scaled(heading_space_after(level)),
            },
            None => {
                let space = if self.lists.is_empty() { self.scaled(8.0) } else { self.scaled(3.0) };
                BlockStyle {
                    size: self.scaled(BODY_SIZE),
                    leading: BODY_LEADING,
                    indent: self.current_indent(),
                    space_before: space,
                    space_after: space,
                }
            }
        };
        let chrome = LineChrome { background: None, bar: self.quote_bar() };
        self.flush_with(style, chrome)
    }

    fn quote_bar(&self) -> Option<Rgb> {
        if self.quotes > 0 { Some(self.colors.quote) } else { None }
    }

    /// Wrap the pending writing into `style` and draw it.
    fn flush_with(&mut self, style: BlockStyle, chrome: LineChrome) -> Result<(), PdfExportError> {
        if self.spans.is_empty() {
            return Ok(());
        }
        let spans = std::mem::take(&mut self.spans);
        let width = (self.content_width - style.indent).max(self.scaled(48.0));
        let lines = wrap(&spans, style.size, width);
        self.draw_lines(lines.into_iter(), style, chrome)
    }

    fn render_title(&mut self, title: &str) -> Result<(), PdfExportError> {
        let color = self.colors.heading;
        self.push_styled(title, Face::Bold, color);
        let style = BlockStyle {
            size: self.scaled(TITLE_SIZE),
            leading: 1.2,
            indent: 0.0,
            space_before: 0.0,
            space_after: self.scaled(20.0),
        };
        self.flush_with(style, LineChrome { background: None, bar: None })
    }

    fn code(&mut self, code: &str) -> Result<(), PdfExportError> {
        let size = self.scaled(CODE_SIZE);
        let indent = self.quote_indent() + self.scaled(CODE_PADDING);
        let width = (self.content_width - indent - self.scaled(CODE_PADDING)).max(self.scaled(36.0));
        let style =
            BlockStyle { size, leading: 1.45, indent, space_before: self.scaled(6.0), space_after: self.scaled(6.0) };
        let chrome = LineChrome {
            background: Some((self.colors.code_background, 0.0, self.content_width)),
            bar: self.quote_bar(),
        };
        let body = code.strip_suffix('\n').unwrap_or(code);
        let mut lines: Vec<Line> = Vec::new();
        for source_line in body.split('\n') {
            if source_line.is_empty() {
                lines.push(Vec::new());
                continue;
            }
            let run = Run { face: Face::Mono, color: self.colors.code, text: source_line.to_string() };
            lines.extend(wrap(&[run], size, width));
        }
        self.draw_lines(lines.into_iter(), style, chrome)
    }

    fn rule(&mut self) -> Result<(), PdfExportError> {
        self.flush_block()?;
        let left = self.painter.left + self.current_indent();
        let width = (self.content_width - self.current_indent()).max(1.0);
        self.painter.ensure_height(self.scaled(10.0));
        self.painter.advance(self.scaled(6.0));
        let top = self.painter.cursor;
        self.painter.stroke_line(self.colors.rule, (left, top), (left + width, top), 0.75);
        self.painter.advance(self.scaled(8.0));
        Ok(())
    }

    fn draw_lines<I>(&mut self, lines: I, style: BlockStyle, chrome: LineChrome) -> Result<(), PdfExportError>
    where
        I: Iterator<Item = Line>,
    {
        let line_height = style.size * style.leading;
        self.painter.ensure_height(style.space_before + line_height);
        self.painter.advance(style.space_before);
        let left = self.painter.left;
        let mut drawn = 0_usize;
        for line in lines {
            self.painter.ensure_height(line_height);
            let top = self.painter.cursor;
            if let Some((color, offset, width)) = chrome.background {
                self.painter.fill_rect(color, left + offset, top, width, line_height + 0.5);
            }
            let baseline = top + style.size * 0.82;
            self.painter.draw_line(&line, left + style.indent, baseline, style.size)?;
            if let Some(color) = chrome.bar {
                let x = left + style.indent - self.scaled(QUOTE_BAR_GAP);
                self.painter.stroke_line(color, (x, top), (x, top + line_height), 1.5);
            }
            self.painter.advance(line_height);
            drawn += 1;
        }
        if drawn == 0 {
            self.painter.ensure_height(line_height);
            self.painter.advance(line_height);
        }
        self.painter.advance(style.space_after);
        Ok(())
    }
}

/// One page of the export: its drawing commands, and whether anything was drawn on it.
struct Page {
    operations: Vec<Operation>,
    used: bool,
}

impl Page {
    fn new(background: Rgb, width: f32, height: f32) -> Self {
        let mut operations = Vec::new();
        operations.push(Operation::new("q", Vec::new()));
        push_fill_color(&mut operations, background);
        operations.push(Operation::new("re", vec![number(0.0), number(0.0), number(width), number(height)]));
        operations.push(Operation::new("f", Vec::new()));
        operations.push(Operation::new("Q", Vec::new()));
        Self { operations, used: false }
    }
}

/// Lays writing out from the top of a page, opening a new page when no room is left.
struct Painter {
    width: f32,
    height: f32,
    left: f32,
    top: f32,
    bottom: f32,
    background: Rgb,
    cursor: f32,
    finished: Vec<Page>,
    current: Page,
}

impl Painter {
    fn new(width: f32, height: f32, margin: f32, background: Rgb) -> Self {
        Self {
            width,
            height,
            left: margin,
            top: margin,
            bottom: margin,
            background,
            cursor: margin,
            finished: Vec::new(),
            current: Page::new(background, width, height),
        }
    }

    /// Whether nothing has been drawn below the top margin of the current page.
    fn at_top(&self) -> bool {
        self.cursor <= self.top
    }

    fn advance(&mut self, points: f32) {
        self.cursor += points;
    }

    fn ensure_height(&mut self, points: f32) {
        if self.height - self.bottom - self.cursor < points && self.current.used {
            self.new_page();
        }
    }

    fn new_page(&mut self) {
        let next = Page::new(self.background, self.width, self.height);
        let previous = std::mem::replace(&mut self.current, next);
        self.finished.push(previous);
        self.cursor = self.top;
    }

    fn fill_rect(&mut self, color: Rgb, x: f32, y: f32, width: f32, height: f32) {
        let bottom = self.height - y - height;
        let operations = &mut self.current.operations;
        operations.push(Operation::new("q", Vec::new()));
        push_fill_color(operations, color);
        operations.push(Operation::new("re", vec![number(x), number(bottom), number(width), number(height)]));
        operations.push(Operation::new("f", Vec::new()));
        operations.push(Operation::new("Q", Vec::new()));
        self.current.used = true;
    }

    fn stroke_line(&mut self, color: Rgb, from: (f32, f32), to: (f32, f32), thickness: f32) {
        let start = (from.0, self.height - from.1);
        let end = (to.0, self.height - to.1);
        let color = color.clamped();
        let operations = &mut self.current.operations;
        operations.push(Operation::new("q", Vec::new()));
        operations.push(Operation::new("RG", vec![number(color.red), number(color.green), number(color.blue)]));
        operations.push(Operation::new("w", vec![number(thickness)]));
        operations.push(Operation::new("m", vec![number(start.0), number(start.1)]));
        operations.push(Operation::new("l", vec![number(end.0), number(end.1)]));
        operations.push(Operation::new("S", Vec::new()));
        operations.push(Operation::new("Q", Vec::new()));
        self.current.used = true;
    }

    /// Draw one line of writing: each run sets its own font, colour and place.
    fn draw_line(&mut self, line: &[Run], x: f32, baseline: f32, size: f32) -> Result<(), PdfExportError> {
        if line.is_empty() {
            return Ok(());
        }
        let bottom = self.height - baseline;
        let mut offset = 0.0_f32;
        let mut operations = Vec::with_capacity(2 + line.len() * 4);
        operations.push(Operation::new("BT", Vec::new()));
        for run in line {
            let encoded = encode(&run.text)?;
            let color = run.color.clamped();
            operations.push(Operation::new("Tf", vec![name(run.face.resource()), number(size)]));
            operations.push(Operation::new("rg", vec![number(color.red), number(color.green), number(color.blue)]));
            operations.push(Operation::new(
                "Tm",
                vec![number(1.0), number(0.0), number(0.0), number(1.0), number(x + offset), number(bottom)],
            ));
            operations.push(Operation::new("Tj", vec![Object::String(encoded, StringFormat::Hexadecimal)]));
            offset += text_width(&run.text, run.face, size);
        }
        operations.push(Operation::new("ET", Vec::new()));
        self.current.operations.extend(operations);
        self.current.used = true;
        Ok(())
    }

    /// Every page of the export, in order.
    fn into_pages(mut self) -> Vec<Page> {
        if self.current.used || self.finished.is_empty() {
            let next = Page::new(self.background, self.width, self.height);
            let current = std::mem::replace(&mut self.current, next);
            self.finished.push(current);
        }
        self.finished
    }
}

/// One piece of a paragraph: a word, a space between words, or a forced line break.
enum Piece {
    Word { face: Face, color: Rgb, text: String },
    Space { face: Face, color: Rgb },
    Break,
}

/// Split writing into the pieces wrapping works on.
fn pieces(runs: &[Run]) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for run in runs {
        let mut word = String::new();
        for character in run.text.chars() {
            if character == '\n' {
                if !word.is_empty() {
                    pieces.push(Piece::Word { face: run.face, color: run.color, text: std::mem::take(&mut word) });
                }
                pieces.push(Piece::Break);
            } else if character.is_ascii_whitespace() {
                if !word.is_empty() {
                    pieces.push(Piece::Word { face: run.face, color: run.color, text: std::mem::take(&mut word) });
                }
                if !matches!(pieces.last(), Some(Piece::Space { .. })) {
                    pieces.push(Piece::Space { face: run.face, color: run.color });
                }
            } else {
                word.push(character);
            }
        }
        if !word.is_empty() {
            pieces.push(Piece::Word { face: run.face, color: run.color, text: word });
        }
    }
    pieces
}

/// Wrap writing into lines no wider than `width`, breaking between words and, when a word is
/// longer than a whole line, between characters.
fn wrap(runs: &[Run], size: f32, width: f32) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut line: Line = Vec::new();
    let mut line_width = 0.0_f32;
    let mut pending_space: Option<(Face, Rgb)> = None;

    for piece in pieces(runs) {
        match piece {
            Piece::Space { face, color } => pending_space = Some((face, color)),
            Piece::Break => {
                lines.push(std::mem::take(&mut line));
                line_width = 0.0;
                pending_space = None;
            }
            Piece::Word { face, color, text } => {
                let space_width = match pending_space {
                    Some((space_face, _)) => text_width(" ", space_face, size),
                    None => 0.0,
                };
                let word_width = text_width(&text, face, size);
                let separator = if line.is_empty() { 0.0 } else { space_width };
                if !line.is_empty() && line_width + separator + word_width > width {
                    lines.push(std::mem::take(&mut line));
                    line_width = 0.0;
                    pending_space = None;
                }
                if !line.is_empty() {
                    if let Some((space_face, space_color)) = pending_space {
                        push_run(&mut line, space_face, space_color, " ");
                        line_width += space_width;
                    }
                }
                pending_space = None;
                if word_width <= width {
                    push_run(&mut line, face, color, &text);
                    line_width += word_width;
                } else {
                    let mut chunk = String::new();
                    let mut chunk_width = 0.0_f32;
                    for character in text.chars() {
                        let advance = character_width(face, character, size);
                        if !chunk.is_empty() && chunk_width + advance > width {
                            push_run(&mut line, face, color, &chunk);
                            lines.push(std::mem::take(&mut line));
                            line_width = 0.0;
                            chunk.clear();
                            chunk_width = 0.0;
                        }
                        chunk.push(character);
                        chunk_width += advance;
                    }
                    if !chunk.is_empty() {
                        push_run(&mut line, face, color, &chunk);
                        line_width += chunk_width;
                    }
                }
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Append writing to a line, merging it into the previous run when the style is the same.
fn push_run(line: &mut Line, face: Face, color: Rgb, text: &str) {
    if let Some(last) = line.last_mut() {
        if last.face == face && last.color == color {
            last.text.push_str(text);
            return;
        }
    }
    line.push(Run { face, color, text: text.to_string() });
}

/// The width of writing in points.
fn text_width(text: &str, face: Face, size: f32) -> f32 {
    let thousandths: u32 = text.chars().map(|character| u32::from(per_mille(face, character))).sum();
    thousandths as f32 * size / 1000.0
}

fn character_width(face: Face, character: char, size: f32) -> f32 {
    f32::from(per_mille(face, character)) * size / 1000.0
}

/// The advance width of a character, in thousandths of the font size.
fn per_mille(face: Face, character: char) -> u16 {
    match face {
        Face::Mono => 600,
        Face::Regular | Face::Italic => regular_width(character),
        Face::Bold | Face::BoldItalic => bold_width(character),
    }
}

const UPPER_REGULAR: [u16; 26] = [
    667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944,
    667, 667, 611,
];
const LOWER_REGULAR: [u16; 26] = [
    556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722,
    500, 500, 500,
];
const UPPER_BOLD: [u16; 26] = [
    722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944,
    667, 667, 611,
];
const LOWER_BOLD: [u16; 26] = [
    556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778,
    556, 556, 500,
];

fn regular_width(character: char) -> u16 {
    match character {
        ' ' | '!' | ',' | '.' | '/' | ':' | ';' => 278,
        '"' => 355,
        '#' | '$' | '%' | '&' | '0'..='9' | '_' => 556,
        '\'' => 191,
        '(' | ')' | '-' => 333,
        '*' => 389,
        '+' | '<' | '=' | '>' | '~' => 584,
        '?' => 556,
        '@' => 1015,
        '[' | '\\' | ']' => 278,
        '^' => 469,
        '`' => 333,
        '{' | '}' => 334,
        '|' => 260,
        'A'..='Z' => letter_width(&UPPER_REGULAR, 'A', character, 667),
        'a'..='z' => letter_width(&LOWER_REGULAR, 'a', character, 556),
        '\u{A0}'..='\u{FF}' => latin_width(character, 556),
        _ => 556,
    }
}

fn bold_width(character: char) -> u16 {
    match character {
        ' ' | ',' | '-' | '.' | '/' | '\\' => 278,
        '!' | '(' | ')' | ':' | ';' | '`' => 333,
        '"' => 474,
        '#' | '$' | '+' | '<' | '=' | '>' | '_' | '0'..='9' => 556,
        '%' => 889,
        '^' | '~' => 584,
        '&' => 722,
        '\'' => 278,
        '*' => 389,
        '?' => 611,
        '@' => 975,
        '[' | ']' => 333,
        '{' | '}' => 389,
        '|' => 280,
        'A'..='Z' => letter_width(&UPPER_BOLD, 'A', character, 722),
        'a'..='z' => letter_width(&LOWER_BOLD, 'a', character, 611),
        '\u{A0}'..='\u{FF}' => latin_width(character, 611),
        _ => 611,
    }
}

fn letter_width(table: &[u16; 26], first: char, character: char, fallback: u16) -> u16 {
    let index = u32::from(character).saturating_sub(u32::from(first)) as usize;
    table.get(index).copied().unwrap_or(fallback)
}

/// The width of a Latin-1 character: the letters of the German alphabet are the ones that
/// matter, the rest is close enough for wrapping.
fn latin_width(character: char, fallback: u16) -> u16 {
    match character {
        '\u{C4}' => 667,
        '\u{D6}' => 778,
        '\u{DC}' => 722,
        '\u{DF}' => 556,
        '\u{E9}' | '\u{E8}' | '\u{EA}' | '\u{EB}' | '\u{E1}' | '\u{E0}' | '\u{E2}' | '\u{E4}' => 556,
        '\u{F6}' | '\u{FC}' => 556,
        '\u{E7}' => 500,
        _ => fallback,
    }
}

/// The WinAnsi byte of a character, when the built-in fonts have a glyph for it.
fn win_ansi(character: char) -> Option<u8> {
    match character {
        '\u{20}'..='\u{7E}' => u8::try_from(u32::from(character)).ok(),
        '€' => Some(0x80),
        '\u{201A}' => Some(0x82),
        '\u{192}' => Some(0x83),
        '\u{201E}' => Some(0x84),
        '\u{2026}' => Some(0x85),
        '\u{2020}' => Some(0x86),
        '\u{2021}' => Some(0x87),
        '\u{2C6}' => Some(0x88),
        '\u{2030}' => Some(0x89),
        '\u{160}' => Some(0x8A),
        '\u{2039}' => Some(0x8B),
        '\u{152}' => Some(0x8C),
        '\u{17D}' => Some(0x8E),
        '\u{2018}' => Some(0x91),
        '\u{2019}' => Some(0x92),
        '\u{201C}' => Some(0x93),
        '\u{201D}' => Some(0x94),
        '\u{2022}' => Some(0x95),
        '\u{2013}' => Some(0x96),
        '\u{2014}' => Some(0x97),
        '\u{2DC}' => Some(0x98),
        '\u{2122}' => Some(0x99),
        '\u{161}' => Some(0x9A),
        '\u{203A}' => Some(0x9B),
        '\u{153}' => Some(0x9C),
        '\u{17E}' => Some(0x9E),
        '\u{178}' => Some(0x9F),
        // PDF WinAnsi maps 0xA0 to a normal space, losing non-breaking semantics.
        '\u{A0}' => None,
        '\u{A1}'..='\u{FF}' => u8::try_from(u32::from(character)).ok(),
        '\u{0}'..='\u{1F}' | '\u{7F}'..='\u{9F}' => Some(0x20),
        _ => None,
    }
}

/// Encode writing as WinAnsi bytes, or name the first character the fonts cannot show.
fn encode(text: &str) -> Result<Vec<u8>, PdfExportError> {
    let mut bytes = Vec::with_capacity(text.len());
    for character in text.chars() {
        match win_ansi(character) {
            Some(byte) => bytes.push(byte),
            None => {
                return Err(PdfExportError::UnsupportedCharacter { character });
            }
        }
    }
    Ok(bytes)
}

fn millimetres(value: f32) -> f32 {
    value * POINTS_PER_MILLIMETRE
}

fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 }
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn heading_size(level: u8) -> f32 {
    match level {
        1 => 24.0,
        2 => 20.0,
        3 => 17.0,
        4 => 14.5,
        5 => 13.0,
        _ => BODY_SIZE + 0.5,
    }
}

fn heading_space_before(level: u8) -> f32 {
    match level {
        1 => 16.0,
        2 => 14.0,
        3 => 12.0,
        4 => 10.0,
        5 => 8.0,
        _ => 6.0,
    }
}

fn heading_space_after(level: u8) -> f32 {
    match level {
        1 => 10.0,
        2 => 8.0,
        3 => 6.0,
        4 => 5.0,
        5 => 4.0,
        _ => 3.0,
    }
}

/// The paper in points, landscape when asked.
fn page_dimensions(options: &PdfExportOptions) -> (f32, f32) {
    let (width, height) = options.page_size.points();
    if options.landscape { (height, width) } else { (width, height) }
}

fn number(value: f32) -> Object {
    Object::Real(value)
}

fn name(value: &str) -> Object {
    Object::Name(value.as_bytes().to_vec())
}

fn reference(id: ObjectId) -> Object {
    Object::Reference(id)
}

fn push_fill_color(operations: &mut Vec<Operation>, color: Rgb) {
    let color = color.clamped();
    operations.push(Operation::new("rg", vec![number(color.red), number(color.green), number(color.blue)]));
}

/// A PDF text string: UTF-16BE with a byte order mark, for the document information.
fn text_string(value: &str) -> Object {
    let mut bytes = vec![0xFE, 0xFF];
    for unit in value.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, StringFormat::Hexadecimal)
}

/// Wrap the pages into a PDF file, with the fonts, the page tree and the information.
fn build_document(
    options: &PdfExportOptions,
    pages: Vec<Page>,
    title: Option<&str>,
) -> Result<Vec<u8>, PdfExportError> {
    let (width, height) = page_dimensions(options);
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();

    let mut fonts = Dictionary::new();
    for face in Face::ALL {
        let mut font = Dictionary::new();
        font.set("Type", name("Font"));
        font.set("Subtype", name("Type1"));
        font.set("BaseFont", name(face.base_font()));
        font.set("Encoding", name("WinAnsiEncoding"));
        let font_id = document.add_object(font);
        fonts.set(face.resource(), reference(font_id));
    }
    let mut resources = Dictionary::new();
    resources.set("Font", fonts);
    let resources_id = document.add_object(resources);

    let page_count = pages.len();
    let mut kids = Vec::with_capacity(page_count);
    for page in pages {
        let content = Content { operations: page.operations };
        let bytes = content.encode().map_err(|error| PdfExportError::Write { detail: error.to_string() })?;
        let content_id = document.add_object(Stream::new(Dictionary::new(), bytes));
        let mut page_dictionary = Dictionary::new();
        page_dictionary.set("Type", name("Page"));
        page_dictionary.set("Parent", reference(pages_id));
        page_dictionary.set("Contents", reference(content_id));
        page_dictionary.set("Resources", reference(resources_id));
        page_dictionary.set("MediaBox", Object::Array(vec![number(0.0), number(0.0), number(width), number(height)]));
        let page_id = document.add_object(page_dictionary);
        kids.push(reference(page_id));
    }

    let mut pages_dictionary = Dictionary::new();
    pages_dictionary.set("Type", name("Pages"));
    pages_dictionary.set("Kids", Object::Array(kids));
    pages_dictionary.set("Count", Object::Integer(page_count as i64));
    pages_dictionary.set("MediaBox", Object::Array(vec![number(0.0), number(0.0), number(width), number(height)]));
    document.objects.insert(pages_id, Object::Dictionary(pages_dictionary));

    let mut catalog = Dictionary::new();
    catalog.set("Type", name("Catalog"));
    catalog.set("Pages", reference(pages_id));
    let catalog_id = document.add_object(catalog);
    document.trailer.set("Root", reference(catalog_id));

    let mut information = Dictionary::new();
    information.set("Producer", Object::string_literal("Olivine"));
    if let Some(title) = title {
        information.set("Title", text_string(title));
    }
    let information_id = document.add_object(information);
    document.trailer.set("Info", reference(information_id));

    let mut bytes = Vec::new();
    document.save_to(&mut bytes).map_err(|error| PdfExportError::Write { detail: error.to_string() })?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Dictionary, Document, ObjectId};

    /// A page's drawing commands, split into the operator and its operands.
    fn page_operations(document: &Document, index: usize) -> Vec<(String, Vec<String>)> {
        let content = document.get_page_content(page_id(document, index)).expect("the page content");
        let text = String::from_utf8_lossy(&content);
        text.lines()
            .filter_map(|line| {
                let mut tokens: Vec<String> = line.split_whitespace().map(str::to_string).collect();
                let operator = tokens.pop()?;
                Some((operator, tokens))
            })
            .collect()
    }

    fn page_ids(document: &Document) -> Vec<ObjectId> {
        document.get_pages().values().copied().collect()
    }

    fn page_id(document: &Document, index: usize) -> ObjectId {
        page_ids(document).get(index).copied().expect("the page exists")
    }

    fn page_count(document: &Document) -> usize {
        page_ids(document).len()
    }

    fn page_dictionary(document: &Document, index: usize) -> &Dictionary {
        document.get_dictionary(page_id(document, index)).expect("the page dictionary")
    }

    fn media_box(document: &Document, index: usize) -> (f32, f32) {
        let array =
            page_dictionary(document, index).get(b"MediaBox").expect("a media box").as_array().expect("an array");
        let width = array.get(2).and_then(|value| value.as_float().ok()).expect("a width");
        let height = array.get(3).and_then(|value| value.as_float().ok()).expect("a height");
        (width, height)
    }

    fn export(markdown: &str) -> Document {
        export_with(markdown, &PdfExportOptions::default())
    }

    fn export_with(markdown: &str, options: &PdfExportOptions) -> Document {
        let bytes = export_markdown(markdown, None, options).expect("the note exports");
        Document::load_mem(&bytes).expect("the bytes are a PDF")
    }

    #[derive(Debug)]
    struct Drawn {
        font: String,
        size: f32,
        color: (f32, f32, f32),
        x: f32,
        y: f32,
        text: String,
    }

    fn number_at(operands: &[String], index: usize) -> f32 {
        operands.get(index).and_then(|value| value.parse().ok()).unwrap_or(0.0)
    }

    fn hex_text(token: &str) -> String {
        let inner = token.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')).unwrap_or(token);
        let mut bytes = Vec::new();
        let mut digits = String::new();
        for character in inner.chars() {
            if character.is_ascii_hexdigit() {
                digits.push(character);
                if digits.len() == 2 {
                    if let Ok(byte) = u8::from_str_radix(&digits, 16) {
                        bytes.push(byte);
                    }
                    digits.clear();
                }
            }
        }
        win_ansi_string(&bytes)
    }

    fn win_ansi_string(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|byte| match byte {
                0x80 => '€',
                0x85 => '…',
                0x91 => '‘',
                0x92 => '’',
                0x93 => '“',
                0x94 => '”',
                0x95 => '\u{2022}',
                0x96 => '–',
                0x97 => '—',
                _ => *byte as char,
            })
            .collect()
    }

    fn drawn_texts(document: &Document, index: usize) -> Vec<Drawn> {
        let mut drawn = Vec::new();
        let mut font = String::new();
        let mut size = 0.0_f32;
        let mut color = (0.0, 0.0, 0.0);
        let mut x = 0.0_f32;
        let mut y = 0.0_f32;
        for (operator, operands) in page_operations(document, index) {
            match operator.as_str() {
                "Tf" => {
                    font = operands.first().map(|name| name.trim_start_matches('/').to_string()).unwrap_or_default();
                    size = number_at(&operands, 1);
                }
                "rg" => {
                    color = (number_at(&operands, 0), number_at(&operands, 1), number_at(&operands, 2));
                }
                "Tm" => {
                    x = number_at(&operands, 4);
                    y = number_at(&operands, 5);
                }
                "Tj" => {
                    if let Some(text) = operands.first() {
                        drawn.push(Drawn { font: font.clone(), size, color, x, y, text: hex_text(text) });
                    }
                }
                _ => {}
            }
        }
        drawn
    }

    fn same_color(left: (f32, f32, f32), right: Rgb) -> bool {
        (left.0 - right.red).abs() < 0.01 && (left.1 - right.green).abs() < 0.01 && (left.2 - right.blue).abs() < 0.01
    }

    fn filled_rects(document: &Document, index: usize) -> Vec<(Rgb, f32, f32, f32, f32)> {
        let mut rects = Vec::new();
        let mut color = Rgb::new(0.0, 0.0, 0.0);
        for (operator, operands) in page_operations(document, index) {
            match operator.as_str() {
                "rg" => {
                    color = Rgb::new(number_at(&operands, 0), number_at(&operands, 1), number_at(&operands, 2));
                }
                "re" => rects.push((
                    color,
                    number_at(&operands, 0),
                    number_at(&operands, 1),
                    number_at(&operands, 2),
                    number_at(&operands, 3),
                )),
                _ => {}
            }
        }
        rects
    }

    fn strokes(document: &Document, index: usize) -> Vec<((f32, f32), (f32, f32))> {
        let mut strokes = Vec::new();
        let mut start = None;
        for (operator, operands) in page_operations(document, index) {
            match operator.as_str() {
                "m" => start = Some((number_at(&operands, 0), number_at(&operands, 1))),
                "l" => {
                    if let Some(start) = start {
                        strokes.push((start, (number_at(&operands, 0), number_at(&operands, 1))));
                    }
                }
                _ => {}
            }
        }
        strokes
    }

    #[test]
    fn a_short_note_becomes_one_a4_page() {
        let bytes = export_markdown("# Hello\n\nWorld", None, &PdfExportOptions::default()).expect("the note exports");
        assert!(bytes.starts_with(b"%PDF"), "the file starts with the PDF header");
        let document = Document::load_mem(&bytes).expect("the bytes are a PDF");
        assert_eq!(page_count(&document), 1);
        let (width, height) = media_box(&document, 0);
        assert!((width - 595.0).abs() < 1.0, "A4 width is 595 points, not {width}");
        assert!((height - 842.0).abs() < 1.0, "A4 height is 842 points, not {height}");
        let texts = drawn_texts(&document, 0);
        assert!(texts.iter().any(|drawn| drawn.text.contains("Hello")));
        assert!(texts.iter().any(|drawn| drawn.text.contains("World")));
    }

    #[test]
    fn a_long_note_is_paginated_inside_the_margins() {
        let markdown = (1..=120).map(|number| format!("Line {number}.")).collect::<Vec<String>>().join("\n\n");
        let document = export(&markdown);
        assert!(page_count(&document) > 2, "120 paragraphs need several pages");
        let margin = PageMargins::Default.points();
        for index in 0..page_count(&document) {
            let (_, height) = media_box(&document, index);
            for drawn in drawn_texts(&document, index) {
                assert!(drawn.x >= margin - 1.0, "the writing starts at or after the left margin, not {}", drawn.x);
                assert!(
                    drawn.y >= margin - 1.0 && drawn.y <= height - margin + 1.0,
                    "the baseline {} stays inside the margins of a {height} point page",
                    drawn.y
                );
            }
        }
    }

    #[test]
    fn every_page_size_and_landscape_reaches_the_page_box() {
        for size in PageSize::ALL {
            for landscape in [false, true] {
                let options = PdfExportOptions { page_size: size, landscape, ..PdfExportOptions::default() };
                let document = export_with("Page", &options);
                let (width, height) = media_box(&document, 0);
                let (expected_width, expected_height) = size.points();
                if landscape {
                    assert!(
                        (width - expected_height).abs() < 1.0 && (height - expected_width).abs() < 1.0,
                        "{} landscape is {} by {}, not {width} by {height}",
                        size.name(),
                        expected_height,
                        expected_width
                    );
                } else {
                    assert!(
                        (width - expected_width).abs() < 1.0 && (height - expected_height).abs() < 1.0,
                        "{} portrait is {} by {}, not {width} by {height}",
                        size.name(),
                        expected_width,
                        expected_height
                    );
                }
            }
        }
        let letter =
            export_with("Page", &PdfExportOptions { page_size: PageSize::Letter, ..PdfExportOptions::default() });
        assert_eq!(media_box(&letter, 0), (612.0, 792.0));
    }

    #[test]
    fn the_margin_choice_moves_the_first_line() {
        for margins in PageMargins::ALL {
            let options = PdfExportOptions { margins, ..PdfExportOptions::default() };
            let document = export_with("# Title", &options);
            let first = drawn_texts(&document, 0).into_iter().next().expect("the title is drawn");
            assert!(
                (first.x - margins.points()).abs() < 1.0,
                "{} margins start the writing at {}, not {}",
                margins.name(),
                first.x,
                margins.points()
            );
        }
    }

    #[test]
    fn a_smaller_scale_writes_smaller_text_and_fits_more() {
        let markdown = (1..=80).map(|number| format!("Line {number}.")).collect::<Vec<String>>().join("\n\n");
        let full = PdfExportOptions::default();
        let small = PdfExportOptions { scale_percent: 50, ..PdfExportOptions::default() };
        let full_document = export_with(&markdown, &full);
        let small_document = export_with(&markdown, &small);
        let full_size = drawn_texts(&full_document, 0).first().map(|drawn| drawn.size).expect("the full size text");
        let small_size = drawn_texts(&small_document, 0).first().map(|drawn| drawn.size).expect("the small size text");
        assert!((full_size - BODY_SIZE).abs() < 0.01, "full scale is 11 points");
        assert!((small_size - BODY_SIZE / 2.0).abs() < 0.01, "half scale is 5.5 points");
        assert!(
            page_count(&small_document) < page_count(&full_document),
            "half scale needs fewer pages: {} against {}",
            page_count(&small_document),
            page_count(&full_document)
        );
    }

    #[test]
    fn a_scale_outside_the_supported_range_is_refused() {
        for percent in [0_u8, 49, 101, 200] {
            let options = PdfExportOptions { scale_percent: percent, ..PdfExportOptions::default() };
            match export_markdown("Body", None, &options) {
                Err(PdfExportError::InvalidScale { percent: reported }) => {
                    assert_eq!(reported, percent);
                }
                other => panic!("scale {percent} must be refused, got {other:?}"),
            }
        }
    }

    #[test]
    fn the_file_name_becomes_the_title_only_when_asked() {
        let titled = PdfExportOptions { include_file_name_title: true, ..PdfExportOptions::default() };
        let document =
            Document::load_mem(&export_markdown("Body text", Some("My Note.md"), &titled).expect("the note exports"))
                .expect("the bytes are a PDF");
        let texts = drawn_texts(&document, 0);
        let title = texts.iter().find(|drawn| drawn.text == "My Note").expect("the file name is the title");
        assert_eq!(title.font, "F2");
        assert!(title.size > BODY_SIZE * 2.0);
        let body = texts.iter().find(|drawn| drawn.text.contains("Body text")).expect("the body is drawn");
        assert!(body.y < title.y, "the title is above the body");

        let plain = export_with("Body text", &PdfExportOptions::default());
        assert!(
            !drawn_texts(&plain, 0).iter().any(|drawn| drawn.text.contains("My Note")),
            "the title is not drawn when it is not asked for"
        );
    }

    #[test]
    fn german_text_keeps_its_letters() {
        assert_eq!(encode("Grüße").expect("the letters are encodable as WinAnsi"), vec![b'G', b'r', 0xFC, 0xDF, b'e']);
        let document = export("Grüße aus Köln: schöne Straße, 42 °C, 3 €.");
        let text = drawn_texts(&document, 0).iter().map(|drawn| drawn.text.clone()).collect::<String>();
        assert!(text.contains("Grüße"), "the umlauts survive: {text}");
        assert!(text.contains("schöne Straße"));
        assert!(!text.contains('?'), "no letter is replaced by a question mark");
    }

    #[test]
    fn a_character_outside_the_font_is_an_error() {
        match export_markdown("ok ✓", None, &PdfExportOptions::default()) {
            Err(PdfExportError::UnsupportedCharacter { character }) => assert_eq!(character, '✓'),
            other => panic!("an unsupported character must be an error, got {other:?}"),
        }
        assert!(export_markdown("日本語", None, &PdfExportOptions::default()).is_err());
        assert!(export_markdown("emoji 🙂", None, &PdfExportOptions::default()).is_err());
    }

    #[test]
    fn a_word_longer_than_a_line_is_broken() {
        let options = PdfExportOptions { page_size: PageSize::A5, ..PdfExportOptions::default() };
        let markdown = "x".repeat(400);
        let document = export_with(&markdown, &options);
        let content_width = 419.53 - PageMargins::Default.points() * 2.0;
        let texts = drawn_texts(&document, 0);
        assert!(texts.len() > 2, "the word needs several lines");
        for drawn in &texts {
            assert!(!drawn.text.starts_with(' '), "a line never starts with a space");
            let width = text_width(&drawn.text, Face::Regular, drawn.size);
            assert!(
                width <= content_width + 1.0,
                "the line is {width} points wide, more than the {content_width} points of a page"
            );
        }
    }

    #[test]
    fn unicode_whitespace_and_unshaped_text_are_not_silently_changed() {
        for (markdown, unsupported) in [
            ("# Cafe\u{301}", '\u{301}'),
            ("[wide\u{2003}space](https://example.com)", '\u{2003}'),
            ("non\u{a0}breaking", '\u{a0}'),
            ("# 東京", '東'),
        ] {
            assert!(matches!(
                export_markdown(markdown, None, &PdfExportOptions::default()),
                Err(PdfExportError::UnsupportedCharacter { character }) if character == unsupported
            ));
        }
    }

    #[test]
    fn bold_italic_and_links_change_their_font_and_colour() {
        let document = export("**bold** and *italic* and [link](https://example.com)");
        let texts = drawn_texts(&document, 0);
        assert!(
            texts.iter().any(|drawn| drawn.font == "F2" && drawn.text.contains("bold")),
            "bold writing uses the bold font"
        );
        assert!(
            texts.iter().any(|drawn| drawn.font == "F3" && drawn.text.contains("italic")),
            "italic writing uses the italic font"
        );
        let link = texts.iter().find(|drawn| drawn.text.contains("link")).expect("the link text is drawn");
        assert!(same_color(link.color, PdfColors::light().link));
    }

    #[test]
    fn a_code_block_is_monospaced_on_a_panel() {
        let document = export("```\nfn main() {}\n```");
        let texts = drawn_texts(&document, 0);
        assert!(
            texts.iter().any(|drawn| drawn.font == "F5" && drawn.text.contains("fn main")),
            "code uses the monospaced font"
        );
        let panels = filled_rects(&document, 0);
        assert!(
            panels.iter().any(|(color, ..)| same_color(
                (color.red, color.green, color.blue),
                PdfColors::light().code_background
            )),
            "the code block has its own panel"
        );
    }

    #[test]
    fn list_items_are_indented_behind_their_marker() {
        let document = export("- one\n- two\n\n1. three");
        let texts = drawn_texts(&document, 0);
        let bullet = texts.iter().find(|drawn| drawn.text.contains("one")).expect("the first item is drawn");
        assert!(bullet.text.starts_with('\u{2022}'), "a bullet starts the item");
        assert!(
            bullet.x > PageMargins::Default.points() + 10.0,
            "an item is indented past the margin, not at {}",
            bullet.x
        );
        let ordered = texts.iter().find(|drawn| drawn.text.contains("three")).expect("the ordered item is drawn");
        assert!(ordered.text.starts_with("1."), "an ordered item says its number");
    }

    #[test]
    fn a_heading_is_bolder_and_larger_than_a_paragraph() {
        let document = export("# Title\n\nBody text.");
        let texts = drawn_texts(&document, 0);
        let heading = texts.iter().find(|drawn| drawn.text.contains("Title")).expect("the heading is drawn");
        let body = texts.iter().find(|drawn| drawn.text.contains("Body")).expect("the paragraph is drawn");
        assert!(heading.size > body.size * 1.5);
        assert_eq!(heading.font, "F2", "a heading is bold");
        assert!(same_color(heading.color, PdfColors::light().heading));
        assert!(heading.y > body.y, "the heading is above the paragraph");
    }

    #[test]
    fn colours_can_be_overridden() {
        let colors = PdfColors {
            text: Rgb::new(0.8, 0.1, 0.1),
            page_background: Rgb::new(0.9, 0.95, 1.0),
            ..PdfColors::light()
        };
        let options = PdfExportOptions { colors, ..PdfExportOptions::default() };
        let document = export_with("Body text", &options);
        let body = drawn_texts(&document, 0)
            .into_iter()
            .find(|drawn| drawn.text.contains("Body"))
            .expect("the paragraph is drawn");
        assert!(same_color(body.color, options.colors.text));
        let paper = filled_rects(&document, 0)
            .into_iter()
            .find(|(_, x, y, width, height)| *x == 0.0 && *y == 0.0 && *width > 300.0 && *height > 500.0)
            .expect("the page has a background");
        assert!(same_color((paper.0.red, paper.0.green, paper.0.blue), options.colors.page_background));
    }

    #[test]
    fn a_quote_gets_a_bar_and_a_rule_a_line() {
        let document = export("> quoted\n\n---\n\nAfter.");
        let texts = drawn_texts(&document, 0);
        let quote = texts.iter().find(|drawn| drawn.text.contains("quoted")).expect("the quote is drawn");
        assert!(quote.x > PageMargins::Default.points() + 5.0, "a quote is indented past the margin");
        let bars = strokes(&document, 0);
        assert!(
            bars.iter().any(|(from, to)| from.0 == to.0 && (to.1 - from.1).abs() > 1.0),
            "the quote has a vertical bar"
        );
        assert!(
            bars.iter().any(|(from, to)| from.1 == to.1 && (to.0 - from.0).abs() > 100.0),
            "the horizontal rule is a long line"
        );
    }
}
