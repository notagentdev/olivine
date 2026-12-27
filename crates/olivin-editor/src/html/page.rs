//! A block of HTML drawn as a browser draws it: blocks and lines, lists with
//! their markers, tables with `rowspan` and `colspan`, pictures, `<details>` that
//! fold, and the CSS of `style` and of the old attributes.
//!
//! The block is read into a tree once ([`super::dom`]); [`Page::layout`] lays it
//! out for a width into a list of things to paint, again only when the width,
//! the theme, a `<details>`, a picture or an embed changed. The first line of the
//! block owns the height of the page and paints it; the other lines take no room.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    App, BorderStyle, Bounds, Corners, Edges, FontStyle, FontWeight, Hsla, ImgResourceLoader, MouseButton, Pixels,
    Point, Resource, ShapedLine, SharedString, Size, StrikethroughStyle, TextAlign, TextRun, TransformationMatrix,
    UnderlineStyle, Window, WindowTextSystem, fill, point, px, quad, size,
};
use olivin_core::{Link, LinkKind};
use olivin_ui::{IconName, RADIUS_S};

use super::css::{self, Length};
use super::dom::{Element, Node};
use crate::blocks::embed::{self, Embed, WebPicture};
use crate::blocks::{Answer, Space};
use crate::layout::Style;
use crate::{EditorEvent, blocks};

/// A width no line reaches: content laid out at it is as wide as it wants.
const ENDLESS: f32 = 1.0e7;
/// How wide the triangle of a `<details>` and its gap are.
const TRIANGLE: f32 = 18.;
/// The space between a list marker and the text of its item.
const MARKER_GAP: f32 = 6.;

/// What the open/closed state of the `<details>` of a block and the sizes of its
/// pictures are: kept while the note is open, through edits that read the block again.
#[derive(Default)]
pub(crate) struct Shared {
    /// Whether each `<details>`, in the order of the block, is open; `None` until a click turns it.
    opens: RefCell<Vec<Option<bool>>>,
    /// The frame of the last click that turned one: a click is told more than once.
    toggled: Cell<u64>,
    /// The size of every picture that loaded, by its `src`.
    sizes: RefCell<HashMap<String, Size<Pixels>>>,
}

/// A block of HTML drawn as a page.
pub(crate) struct Page {
    nodes: Vec<Node>,
    shared: std::rc::Rc<Shared>,
    built: RefCell<Option<Built>>,
}

/// The page laid out for one width.
struct Built {
    key: Key,
    height: Pixels,
    items: Vec<Item>,
    targets: Vec<(Bounds<Pixels>, Target)>,
}

/// What a page is laid out from besides its tree.
#[derive(Clone, PartialEq)]
struct Key {
    width: Pixels,
    font_size: Pixels,
    line_height: Pixels,
    font: gpui::Font,
    code_font: SharedString,
    colours: [Hsla; 8],
    opens: Vec<bool>,
    sizes: usize,
    embeds: u64,
}

/// A box as it is painted: its place, its background and its four sides.
#[cfg(test)]
pub(crate) type PaintedBox = (Bounds<Pixels>, Option<Hsla>, [(Pixels, Hsla); 4]);

/// One thing a page paints, from the top left corner of the page.
enum Item {
    Nothing,
    Quad {
        bounds: Bounds<Pixels>,
        background: Option<Hsla>,
        sides: [(Pixels, Hsla); 4],
        radius: Pixels,
        dashed: bool,
    },
    Text {
        origin: Point<Pixels>,
        line: Box<ShapedLine>,
        height: Pixels,
        #[cfg(test)]
        colour: Hsla,
    },
    Picture {
        bounds: Bounds<Pixels>,
        picture: Picture,
        radius: Pixels,
    },
    Triangle {
        bounds: Bounds<Pixels>,
        open: bool,
        colour: Hsla,
    },
}

/// Where a picture comes from.
#[derive(Clone)]
enum Picture {
    File {
        path: PathBuf,
        src: String,
    },
    Bytes {
        image: Arc<gpui::Image>,
        src: String,
    },
    /// No picture: its box, with the reason or the text it stands for.
    Missing,
}

/// What a click on a place of the page does.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    Toggle(usize),
    Link(String),
}

impl Page {
    /// The page of the block whose source is `source`.
    pub(crate) fn new(source: &str, shared: std::rc::Rc<Shared>) -> Self {
        let nodes = super::dom::parse(source);
        let mut found = Vec::new();
        each_details(&nodes, &mut |element| found.push(element.get("open").is_some()));
        {
            let mut opens = shared.opens.borrow_mut();
            opens.resize(found.len(), None);
        }
        Self { nodes, shared, built: RefCell::new(None) }
    }

    /// Whether each `<details>` is open now.
    fn opens(&self) -> Vec<bool> {
        let mut defaults = Vec::new();
        each_details(&self.nodes, &mut |element| defaults.push(element.get("open").is_some()));
        let opens = self.shared.opens.borrow();
        defaults.iter().enumerate().map(|(index, open)| opens.get(index).copied().flatten().unwrap_or(*open)).collect()
    }

    /// Lays the page out for the space of its line, when anything it is drawn
    /// from changed, and gives its height.
    pub(crate) fn layout(&self, space: &Space<'_>, embeds: &embed::State, text_system: &WindowTextSystem) -> Pixels {
        let style = space.style;
        let key = Key {
            width: space.width,
            font_size: space.font_size,
            line_height: space.line_height,
            font: style.font.clone(),
            code_font: style.code_font.clone(),
            colours: [
                style.color,
                style.muted,
                style.faint,
                style.accent,
                style.accent_text,
                style.surface,
                style.highlight,
                style.border,
            ],
            opens: self.opens(),
            sizes: self.shared.sizes.borrow().len(),
            embeds: embeds.revision(),
        };
        if let Some(built) = self.built.borrow().as_ref().filter(|built| built.key == key) {
            return built.height;
        }
        let size = f32::from(space.font_size);
        let root = Look {
            colour: style.color,
            size,
            weight: 400.,
            italic: false,
            family: None,
            underline: false,
            strike: false,
            align: TextAlign::Left,
            white: White::Normal,
            line: f32::from(space.line_height) / size.max(1.),
            letter: 0.,
            opacity: 1.,
            link: None,
            highlight: None,
            shift: 0.,
            list: None,
            depth: 0,
        };
        let sizes = self.shared.sizes.borrow().clone();
        let opens = key.opens.clone();
        let mut cx = Ctx {
            text_system,
            style,
            embeds,
            sizes: &sizes,
            root: size,
            items: Vec::new(),
            targets: Vec::new(),
            measuring: 0,
            details: Vec::new(),
            opens: &opens,
            counters: Vec::new(),
            measured: HashMap::new(),
        };
        each_details(&self.nodes, &mut |element| cx.details.push(element as *const Element));
        let out = cx.flow(&self.nodes, &root, 0., 0., f32::from(space.width), true);
        let height = px(out.height.max(0.));
        let built = Built { key, height, items: cx.items, targets: cx.targets };
        *self.built.borrow_mut() = Some(built);
        height
    }

    /// Paints the page into `bounds`, the space its first line owns.
    pub(crate) fn paint(&self, bounds: Bounds<Pixels>, style: &Style, window: &mut Window, cx: &mut App) {
        let guard = self.built.borrow();
        let Some(built) = guard.as_ref() else { return };
        let origin = bounds.origin;
        let mut learned = Vec::new();
        let mask = window.content_mask().bounds;
        let shown = |top: Pixels, height: Pixels| {
            let top = origin.y + top;
            top <= mask.bottom() && top + height >= mask.top()
        };
        for item in &built.items {
            match item {
                // A long table paints only the part on screen.
                Item::Quad { bounds, .. } | Item::Picture { bounds, .. } | Item::Triangle { bounds, .. }
                    if !shown(bounds.top(), bounds.size.height) => {}
                Item::Text { origin: at, height, .. } if !shown(at.y, *height) => {}
                Item::Nothing => {}
                Item::Quad { bounds, background, sides, radius, dashed } => {
                    paint_quad(window, whole(offset(*bounds, origin)), *background, sides, *radius, *dashed);
                }
                Item::Text { origin: at, line, height, .. } => {
                    if let Err(error) = line.paint(point(origin.x + at.x, origin.y + at.y), *height, window, cx) {
                        eprintln!("olivin-editor: cannot paint a line of HTML: {error}");
                    }
                }
                Item::Picture { bounds, picture, radius } => {
                    let place = offset(*bounds, origin);
                    match picture {
                        Picture::File { path, src } => {
                            let resource = Resource::Path(Arc::from(path.as_path()));
                            match window.use_asset::<ImgResourceLoader>(&resource, cx) {
                                Some(Ok(data)) => {
                                    let own = data.size(0);
                                    learned.push((src.clone(), size(px(own.width.0 as f32), px(own.height.0 as f32))));
                                    let _ = window.paint_image(place, Corners::all(*radius), data, 0, false);
                                }
                                _ => window.paint_quad(fill(place, style.surface).corner_radii(*radius)),
                            }
                        }
                        Picture::Bytes { image, src } => match image.clone().use_render_image(window, cx) {
                            Some(data) => {
                                let own = data.size(0);
                                learned.push((src.clone(), size(px(own.width.0 as f32), px(own.height.0 as f32))));
                                let _ = window.paint_image(place, Corners::all(*radius), data, 0, false);
                            }
                            None => window.paint_quad(fill(place, style.surface).corner_radii(*radius)),
                        },
                        Picture::Missing => window.paint_quad(fill(place, style.surface).corner_radii(*radius)),
                    }
                }
                Item::Triangle { bounds, open, colour } => {
                    let icon = if *open { IconName::ChevronDown } else { IconName::ChevronRight };
                    let place = offset(*bounds, origin);
                    if let Err(error) =
                        window.paint_svg(place, icon.path().into(), TransformationMatrix::unit(), *colour, cx)
                    {
                        eprintln!("olivin-editor: cannot paint the mark of a details: {error}");
                    }
                }
            }
        }
        drop(guard);
        let mut changed = false;
        {
            let mut sizes = self.shared.sizes.borrow_mut();
            for (src, found) in learned {
                if found.width > px(0.) && sizes.get(&src) != Some(&found) {
                    sizes.insert(src, found);
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify(window.current_view());
        }
    }

    /// What a click at `position` on the page in `bounds` does: a summary turns its
    /// `<details>`, a link opens. `None` for a click on nothing of the page's own.
    pub(crate) fn click(
        &self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        button: MouseButton,
        frame: u64,
    ) -> Option<Answer> {
        if button != MouseButton::Left || !bounds.contains(&position) {
            return None;
        }
        let built = self.built.borrow();
        let local = point(position.x - bounds.left(), position.y - bounds.top());
        let target = built.as_ref()?.targets.iter().rev().find(|(place, _)| place.contains(&local))?.1.clone();
        drop(built);
        match target {
            Target::Toggle(index) => {
                if self.shared.toggled.get() != frame {
                    self.shared.toggled.set(frame);
                    let now = self.opens().get(index).copied().unwrap_or(false);
                    if let Some(open) = self.shared.opens.borrow_mut().get_mut(index) {
                        *open = Some(!now);
                    }
                }
                Some(Answer::Repaint)
            }
            Target::Link(href) if embed::is_web(&href) || href.starts_with("mailto:") => {
                Some(Answer::Event(EditorEvent::OpenUrl(href)))
            }
            Target::Link(href) => Some(Answer::Event(EditorEvent::OpenLink(Link {
                kind: LinkKind::Markdown,
                target: href,
                heading: None,
                alias: None,
                embed: false,
                range: 0..0,
            }))),
        }
    }

    #[cfg(test)]
    pub(crate) fn height(&self) -> Option<Pixels> {
        self.built.borrow().as_ref().map(|built| built.height)
    }

    /// The texts the page paints, with where they stand.
    #[cfg(test)]
    pub(crate) fn texts(&self) -> Vec<(Point<Pixels>, String, Hsla)> {
        let built = self.built.borrow();
        let Some(built) = built.as_ref() else { return Vec::new() };
        built
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { origin, line, colour, .. } => Some((*origin, line.text.to_string(), *colour)),
                _ => None,
            })
            .collect()
    }

    /// The boxes of the page that have a background, with it.
    #[cfg(test)]
    pub(crate) fn boxes(&self) -> Vec<PaintedBox> {
        let built = self.built.borrow();
        let Some(built) = built.as_ref() else { return Vec::new() };
        built
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Quad { bounds, background, sides, .. } => Some((*bounds, *background, *sides)),
                _ => None,
            })
            .collect()
    }

    /// The pictures of the page, where they stand.
    #[cfg(test)]
    pub(crate) fn pictures(&self) -> Vec<Bounds<Pixels>> {
        let built = self.built.borrow();
        let Some(built) = built.as_ref() else { return Vec::new() };
        built
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Picture { bounds, .. } => Some(*bounds),
                _ => None,
            })
            .collect()
    }

    /// Where the summary of each `<details>` can be clicked.
    #[cfg(test)]
    pub(crate) fn toggles(&self) -> Vec<Bounds<Pixels>> {
        let built = self.built.borrow();
        let Some(built) = built.as_ref() else { return Vec::new() };
        built
            .targets
            .iter()
            .filter_map(|(bounds, target)| matches!(target, Target::Toggle(_)).then_some(*bounds))
            .collect()
    }
}

fn offset(bounds: Bounds<Pixels>, origin: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::new(point(origin.x + bounds.left(), origin.y + bounds.top()), bounds.size)
}

/// `bounds` on whole pixels.
fn whole(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::from_corners(bounds.origin.map(|at| at.round()), bounds.bottom_right().map(|at| at.round()))
}

fn paint_quad(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    background: Option<Hsla>,
    sides: &[(Pixels, Hsla); 4],
    radius: Pixels,
    dashed: bool,
) {
    let [(top, top_colour), (right, _), (bottom, _), (left, _)] = *sides;
    let same = sides.iter().all(|(width, colour)| *width == top && *colour == top_colour);
    let style = if dashed { BorderStyle::Dashed } else { BorderStyle::Solid };
    if same || radius > px(0.) {
        let colour = sides.iter().find(|(width, _)| *width > px(0.)).map_or(top_colour, |(_, colour)| *colour);
        let widths = Edges { top, right, bottom, left };
        window.paint_quad(quad(bounds, radius, background.unwrap_or(Hsla::transparent_black()), widths, colour, style));
        return;
    }
    if let Some(background) = background {
        window.paint_quad(fill(bounds, background));
    }
    let [(_, _), (_, right_colour), (_, bottom_colour), (_, left_colour)] = *sides;
    let (x, y, w, h) = (bounds.left(), bounds.top(), bounds.size.width, bounds.size.height);
    for (place, colour) in [
        (Bounds::new(point(x, y), size(w, top)), top_colour),
        (Bounds::new(point(x + w - right, y), size(right, h)), right_colour),
        (Bounds::new(point(x, y + h - bottom), size(w, bottom)), bottom_colour),
        (Bounds::new(point(x, y), size(left, h)), left_colour),
    ] {
        if place.size.width > px(0.) && place.size.height > px(0.) {
            window.paint_quad(fill(place, colour));
        }
    }
}

/// Every `<details>` of a tree, in document order.
fn each_details<'a>(nodes: &'a [Node], visit: &mut impl FnMut(&'a Element)) {
    for node in nodes {
        if let Node::Element(element) = node {
            if element.name == "details" {
                visit(element);
            }
            each_details(&element.children, visit);
        }
    }
}

/// The largest text in pixels: every glyph is drawn as a picture of its size.
const LARGEST: f32 = 1024.;

/// How the white space of a text is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum White {
    Normal,
    Nowrap,
    Pre,
    PreWrap,
    PreLine,
}

/// The style an element passes to what it holds.
#[derive(Clone, Debug)]
struct Look {
    colour: Hsla,
    size: f32,
    weight: f32,
    italic: bool,
    /// A family of its own, or the code font (`Some("")` is never written).
    family: Option<SharedString>,
    underline: bool,
    strike: bool,
    align: TextAlign,
    white: White,
    /// The height of a line, as a multiple of the size.
    line: f32,
    letter: f32,
    opacity: f32,
    link: Option<String>,
    highlight: Option<Hsla>,
    /// How far the text is raised, for `sup`, `sub` and `vertical-align`.
    shift: f32,
    /// The `list-style-type` the items take.
    list: Option<String>,
    /// How deep in lists of bullets the element stands.
    depth: usize,
}

impl Look {
    fn line_px(&self) -> f32 {
        self.size * self.line
    }

    fn fade(&self, colour: Hsla) -> Hsla {
        Hsla { a: colour.a * self.opacity, ..colour }
    }
}

/// Where a cell puts its content when it is taller than it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Valign {
    Top,
    Middle,
    Bottom,
}

/// How an element is laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Display {
    Block,
    Inline,
    ListItem,
    None,
}

/// The box an element draws: what is not passed to its children.
#[derive(Clone, Debug)]
struct Boxed {
    display: Display,
    background: Option<Hsla>,
    margin: [Length; 4],
    padding: [Length; 4],
    border: [(f32, Hsla); 4],
    dashed: bool,
    radius: f32,
    width: Option<Length>,
    height: Option<Length>,
    max_width: Option<Length>,
    valign: Valign,
    float: Option<bool>,
}

/// What a flow of blocks and lines gives back.
#[derive(Clone, Copy, Debug, Default)]
struct Out {
    height: f32,
    /// How wide its content is, from its left edge.
    extent: f32,
    /// Where the first line of text sits, from its top.
    baseline: Option<f32>,
}

/// A counter of a list: the number of its next item, and the way it counts.
struct Counter {
    next: i64,
    step: i64,
    ordered: bool,
}

/// What is laid out at the moment.
struct Ctx<'a> {
    text_system: &'a WindowTextSystem,
    style: &'a Style,
    embeds: &'a embed::State,
    sizes: &'a HashMap<String, Size<Pixels>>,
    root: f32,
    items: Vec<Item>,
    targets: Vec<(Bounds<Pixels>, Target)>,
    /// More than zero while content is only measured: nothing is painted.
    measuring: usize,
    details: Vec<*const Element>,
    opens: &'a [bool],
    counters: Vec<Counter>,
    /// The cells measured so far, by the width they were given.
    measured: HashMap<(*const Element, u32), Out>,
}

/// A piece of the lines of a block: a word, a space, a break or a picture.
enum Frag {
    Word(String, Look),
    Space(String, Look, bool),
    Break,
    Picture { src: String, size: Size<Pixels>, look: Look, float: Option<bool> },
}

/// A piece placed on a line.
struct Placed {
    x: f32,
    width: f32,
    above: f32,
    below: f32,
    what: Shown,
}

enum Shown {
    Text(Box<ShapedLine>, Look),
    Picture(String, Size<Pixels>, Look),
}

fn block_tag(name: &str) -> bool {
    matches!(
        name,
        "div"
            | "p"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "blockquote"
            | "pre"
            | "figure"
            | "figcaption"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "aside"
            | "address"
            | "details"
            | "summary"
            | "center"
            | "hr"
            | "table"
            | "caption"
            | "form"
            | "fieldset"
            | "legend"
            | "html"
            | "body"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "td"
            | "th"
    )
}

/// Runs one level of a tree, on more stack when little is left: a page may nest as deep as [`super::dom`] lets it, and
/// the main thread of Windows has 1 MiB.
fn deep<T>(level: impl FnOnce() -> T) -> T {
    stacker::maybe_grow(256 * 1024, 4 * 1024 * 1024, level)
}

/// Whether a block stands somewhere inside an inline element.
fn holds_block(element: &Element) -> bool {
    element.children.iter().any(|node| match node {
        Node::Element(child) => block_tag(&child.name) || holds_block(child),
        Node::Text(_) => false,
    })
}

fn heading(name: &str) -> Option<u8> {
    name.strip_prefix('h')?.parse::<u8>().ok().filter(|level| (1..=6).contains(level))
}

impl Ctx<'_> {
    fn painting(&self) -> bool {
        self.measuring == 0
    }

    fn push(&mut self, item: Item) {
        if self.painting() {
            self.items.push(item);
        }
    }

    fn target(&mut self, bounds: Bounds<Pixels>, target: Target) {
        if self.painting() {
            self.targets.push((bounds, target));
        }
    }

    /// The style and the box of `element` inside `parent`.
    fn style_of(&self, element: &Element, parent: &Look, container: f32) -> (Look, Boxed) {
        let mut look = parent.clone();
        look.shift = 0.;
        let name = element.name.as_str();
        let mut boxed = Boxed {
            display: if name == "li" {
                Display::ListItem
            } else if block_tag(name) {
                Display::Block
            } else {
                Display::Inline
            },
            background: None,
            margin: [Length::Px(0.); 4],
            padding: [Length::Px(0.); 4],
            border: [(0., self.style.border); 4],
            dashed: false,
            radius: 0.,
            width: None,
            height: None,
            max_width: None,
            valign: Valign::Middle,
            float: None,
        };
        let em = |value: f32| Length::Em(value);
        let block_margin = |boxed: &mut Boxed, value: f32| {
            boxed.margin[0] = em(value);
            boxed.margin[2] = em(value);
        };
        // What a browser gives each element before any CSS.
        match name {
            "b" | "strong" | "th" => look.weight = 700.,
            "i" | "em" | "cite" | "var" | "dfn" | "address" => look.italic = true,
            "u" | "ins" => look.underline = true,
            "s" | "del" | "strike" => look.strike = true,
            "code" | "kbd" | "samp" | "tt" => {
                look.family = Some(self.style.code_font.clone());
                look.size *= blocks::CODE_SCALE;
                look.line = parent.line_px() / look.size.max(1.);
                look.highlight = Some(self.style.surface);
            }
            "mark" => look.highlight = Some(self.style.highlight),
            "small" => look.size *= 0.8,
            "big" => look.size *= 1.2,
            "sub" | "sup" => {
                look.size *= 0.8;
                look.line = parent.line_px() / look.size.max(1.);
                look.shift = if name == "sup" { parent.size * 0.35 } else { -parent.size * 0.2 };
            }
            "a" => {
                if let Some(href) = element.get("href").map(str::trim).filter(|href| {
                    let lower = href.to_ascii_lowercase();
                    !href.is_empty() && !lower.starts_with("javascript:") && !lower.starts_with("data:")
                }) {
                    look.link = Some(href.to_owned());
                    look.colour = self.style.accent_text;
                    look.underline = true;
                }
            }
            "p" | "dl" | "pre" => block_margin(&mut boxed, 1.),
            "ul" | "ol" => {
                if parent.depth == 0 && parent.list.is_none() {
                    block_margin(&mut boxed, 1.);
                }
                boxed.padding[3] = Length::Px(f32::from(blocks::list::INDENT) + parent.size * 0.5);
            }
            "dd" => boxed.margin[3] = Length::Em(2.5),
            "figure" => boxed.margin = [em(1.), em(2.5), em(1.), em(2.5)],
            "blockquote" => {
                block_margin(&mut boxed, 1.);
                boxed.padding[3] = Length::Px(f32::from(blocks::quote::INDENT));
                boxed.border[3] = (blocks::quote::BAR, self.style.accent);
                look.colour = self.style.muted;
            }
            "center" => look.align = TextAlign::Center,
            "hr" => {
                block_margin(&mut boxed, 0.5);
                boxed.border[0] = (1., self.style.border);
            }
            "caption" => look.align = TextAlign::Center,
            "summary" => boxed.padding[3] = Length::Px(TRIANGLE),
            _ => {}
        }
        if name == "pre" {
            look.family = Some(self.style.code_font.clone());
            look.size *= blocks::CODE_SCALE;
            look.white = White::Pre;
            boxed.background = Some(self.style.surface);
            boxed.padding = [Length::Px(8.), Length::Px(12.), Length::Px(8.), Length::Px(12.)];
            boxed.radius = f32::from(RADIUS_S);
        }
        if let Some(level) = heading(name) {
            let (font, line) = blocks::metrics(olivin_markdown::syntax::LineKind::Heading(level), px(parent.size));
            look.size = f32::from(font);
            look.line = f32::from(line) / look.size.max(1.);
            look.weight = 700.;
            let margin = [0.67, 0.83, 1., 1.33, 1.67, 2.33].get(usize::from(level) - 1).copied().unwrap_or(1.);
            boxed.margin[0] = Length::Em(margin * 0.5);
            boxed.margin[2] = Length::Em(margin * 0.5);
        }
        if matches!(name, "ul" | "ol") {
            look.depth = parent.depth + usize::from(name == "ul");
        }
        self.attributes(element, &mut look, &mut boxed, parent);
        if let Some(style) = element.get("style") {
            for (property, value) in css::declarations(style) {
                self.declaration(&property, &value, &mut look, &mut boxed, parent, container);
            }
        }
        look.size = look.size.clamp(1., LARGEST);
        (look, boxed)
    }

    /// The old attributes of HTML that set a look: `align`, `valign`, `bgcolor`,
    /// `color`, `size`, `face`, `width`, `height`, `border`, `type`.
    fn attributes(&self, element: &Element, look: &mut Look, boxed: &mut Boxed, parent: &Look) {
        let name = element.name.as_str();
        if let Some(align) = element.get("align") {
            match align.trim().to_ascii_lowercase().as_str() {
                "center" | "middle" if name == "img" => boxed.valign = Valign::Middle,
                "left" if name == "img" => boxed.float = Some(false),
                "right" if name == "img" => boxed.float = Some(true),
                "center" | "middle" => look.align = TextAlign::Center,
                "right" => look.align = TextAlign::Right,
                "left" | "justify" => look.align = TextAlign::Left,
                _ => {}
            }
        }
        if let Some(valign) = element.get("valign") {
            boxed.valign = valign_of(valign).unwrap_or(boxed.valign);
        }
        if let Some(colour) = element.get("bgcolor").and_then(css::colour) {
            boxed.background = Some(colour);
        }
        if name == "font" {
            if let Some(colour) = element.get("color").and_then(css::colour) {
                look.colour = colour;
            }
            if let Some(size) = element.get("size") {
                look.size = font_size_attribute(size, parent.size, self.root);
            }
            if let Some(face) = element.get("face") {
                look.family = self.family(face).or(look.family.take());
            }
        }
        if name == "basefont"
            && let Some(size) = element.get("size")
        {
            look.size = font_size_attribute(size, parent.size, self.root);
        }
        if let Some(width) = element.get("width").and_then(css::length) {
            boxed.width = Some(width);
        }
        if let Some(height) = element.get("height").and_then(css::length) {
            boxed.height = Some(height);
        }
        if matches!(name, "img" | "table")
            && let Some(border) = element.get("border").and_then(css::length)
        {
            let width = border.px(parent.size, self.root, 0.).unwrap_or(0.);
            boxed.border = [(width, self.style.border); 4];
        }
        if let Some(kind) = element.get("type").filter(|_| matches!(name, "ul" | "ol" | "li")) {
            look.list = list_type_attribute(kind);
        }
        if name == "img" {
            if let Some(space) = element.get("hspace").and_then(css::length) {
                boxed.margin[1] = space;
                boxed.margin[3] = space;
            }
            if let Some(space) = element.get("vspace").and_then(css::length) {
                boxed.margin[0] = space;
                boxed.margin[2] = space;
            }
        }
    }

    /// A family of `font-family` or `face`: the code font for `monospace`, the
    /// text font for the other generic names.
    fn family(&self, value: &str) -> Option<SharedString> {
        let first = value.split(',').next()?.trim().trim_matches(['"', '\'']).trim();
        match first.to_ascii_lowercase().as_str() {
            "" => None,
            "monospace" | "ui-monospace" => Some(self.style.code_font.clone()),
            "serif" | "sans-serif" | "system-ui" | "cursive" | "fantasy" | "ui-sans-serif" | "ui-serif" | "inherit"
            | "initial" => Some(self.style.font.family.clone()),
            _ => Some(SharedString::from(first.to_owned())),
        }
    }

    /// One declaration of CSS; a property outside the list is left out.
    fn declaration(
        &self,
        property: &str,
        value: &str,
        look: &mut Look,
        boxed: &mut Boxed,
        parent: &Look,
        container: f32,
    ) {
        let lower = value.trim().to_ascii_lowercase();
        let colour = |value: &str| {
            if value.trim().eq_ignore_ascii_case("currentcolor") { Some(look.colour) } else { css::colour(value) }
        };
        match property {
            "color" => {
                if let Some(found) = colour(value) {
                    look.colour = found;
                }
            }
            "background-color" => {
                if let Some(found) = colour(value) {
                    boxed.background = Some(found);
                    if boxed.display == Display::Inline {
                        look.highlight = Some(found);
                    }
                }
            }
            "background" => {
                if let Some(found) = css::split_outside_parens(value).into_iter().find_map(colour) {
                    boxed.background = Some(found);
                    if boxed.display == Display::Inline {
                        look.highlight = Some(found);
                    }
                }
            }
            "font-size" => {
                let size = match lower.as_str() {
                    "xx-small" => Some(self.root * 0.5625),
                    "x-small" => Some(self.root * 0.625),
                    "small" => Some(self.root * 0.8125),
                    "medium" => Some(self.root),
                    "large" => Some(self.root * 1.125),
                    "x-large" => Some(self.root * 1.5),
                    "xx-large" => Some(self.root * 2.),
                    "xxx-large" => Some(self.root * 3.),
                    "smaller" => Some(parent.size / 1.2),
                    "larger" => Some(parent.size * 1.2),
                    _ => css::length(value).and_then(|length| length.px(parent.size, self.root, parent.size)),
                };
                if let Some(size) = size.filter(|size| *size > 0.) {
                    // The height of a line stays the multiple it was.
                    look.size = size;
                }
            }
            "font-weight" => {
                look.weight = match lower.as_str() {
                    "normal" => 400.,
                    "bold" => 700.,
                    "bolder" => (parent.weight + 300.).min(900.),
                    "lighter" => (parent.weight - 300.).max(100.),
                    _ => {
                        lower.parse::<f32>().ok().filter(|weight| (1. ..=1000.).contains(weight)).unwrap_or(look.weight)
                    }
                }
            }
            "font-style" => look.italic = lower.starts_with("italic") || lower.starts_with("oblique"),
            "font-family" => look.family = self.family(value).or(look.family.take()),
            "text-decoration" | "text-decoration-line" => {
                if lower.contains("none") {
                    look.underline = false;
                    look.strike = false;
                }
                if lower.contains("underline") {
                    look.underline = true;
                }
                if lower.contains("line-through") {
                    look.strike = true;
                }
            }
            "text-align" => {
                look.align = match lower.as_str() {
                    "center" => TextAlign::Center,
                    "right" | "end" => TextAlign::Right,
                    "left" | "start" | "justify" => TextAlign::Left,
                    _ => look.align,
                }
            }
            "vertical-align" => match lower.as_str() {
                "super" => look.shift = parent.size * 0.35,
                "sub" => look.shift = -parent.size * 0.2,
                "baseline" => {
                    look.shift = 0.;
                    boxed.valign = Valign::Top;
                }
                other => {
                    if let Some(valign) = valign_of(other) {
                        boxed.valign = valign;
                    } else if let Some(length) =
                        css::length(other).and_then(|length| length.px(parent.size, self.root, look.line_px()))
                    {
                        look.shift = length;
                    }
                }
            },
            "width" => boxed.width = css::length(value),
            "height" => boxed.height = css::length(value),
            "max-width" => boxed.max_width = css::length(value).filter(|length| *length != Length::Auto),
            "margin" => {
                if let Some(sides) = css::sides(value) {
                    boxed.margin = sides;
                }
            }
            "margin-top" | "margin-right" | "margin-bottom" | "margin-left" => {
                let slot = side(property).and_then(|side| boxed.margin.get_mut(side));
                if let (Some(length), Some(slot)) = (css::length(value), slot) {
                    *slot = length;
                }
            }
            "padding" => {
                if let Some(sides) = css::sides(value) {
                    boxed.padding = sides;
                }
            }
            "padding-top" | "padding-right" | "padding-bottom" | "padding-left" => {
                let slot = side(property).and_then(|side| boxed.padding.get_mut(side));
                if let (Some(length), Some(slot)) = (css::length(value), slot) {
                    *slot = length;
                }
            }
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
                if let Some((width, drawn, found)) = css::border(value) {
                    let sides: Vec<usize> = side(property).map_or_else(|| vec![0, 1, 2, 3], |side| vec![side]);
                    for at in sides {
                        if let Some(slot) = boxed.border.get_mut(at) {
                            let width = match (drawn, width) {
                                (Some(false), _) => 0.,
                                (_, Some(width)) => width.px(look.size, self.root, container).unwrap_or(0.),
                                (Some(true), None) => 3.,
                                (None, None) => slot.0,
                            };
                            *slot = (width, found.unwrap_or(look.colour));
                        }
                    }
                    boxed.dashed = lower.contains("dashed") || lower.contains("dotted");
                }
            }
            "border-width" => {
                if let Some(sides) = css::sides(value) {
                    for (slot, length) in boxed.border.iter_mut().zip(sides) {
                        slot.0 = length.px(look.size, self.root, container).unwrap_or(0.);
                    }
                }
            }
            "border-color" => {
                let colours: Vec<Hsla> = css::split_outside_parens(value).into_iter().filter_map(colour).collect();
                let pick = |at: usize| match colours.as_slice() {
                    [all] => Some(*all),
                    [block, inline] => Some(if at.is_multiple_of(2) { *block } else { *inline }),
                    [top, inline, bottom] => Some(match at {
                        0 => *top,
                        2 => *bottom,
                        _ => *inline,
                    }),
                    [top, right, bottom, left] => [*top, *right, *bottom, *left].get(at).copied(),
                    _ => None,
                };
                for (at, slot) in boxed.border.iter_mut().enumerate() {
                    if let Some(found) = pick(at) {
                        slot.1 = found;
                    }
                }
            }
            "border-style" => {
                let none = lower.split_whitespace().all(|word| matches!(word, "none" | "hidden"));
                for slot in &mut boxed.border {
                    if none {
                        slot.0 = 0.;
                    } else if slot.0 == 0. {
                        slot.0 = 3.;
                    }
                }
                boxed.dashed = lower.contains("dashed") || lower.contains("dotted");
            }
            "border-radius" => {
                if let Some(length) = css::length(value.split_whitespace().next().unwrap_or_default()) {
                    boxed.radius = length.px(look.size, self.root, container).unwrap_or(0.);
                }
            }
            "opacity" => {
                let found = match lower.strip_suffix('%') {
                    Some(percent) => percent.trim().parse::<f32>().ok().map(|percent| percent / 100.),
                    None => lower.parse::<f32>().ok(),
                };
                if let Some(found) = found.filter(|found| found.is_finite()) {
                    look.opacity = parent.opacity * found.clamp(0., 1.);
                }
            }
            "display" => {
                boxed.display = match lower.as_str() {
                    "none" => Display::None,
                    "block" | "flex" | "grid" | "flow-root" | "table" | "inline-block" | "inline-flex" => {
                        Display::Block
                    }
                    "inline" => Display::Inline,
                    "list-item" => Display::ListItem,
                    _ => boxed.display,
                }
            }
            "white-space" => {
                look.white = match lower.as_str() {
                    "nowrap" => White::Nowrap,
                    "pre" => White::Pre,
                    "pre-wrap" | "break-spaces" => White::PreWrap,
                    "pre-line" => White::PreLine,
                    "normal" => White::Normal,
                    _ => look.white,
                }
            }
            "line-height" => {
                if lower == "normal" {
                    look.line = crate::layout::LINE_SPACING;
                } else if let Ok(factor) = lower.parse::<f32>() {
                    look.line = factor.max(0.);
                } else if let Some(found) =
                    css::length(value).and_then(|length| length.px(look.size, self.root, look.size * 100.))
                {
                    look.line = found / look.size.max(1.);
                }
            }
            "letter-spacing" => {
                look.letter = if lower == "normal" {
                    0.
                } else {
                    css::length(value)
                        .and_then(|length| length.px(look.size, self.root, look.size))
                        .unwrap_or(look.letter)
                }
            }
            "float" => {
                boxed.float = match lower.as_str() {
                    "left" => Some(false),
                    "right" => Some(true),
                    _ => None,
                }
            }
            "list-style-type" => look.list = Some(lower),
            "list-style" => {
                if let Some(kind) = lower.split_whitespace().find(|word| !matches!(*word, "inside" | "outside")) {
                    look.list = Some(kind.to_owned());
                }
            }
            _ => {}
        }
    }

    /// The font of a look.
    fn font(&self, look: &Look) -> gpui::Font {
        let mut font = self.style.font.clone();
        if let Some(family) = &look.family {
            font.family = family.clone();
        }
        font.weight = FontWeight(look.weight);
        font.style = if look.italic { FontStyle::Italic } else { FontStyle::Normal };
        font
    }

    /// `text` shaped in `look`, with its letter spacing.
    fn shape(&self, text: &str, look: &Look) -> Box<ShapedLine> {
        let colour = look.fade(look.colour);
        let run = TextRun {
            len: text.len(),
            font: self.font(look),
            color: colour,
            background_color: look.highlight.map(|highlight| look.fade(highlight)),
            underline: look.underline.then_some(UnderlineStyle { thickness: px(1.), color: Some(colour), wavy: false }),
            strikethrough: look.strike.then_some(StrikethroughStyle { thickness: px(1.), color: Some(colour) }),
        };
        let mut line = self.text_system.shape_line(SharedString::from(text.to_owned()), px(look.size), &[run], None);
        if look.letter != 0. {
            let spacing = px(look.letter);
            *line = Arc::new(crate::math::fit_advances(&line, |_, _, width| Some(width + spacing)));
        }
        Box::new(line)
    }

    /// Lays out `nodes` as the content of a block at `x`, `y`, `width` wide.
    fn flow(&mut self, nodes: &[Node], look: &Look, x: f32, y: f32, width: f32, root: bool) -> Out {
        let nodes: Vec<&Node> = nodes.iter().collect();
        self.flow_of(&nodes, look, x, y, width, root)
    }

    /// The size of a cell laid out `width` wide, without painting it. Kept for the frame: a table in a cell is
    /// measured by every table around it, and each of them would measure it three times again.
    fn measure(&mut self, cell: &Element, look: &Look, width: f32) -> Out {
        let key = (cell as *const Element, width.to_bits());
        if let Some(known) = self.measured.get(&key) {
            return *known;
        }
        self.measuring += 1;
        let out = self.flow(&cell.children, look, 0., 0., width, false);
        self.measuring -= 1;
        self.measured.insert(key, out);
        out
    }

    fn flow_of(&mut self, nodes: &[&Node], look: &Look, x: f32, y: f32, width: f32, root: bool) -> Out {
        deep(|| self.flow_on(nodes, look, x, y, width, root))
    }

    fn flow_on(&mut self, nodes: &[&Node], look: &Look, x: f32, y: f32, width: f32, root: bool) -> Out {
        let mut out = Out::default();
        let mut cursor = y;
        // The bottom margin of the block above, collapsed with the next top margin.
        let mut margin: Option<f32> = None;
        let mut pending: Vec<&Node> = Vec::new();
        let mut floats: Vec<Floated> = Vec::new();
        let mut first = true;
        let count = nodes.len();
        for (index, node) in nodes.iter().copied().enumerate() {
            let element = match node {
                Node::Element(element) => element,
                Node::Text(_) => {
                    pending.push(node);
                    continue;
                }
            };
            let (child, boxed) = self.style_of(element, look, width);
            match boxed.display {
                Display::None => continue,
                // `<b>` or `<a>` around a table or a list is laid out as a block with its look.
                Display::Inline if !holds_block(element) => {
                    pending.push(node);
                    continue;
                }
                Display::Inline | Display::Block | Display::ListItem => {}
            }
            if !pending.is_empty() {
                if let Some(bottom) = margin.take() {
                    cursor += bottom;
                }
                let lines = self.lines(&pending, look, x, cursor, width, &mut floats);
                pending.clear();
                if lines.height > 0. || lines.extent > 0. {
                    out.baseline = out.baseline.or(lines.baseline.map(|baseline| baseline + cursor - y));
                    first = false;
                }
                cursor += lines.height;
                out.extent = out.extent.max(lines.extent);
            }
            // A block starts below the pictures that float beside the lines.
            let clear = floats.iter().map(|float| float.bottom).fold(cursor, f32::max);
            cursor = clear;
            let top = boxed.margin[0].px(child.size, self.root, width).unwrap_or(0.);
            let bottom = boxed.margin[2].px(child.size, self.root, width).unwrap_or(0.);
            let top = if root && first { 0. } else { top };
            cursor += margin.take().map_or(top, |above| above.max(top));
            let laid = self.block(element, &child, &boxed, x, cursor, width);
            out.baseline = out.baseline.or(laid.baseline.map(|baseline| baseline + cursor - y));
            cursor += laid.height;
            out.extent = out.extent.max(laid.extent);
            first = false;
            let last = root && index + 1 == count;
            margin = (!last).then_some(bottom);
        }
        if !pending.is_empty() {
            if let Some(bottom) = margin.take() {
                cursor += bottom;
            }
            let lines = self.lines(&pending, look, x, cursor, width, &mut floats);
            out.baseline = out.baseline.or(lines.baseline.map(|baseline| baseline + cursor - y));
            cursor += lines.height;
            out.extent = out.extent.max(lines.extent);
        }
        if !root && let Some(bottom) = margin {
            cursor += bottom;
        }
        cursor = floats.iter().map(|float| float.bottom).fold(cursor, f32::max);
        out.height = cursor - y;
        out
    }

    /// Lays out one block element with its box at `x`, `y` in a container `width` wide.
    fn block(&mut self, element: &Element, look: &Look, boxed: &Boxed, x: f32, y: f32, width: f32) -> Out {
        let size = look.size;
        let root = self.root;
        let resolve = |length: Length, whole: f32| length.px(size, root, whole);
        let margin_left = resolve(boxed.margin[3], width);
        let margin_right = resolve(boxed.margin[1], width);
        let padding: [f32; 4] = boxed.padding.map(|length| resolve(length, width).unwrap_or(0.).max(0.));
        let border: [f32; 4] = boxed.border.map(|(width, _)| width.max(0.));
        let inset_x = padding[1] + padding[3] + border[1] + border[3];
        let inset_y = padding[0] + padding[2] + border[0] + border[2];
        let fixed = boxed.width.and_then(|length| resolve(length, width));
        let max = boxed.max_width.and_then(|length| resolve(length, width));
        let room = width - margin_left.unwrap_or(0.) - margin_right.unwrap_or(0.);
        let mut inner = fixed.map_or(room - inset_x, |fixed| fixed);
        if let Some(max) = max {
            inner = inner.min(max - inset_x);
        }
        let inner = inner.max(0.);
        let outer = inner + inset_x;
        // `margin: auto` with a width puts the box in the middle, or right.
        let left = match (margin_left, margin_right, fixed.is_some() || max.is_some()) {
            (None, None, true) => (width - outer) / 2.,
            (None, Some(right), true) => width - outer - right,
            (left, _, _) => left.unwrap_or(0.),
        };
        let left = left.max(0.);
        let slot = self.items.len();
        if self.painting() {
            self.items.push(Item::Nothing);
        }
        let content_x = x + left + border[3] + padding[3];
        let content_y = y + border[0] + padding[0];
        let name = element.name.as_str();
        let content = match name {
            "table" => self.table(element, look, content_x, content_y, inner, fixed.is_some()),
            "ul" | "ol" => self.list(element, look, content_x, content_y, inner),
            "details" => self.details(element, look, content_x, content_y, inner),
            "hr" => Out { height: 0., extent: 0., baseline: None },
            _ if boxed.display == Display::ListItem => self.item(element, look, content_x, content_y, inner),
            _ => self.flow(&element.children, look, content_x, content_y, inner, false),
        };
        let mut height = content.height + inset_y;
        if let Some(fixed) = boxed.height.and_then(|length| resolve(length, 0.)) {
            height = height.max(fixed);
        }
        let painted = boxed.background.is_some() || border.iter().any(|width| *width > 0.);
        if painted && self.painting() {
            let bounds = Bounds::new(point(px(x + left), px(y)), size_px(outer, height));
            let sides = [0, 1, 2, 3].map(|at| {
                let (width, colour) = boxed.border.get(at).copied().unwrap_or((0., self.style.border));
                (px(width.max(0.)), look.fade(colour))
            });
            if let Some(item) = self.items.get_mut(slot) {
                *item = Item::Quad {
                    bounds,
                    background: boxed.background.map(|background| look.fade(background)),
                    sides,
                    radius: px(boxed.radius),
                    dashed: boxed.dashed,
                };
            }
        }
        let extent = left + fixed.map_or(content.extent, |fixed| fixed.min(max.unwrap_or(fixed))) + inset_x;
        let extent = extent + margin_right.unwrap_or(0.);
        Out { height, extent, baseline: content.baseline.map(|baseline| baseline + border[0] + padding[0]) }
    }

    /// A list: its items count with the counter of the list.
    fn list(&mut self, element: &Element, look: &Look, x: f32, y: f32, width: f32) -> Out {
        let ordered = element.name == "ol";
        let reversed = ordered && element.get("reversed").is_some();
        let items =
            element.children.iter().filter(|node| matches!(node, Node::Element(child) if child.name == "li")).count()
                as i64;
        let start = element.get("start").and_then(|start| start.trim().parse::<i64>().ok()).unwrap_or(if reversed {
            items
        } else {
            1
        });
        self.counters.push(Counter { next: start, step: if reversed { -1 } else { 1 }, ordered });
        let mut look = look.clone();
        // A list takes the marker of its kind and depth unless it writes one.
        if element.get("type").is_none() && !style_sets_list(element) {
            look.list = Some(default_list(ordered, look.depth).to_owned());
        }
        let out = self.flow(&element.children, &look, x, y, width, false);
        self.counters.pop();
        out
    }

    /// An item of a list: its marker in the space left of it, then its content.
    fn item(&mut self, element: &Element, look: &Look, x: f32, y: f32, width: f32) -> Out {
        let ordered = self.counters.last().is_some_and(|counter| counter.ordered);
        if let Some(value) = element.get("value").and_then(|value| value.trim().parse::<i64>().ok())
            && let Some(counter) = self.counters.last_mut()
        {
            counter.next = value;
        }
        let number = self.counters.last().map_or(1, |counter| counter.next);
        if let Some(counter) = self.counters.last_mut() {
            counter.next = counter.next.saturating_add(counter.step);
        }
        let kind = look.list.clone().unwrap_or_else(|| default_list(ordered, look.depth).to_owned());
        let out = self.flow(&element.children, look, x, y, width, false);
        if let Some(marker) = marker(&kind, number) {
            let mut marker_look = look.clone();
            marker_look.underline = false;
            marker_look.strike = false;
            marker_look.highlight = None;
            marker_look.link = None;
            let line = self.shape(&marker, &marker_look);
            let (ascent, descent) = (f32::from(line.ascent), f32::from(line.descent));
            let height = marker_look.line_px();
            let above = (height - ascent - descent) / 2. + ascent;
            let baseline = out.baseline.unwrap_or(above);
            let left = x - MARKER_GAP - f32::from(line.width);
            self.push(Item::Text {
                origin: point(px(left), px(y + baseline - above)),
                line,
                height: px(height),
                #[cfg(test)]
                colour: marker_look.fade(marker_look.colour),
            });
        }
        let height = if out.height <= 0. { look.line_px() } else { out.height };
        Out { height, ..out }
    }

    /// A `<details>`: its summary with a triangle, and its content while it is open.
    fn details(&mut self, element: &Element, look: &Look, x: f32, y: f32, width: f32) -> Out {
        let index = self.details.iter().position(|known| std::ptr::eq(*known, element)).unwrap_or(0);
        let open = self.opens.get(index).copied().unwrap_or(false);
        let summary = element.children.iter().find_map(|node| match node {
            Node::Element(child) if child.name == "summary" => Some(child),
            _ => None,
        });
        let mut cursor = y;
        let mut out = Out::default();
        let triangle_top;
        let row;
        match summary {
            Some(summary) => {
                let (child, boxed) = self.style_of(summary, look, width);
                let laid = self.block(summary, &child, &boxed, x, cursor, width);
                triangle_top = cursor + (look.line_px() - 14.).max(0.) / 2. + boxed_top(&boxed, &child, self.root);
                row = laid.height;
                out.extent = laid.extent;
                out.baseline = laid.baseline;
            }
            None => {
                let mut word = look.clone();
                word.colour = self.style.muted;
                let line = self.shape(crate::html_block::DETAILS, &word);
                let height = word.line_px();
                out.extent = TRIANGLE + f32::from(line.width);
                self.push(Item::Text {
                    origin: point(px(x + TRIANGLE), px(cursor)),
                    line,
                    height: px(height),
                    #[cfg(test)]
                    colour: word.colour,
                });
                triangle_top = cursor + (height - 14.).max(0.) / 2.;
                row = height;
                out.baseline = Some(height * 0.75);
            }
        }
        self.push(Item::Triangle {
            bounds: Bounds::new(point(px(x), px(triangle_top)), size(px(14.), px(14.))),
            open,
            colour: look.fade(self.style.faint),
        });
        self.target(Bounds::new(point(px(x), px(cursor)), size_px(width.max(out.extent), row)), Target::Toggle(index));
        cursor += row;
        if open {
            // The nodes themselves, not copies: a `<details>` among them is known by where it is.
            let rest: Vec<&Node> = element
                .children
                .iter()
                .filter(|node| !matches!(node, Node::Element(child) if child.name == "summary"))
                .collect();
            let laid = self.flow_of(&rest, look, x, cursor, width, false);
            cursor += laid.height;
            out.extent = out.extent.max(laid.extent);
        }
        out.height = cursor - y;
        out
    }

    /// The pieces of the lines of `nodes`.
    fn frags(&self, nodes: &[&Node], look: &Look, out: &mut Vec<Frag>) {
        for node in nodes {
            match node {
                Node::Text(text) => self.text_frags(text, look, out),
                Node::Element(element) => {
                    let (child, boxed) = self.style_of(element, look, 0.);
                    if boxed.display == Display::None {
                        continue;
                    }
                    match element.name.as_str() {
                        "br" => out.push(Frag::Break),
                        "wbr" | "input" | "meta" | "link" | "col" | "source" | "area" | "embed" | "base" | "param"
                        | "track" | "iframe" | "video" | "audio" | "object" => {}
                        "img" => {
                            if let Some(frag) = self.picture_frag(element, &child, &boxed) {
                                out.push(frag);
                            }
                        }
                        _ => {
                            let children: Vec<&Node> = element.children.iter().collect();
                            let block = boxed.display != Display::Inline;
                            if block && !out.is_empty() {
                                out.push(Frag::Break);
                            }
                            deep(|| self.frags(&children, &child, out));
                            if block {
                                out.push(Frag::Break);
                            }
                        }
                    }
                }
            }
        }
    }

    fn text_frags(&self, text: &str, look: &Look, out: &mut Vec<Frag>) {
        let space = |out: &mut Vec<Frag>, written: &str, breaks: bool| {
            if !matches!(out.last(), Some(Frag::Space(..)) | Some(Frag::Break) | None) || !breaks {
                out.push(Frag::Space(written.to_owned(), look.clone(), breaks));
            }
        };
        match look.white {
            White::Normal | White::Nowrap | White::PreLine => {
                let lines: Vec<&str> =
                    if look.white == White::PreLine { text.split('\n').collect() } else { vec![text] };
                for (number, line) in lines.iter().enumerate() {
                    if number > 0 {
                        out.push(Frag::Break);
                    }
                    let breaks = look.white != White::Nowrap;
                    let mut word = String::new();
                    for ch in line.chars() {
                        if ch.is_ascii_whitespace() {
                            if !word.is_empty() {
                                out.push(Frag::Word(std::mem::take(&mut word), look.clone()));
                            }
                            if !matches!(out.last(), Some(Frag::Space(..)))
                                && !matches!(out.last(), Some(Frag::Break) | None)
                            {
                                space(out, " ", breaks);
                            }
                        } else {
                            word.push(ch);
                        }
                    }
                    if !word.is_empty() {
                        out.push(Frag::Word(word, look.clone()));
                    }
                }
            }
            White::Pre | White::PreWrap => {
                for (number, line) in text.split('\n').enumerate() {
                    if number > 0 {
                        out.push(Frag::Break);
                    }
                    let expanded = expand_tabs(line);
                    if look.white == White::Pre {
                        if !expanded.is_empty() {
                            out.push(Frag::Word(expanded, look.clone()));
                        }
                        continue;
                    }
                    let mut word = String::new();
                    let mut blank = String::new();
                    for ch in expanded.chars() {
                        if ch == ' ' {
                            if !word.is_empty() {
                                out.push(Frag::Word(std::mem::take(&mut word), look.clone()));
                            }
                            blank.push(ch);
                        } else {
                            if !blank.is_empty() {
                                out.push(Frag::Space(std::mem::take(&mut blank), look.clone(), true));
                            }
                            word.push(ch);
                        }
                    }
                    if !blank.is_empty() {
                        out.push(Frag::Space(blank, look.clone(), true));
                    }
                    if !word.is_empty() {
                        out.push(Frag::Word(word, look.clone()));
                    }
                }
            }
        }
    }

    /// The size a picture is drawn at.
    fn picture_frag(&self, element: &Element, look: &Look, boxed: &Boxed) -> Option<Frag> {
        let src = element.get("src")?.trim().to_owned();
        if src.is_empty() {
            return None;
        }
        let intrinsic = self.sizes.get(&src).copied();
        let resolve = |length: Option<Length>| length.and_then(|length| length.px(look.size, self.root, 0.));
        let width = resolve(boxed.width).filter(|width| *width > 0.);
        let height = resolve(boxed.height).filter(|height| *height > 0.);
        let line = look.line_px();
        let drawn = match (width, height, intrinsic) {
            (Some(width), Some(height), _) => size_px(width, height),
            (Some(width), None, Some(own)) => {
                size_px(width, width * f32::from(own.height) / f32::from(own.width).max(1.))
            }
            (None, Some(height), Some(own)) => {
                size_px(height * f32::from(own.width) / f32::from(own.height).max(1.), height)
            }
            (None, None, Some(own)) => own,
            (width, height, None) => size_px(width.unwrap_or(line * 4.), height.unwrap_or(line * 3.)),
        };
        Some(Frag::Picture { src, size: drawn, look: look.clone(), float: boxed.float })
    }

    /// Where the picture `src` comes from.
    fn picture(&self, src: &str) -> Picture {
        if embed::is_web(src) {
            return match self.embeds.web_answer(src) {
                Some(WebPicture::File(path)) => Picture::File { path: path.clone(), src: src.to_owned() },
                _ => Picture::Missing,
            };
        }
        match self.embeds.answer(src) {
            Some((_, Embed::Image(path))) => Picture::File { path: path.clone(), src: src.to_owned() },
            Some((_, Embed::ImageBytes(bytes))) => {
                let format = image::guess_format(bytes)
                    .ok()
                    .and_then(|format| gpui::ImageFormat::from_mime_type(format.to_mime_type()))
                    .unwrap_or(gpui::ImageFormat::Svg);
                Picture::Bytes { image: Arc::new(gpui::Image::from_bytes(format, bytes.to_vec())), src: src.to_owned() }
            }
            _ => Picture::Missing,
        }
    }

    /// Lays out the lines of the inline `nodes` at `x`, `y`, `width` wide.
    fn lines(&mut self, nodes: &[&Node], look: &Look, x: f32, y: f32, width: f32, floats: &mut Vec<Floated>) -> Out {
        let mut frags = Vec::new();
        self.frags(nodes, look, &mut frags);
        // A space at the end of the lines draws nothing.
        while matches!(frags.last(), Some(Frag::Space(_, _, true))) {
            frags.pop();
        }
        if frags.iter().all(|frag| matches!(frag, Frag::Space(..))) {
            return Out::default();
        }
        let strut = self.shape(" ", look);
        let strut_above =
            (look.line_px() - f32::from(strut.ascent) - f32::from(strut.descent)) / 2. + f32::from(strut.ascent);
        let strut_below = look.line_px() - strut_above;
        let mut out = Out::default();
        let mut cursor = y;
        let mut line: Vec<Placed> = Vec::new();
        let mut at = 0.;
        let room = |floats: &[Floated], top: f32| -> (f32, f32) {
            let left = floats
                .iter()
                .filter(|float| !float.right && float.bottom > top)
                .map(|float| float.edge)
                .fold(x, f32::max);
            let right = floats
                .iter()
                .filter(|float| float.right && float.bottom > top)
                .map(|float| float.edge)
                .fold(x + width, f32::min);
            (left, right)
        };
        let finish = |ctx: &mut Self,
                      line: &mut Vec<Placed>,
                      cursor: &mut f32,
                      out: &mut Out,
                      floats: &[Floated],
                      forced: bool| {
            if line.is_empty() && !forced {
                return;
            }
            while line.last().is_some_and(|placed| {
                matches!(&placed.what, Shown::Text(text, _) if text.text.trim().is_empty()) && line.len() > 1
            }) {
                line.pop();
            }
            let above = line.iter().map(|placed| placed.above).fold(strut_above, f32::max);
            let below = line.iter().map(|placed| placed.below).fold(strut_below, f32::max);
            let used = line.last().map_or(0., |placed| placed.x + placed.width);
            let (left, right) = room(floats, *cursor);
            let shift = match look.align {
                TextAlign::Left => 0.,
                TextAlign::Center => ((right - left - used) / 2.).max(0.),
                TextAlign::Right => (right - left - used).max(0.),
            };
            for placed in line.drain(..) {
                let px_x = left + shift + placed.x;
                match placed.what {
                    Shown::Text(shaped, word) => {
                        let height = word.line_px();
                        let own_above = (height - f32::from(shaped.ascent) - f32::from(shaped.descent)) / 2.
                            + f32::from(shaped.ascent);
                        let top = *cursor + above - own_above - word.shift;
                        if let Some(link) = &word.link {
                            ctx.target(
                                Bounds::new(point(px(px_x), px(top)), size_px(placed.width, height)),
                                Target::Link(link.clone()),
                            );
                        }
                        ctx.push(Item::Text {
                            origin: point(px(px_x), px(top)),
                            line: shaped,
                            height: px(height),
                            #[cfg(test)]
                            colour: word.fade(word.colour),
                        });
                    }
                    Shown::Picture(src, drawn, word) => {
                        let top = *cursor + above - f32::from(drawn.height) - word.shift;
                        let bounds = Bounds::new(point(px(px_x), px(top)), drawn);
                        if let Some(link) = &word.link {
                            ctx.target(bounds, Target::Link(link.clone()));
                        }
                        if ctx.painting() {
                            let picture = ctx.picture(&src);
                            ctx.push(Item::Picture { bounds, picture, radius: RADIUS_S });
                        }
                    }
                }
            }
            out.baseline = out.baseline.or(Some(*cursor - y + above));
            out.extent = out.extent.max(left - x + used);
            *cursor += above + below;
        };
        let wraps = |look: &Look| matches!(look.white, White::Normal | White::PreWrap | White::PreLine);
        for frag in frags {
            let (left, right) = room(floats, cursor);
            let avail = (right - left).max(0.);
            match frag {
                Frag::Break => {
                    let empty = line.is_empty();
                    finish(self, &mut line, &mut cursor, &mut out, floats, empty);
                    at = 0.;
                }
                Frag::Space(written, word, breaks) => {
                    if line.is_empty() && breaks {
                        continue;
                    }
                    let shaped = self.shape(&written, &word);
                    let advance = f32::from(shaped.width);
                    if breaks && wraps(&word) && at + advance > avail && !line.is_empty() {
                        finish(self, &mut line, &mut cursor, &mut out, floats, false);
                        at = 0.;
                        continue;
                    }
                    line.push(Placed { x: at, width: advance, above: 0., below: 0., what: Shown::Text(shaped, word) });
                    at += advance;
                }
                Frag::Word(text, word) => {
                    let mut shaped = self.shape(&text, &word);
                    let mut advance = f32::from(shaped.width);
                    if wraps(&word) && at + advance > avail && !line.is_empty() && !glued(&line) {
                        finish(self, &mut line, &mut cursor, &mut out, floats, false);
                        at = 0.;
                    }
                    // A word wider than the whole line is broken where it must be.
                    let mut rest = text;
                    while wraps(&word)
                        && self.painting()
                        && avail > 0.
                        && at == 0.
                        && advance > avail
                        && rest.chars().count() > 1
                    {
                        let cut =
                            shaped.closest_index_for_x(px(avail)).max(rest.chars().next().map_or(1, char::len_utf8));
                        let cut = (0..=cut).rev().find(|cut| rest.is_char_boundary(*cut)).unwrap_or(0).max(1);
                        let Some((head, tail)) = rest.split_at_checked(cut) else { break };
                        let piece = self.shape(head, &word);
                        let (above, below) = metrics(&piece, &word);
                        line.push(Placed {
                            x: 0.,
                            width: f32::from(piece.width),
                            above,
                            below,
                            what: Shown::Text(piece, word.clone()),
                        });
                        finish(self, &mut line, &mut cursor, &mut out, floats, false);
                        rest = tail.to_owned();
                        shaped = self.shape(&rest, &word);
                        advance = f32::from(shaped.width);
                    }
                    let (above, below) = metrics(&shaped, &word);
                    line.push(Placed {
                        x: at,
                        width: advance,
                        above: above + word.shift,
                        below: (below - word.shift).max(0.),
                        what: Shown::Text(shaped, word),
                    });
                    at += advance;
                }
                Frag::Picture { src, size: drawn, look: word, float } => {
                    let fit = if avail > 0. && f32::from(drawn.width) > avail && self.painting() {
                        let scale = avail / f32::from(drawn.width);
                        size(px(avail), drawn.height * scale)
                    } else {
                        drawn
                    };
                    let (w, h) = (f32::from(fit.width), f32::from(fit.height));
                    if let Some(right_side) = float {
                        // A floating picture stands at the side; the lines go round it.
                        let top = cursor;
                        let place_x = if right_side { right - w } else { left };
                        let bounds = Bounds::new(point(px(place_x), px(top)), fit);
                        if let Some(link) = &word.link {
                            self.target(bounds, Target::Link(link.clone()));
                        }
                        if self.painting() {
                            let picture = self.picture(&src);
                            self.push(Item::Picture { bounds, picture, radius: RADIUS_S });
                        }
                        floats.push(Floated {
                            right: right_side,
                            edge: if right_side { place_x - 8. } else { place_x + w + 8. },
                            bottom: top + h,
                        });
                        out.extent = out.extent.max(w + 8. + if line.is_empty() { 0. } else { at });
                        continue;
                    }
                    if wraps(&word) && at + w > avail && !line.is_empty() {
                        finish(self, &mut line, &mut cursor, &mut out, floats, false);
                        at = 0.;
                    }
                    line.push(Placed {
                        x: at,
                        width: w,
                        above: h + word.shift,
                        below: 0.,
                        what: Shown::Picture(src, fit, word),
                    });
                    at += w;
                }
            }
        }
        finish(self, &mut line, &mut cursor, &mut out, floats, false);
        out.height = cursor - y;
        out
    }

    /// A table, as the HTML standard forms one: its rows, then its cells with
    /// their `colspan` and `rowspan` in the slots they cover.
    fn table(&mut self, element: &Element, look: &Look, x: f32, y: f32, width: f32, fixed_width: bool) -> Out {
        let grid = Grid::form(element);
        let mut cursor = y;
        let mut out = Out::default();
        let columns = grid.columns;
        let line_width = if element.get("border").is_some_and(|border| border.trim() == "0") { 0. } else { 1. };
        let spacing = element
            .get("cellspacing")
            .and_then(css::length)
            .and_then(|length| length.px(look.size, self.root, 0.))
            .unwrap_or(0.);
        let padding =
            element.get("cellpadding").and_then(css::length).and_then(|length| length.px(look.size, self.root, 0.));
        let gap = line_width + spacing;
        // Each cell: its look, its box, and how wide its content wants to be.
        struct Laid<'b> {
            cell: &'b GridCell<'b>,
            look: Look,
            boxed: Boxed,
            pad: [f32; 4],
            min: f32,
            max: f32,
        }
        let mut laid: Vec<Laid<'_>> = Vec::with_capacity(grid.cells.len());
        for cell in &grid.cells {
            let row_look = cell.row_element.map(|row| self.style_of(row, look, width));
            let base = row_look.as_ref().map_or(look, |(row, _)| row);
            let (mut cell_look, mut boxed) = self.style_of(cell.element, base, width);
            if let Some((_, row_box)) = &row_look {
                if boxed.background.is_none() {
                    boxed.background = row_box.background;
                }
                if cell.element.get("valign").is_none() && !style_has(cell.element, "vertical-align") {
                    boxed.valign = row_box.valign;
                }
            }
            if cell.element.name == "th" {
                if cell.element.get("align").is_none() && !style_has(cell.element, "text-align") {
                    cell_look.align = TextAlign::Center;
                }
                if boxed.background.is_none() {
                    boxed.background = Some(self.style.surface);
                }
            }
            let pad = match padding {
                Some(all) if !style_has(cell.element, "padding") => [all; 4],
                _ if style_has(cell.element, "padding") => {
                    boxed.padding.map(|length| length.px(cell_look.size, self.root, width).unwrap_or(0.))
                }
                _ => [6., 10., 6., 10.],
            };
            let min = self.measure(cell.element, &cell_look, 0.).extent;
            let max = self.measure(cell.element, &cell_look, ENDLESS).extent;
            let own = boxed.width.and_then(|length| length.px(cell_look.size, self.root, width));
            let min = min + pad[1] + pad[3];
            let max = (max + pad[1] + pad[3]).max(min);
            let (min, max) = match own {
                Some(own) => (min.max(own.min(min.max(own))), max.max(own).min(own.max(min))),
                None => (min, max),
            };
            laid.push(Laid { cell, look: cell_look, boxed, pad, min, max });
        }
        // The widths of the columns: first the cells of one column, then the ones that span.
        let mut mins = vec![0f32; columns];
        let mut maxs = vec![0f32; columns];
        let mut spans: Vec<&Laid<'_>> = laid.iter().collect();
        spans.sort_by_key(|laid| laid.cell.columns);
        for one in &spans {
            let range = one.cell.column..(one.cell.column + one.cell.columns).min(columns);
            let inner = gap * range.len().saturating_sub(1) as f32;
            let have_min: f32 = mins.get(range.clone()).map_or(0., |slice| slice.iter().sum()) + inner;
            let have_max: f32 = maxs.get(range.clone()).map_or(0., |slice| slice.iter().sum()) + inner;
            let count = range.len().max(1) as f32;
            if one.min > have_min {
                let more = (one.min - have_min) / count;
                for slot in mins.get_mut(range.clone()).into_iter().flatten() {
                    *slot += more;
                }
            }
            if one.max > have_max {
                let more = (one.max - have_max) / count;
                for slot in maxs.get_mut(range.clone()).into_iter().flatten() {
                    *slot += more;
                }
            }
        }
        // Whole pixels: the lines of neighbouring cells then fall on each other and none is lost between two pixels.
        for (max, min) in maxs.iter_mut().zip(&mut mins) {
            *min = min.ceil();
            *max = max.ceil().max(*min);
        }
        let lines = gap * (columns as f32 + 1.);
        let sum_min: f32 = mins.iter().sum();
        let sum_max: f32 = maxs.iter().sum();
        let target = if fixed_width { (width - lines).max(sum_min) } else { (width - lines).min(sum_max).max(0.) };
        let mut widths: Vec<f32> = if self.measuring > 0 && width <= 0. {
            mins.clone()
        } else if target >= sum_max {
            let extra = target - sum_max;
            maxs.iter()
                .map(|max| max + if sum_max > 0. { extra * max / sum_max } else { extra / columns.max(1) as f32 })
                .collect()
        } else if target >= sum_min && sum_max > sum_min {
            let share = (target - sum_min) / (sum_max - sum_min);
            mins.iter().zip(&maxs).map(|(min, max)| min + (max - min) * share).collect()
        } else {
            mins.clone()
        };
        let whole: f32 = widths.iter().map(|width| width.floor()).sum();
        let rest = (widths.iter().sum::<f32>() - whole).floor();
        for width in &mut widths {
            *width = width.floor();
        }
        if let Some(last) = widths.last_mut() {
            *last += rest;
        }
        let table_width = widths.iter().sum::<f32>() + lines;
        // The caption, as wide as the table, above it.
        for node in &element.children {
            if let Node::Element(caption) = node
                && caption.name == "caption"
            {
                let (child, boxed) = self.style_of(caption, look, table_width);
                let laid = self.block(caption, &child, &boxed, x, cursor, table_width);
                cursor += laid.height;
                out.extent = out.extent.max(laid.extent);
            }
        }
        let lefts = edges(&widths, gap);
        let span_width = |column: usize, count: usize| -> f32 {
            let end = (column + count).min(columns);
            lefts.get(end).copied().unwrap_or(0.) - lefts.get(column).copied().unwrap_or(0.) - gap
        };
        // The heights of the rows: the cells of one row first, then the ones that span.
        let mut heights = vec![0f32; grid.rows];
        let mut contents = vec![0f32; laid.len()];
        for (index, one) in laid.iter().enumerate() {
            let inner = (span_width(one.cell.column, one.cell.columns) - one.pad[1] - one.pad[3]).max(0.);
            let height = self.measure(one.cell.element, &one.look, inner).height;
            let fixed = one.boxed.height.and_then(|length| length.px(one.look.size, self.root, 0.)).unwrap_or(0.);
            let total = (height + one.pad[0] + one.pad[2]).max(fixed);
            if let Some(slot) = contents.get_mut(index) {
                *slot = height;
            }
            if one.cell.rows == 1
                && let Some(row) = heights.get_mut(one.cell.row)
            {
                *row = row.max(total);
            }
        }
        for (row, element) in grid.row_elements.iter().enumerate().filter(|(_, element)| element.name == "tr") {
            let (row_look, row_box) = self.style_of(element, look, width);
            if let Some(fixed) = row_box.height.and_then(|length| length.px(row_look.size, self.root, 0.))
                && let Some(slot) = heights.get_mut(row)
            {
                *slot = slot.max(fixed);
            }
        }
        for (index, one) in laid.iter().enumerate() {
            if one.cell.rows > 1 {
                let range = one.cell.row..(one.cell.row + one.cell.rows).min(grid.rows);
                let have: f32 = heights.get(range.clone()).map_or(0., |slice| slice.iter().sum())
                    + gap * range.len().saturating_sub(1) as f32;
                let need = contents.get(index).copied().unwrap_or(0.) + one.pad[0] + one.pad[2];
                if need > have
                    && let Some(last) = range.last().and_then(|last| heights.get_mut(last))
                {
                    *last += need - have;
                }
            }
        }
        for height in &mut heights {
            if *height <= 0. {
                *height = look.line_px();
            }
            *height = height.ceil();
        }
        let tops = edges(&heights, gap);
        let table_height = tops.last().copied().unwrap_or(0.) + gap;
        let top = cursor;
        if self.painting() {
            let colour = look.fade(self.style.border);
            for (index, one) in laid.iter().enumerate() {
                let left = lefts.get(one.cell.column).copied().unwrap_or(0.);
                let row_top = tops.get(one.cell.row).copied().unwrap_or(0.);
                let cell_width = span_width(one.cell.column, one.cell.columns);
                let end = (one.cell.row + one.cell.rows).min(grid.rows);
                let cell_height = tops.get(end).copied().unwrap_or(0.) - row_top - gap;
                let bounds = Bounds::new(
                    point(px(x + left + spacing), px(top + row_top + spacing)),
                    size_px(cell_width + line_width * 2. - spacing, cell_height + line_width * 2. - spacing),
                );
                let explicit = one.boxed.border.iter().any(|(width, _)| *width > 0.);
                let sides = if explicit {
                    one.boxed.border.map(|(width, colour)| (px(width), one.look.fade(colour)))
                } else {
                    [(px(line_width), colour); 4]
                };
                self.items.push(Item::Quad {
                    bounds,
                    background: one.boxed.background.map(|background| one.look.fade(background)),
                    sides,
                    radius: px(0.),
                    dashed: one.boxed.dashed,
                });
                let inner = (cell_width - one.pad[1] - one.pad[3]).max(0.);
                let content = contents.get(index).copied().unwrap_or(0.);
                let free = (cell_height - one.pad[0] - one.pad[2] - content).max(0.);
                let shift = match one.boxed.valign {
                    Valign::Top => 0.,
                    Valign::Middle => free / 2.,
                    Valign::Bottom => free,
                };
                let content_x = x + left + gap + one.pad[3];
                let content_y = top + row_top + gap + one.pad[0] + shift;
                self.flow(&one.cell.element.children, &one.look, content_x, content_y, inner, false);
            }
        }
        cursor += table_height;
        out.extent = out.extent.max(table_width);
        out.height = cursor - y;
        out
    }
}

/// Where each column or row starts, and where the last one ends, with a line before each of them.
fn edges(sizes: &[f32], gap: f32) -> Vec<f32> {
    let next = sizes.iter().scan(0., |at, size| {
        *at += size + gap;
        Some(*at)
    });
    std::iter::once(0.).chain(next).collect()
}

/// The top of a box's content below its own top.
fn boxed_top(boxed: &Boxed, look: &Look, root: f32) -> f32 {
    boxed.border[0].0 + boxed.padding[0].px(look.size, root, 0.).unwrap_or(0.)
}

/// How far a shaped piece reaches above and below its baseline in a line.
fn metrics(shaped: &ShapedLine, look: &Look) -> (f32, f32) {
    let height = look.line_px();
    let above = (height - f32::from(shaped.ascent) - f32::from(shaped.descent)) / 2. + f32::from(shaped.ascent);
    (above, height - above)
}

/// Whether the line ends in a piece that may not be parted from what follows:
/// a space that does not break.
fn glued(line: &[Placed]) -> bool {
    line.last().is_some_and(|placed| matches!(&placed.what, Shown::Text(text, look) if look.white == White::Nowrap && text.text.trim().is_empty()))
}

/// A picture that floats at a side of the lines.
struct Floated {
    right: bool,
    /// The x the lines keep clear of.
    edge: f32,
    bottom: f32,
}

fn size_px(width: f32, height: f32) -> Size<Pixels> {
    size(px(width.max(0.)), px(height.max(0.)))
}

fn side(property: &str) -> Option<usize> {
    if property.ends_with("-top") {
        Some(0)
    } else if property.ends_with("-right") {
        Some(1)
    } else if property.ends_with("-bottom") {
        Some(2)
    } else if property.ends_with("-left") {
        Some(3)
    } else {
        None
    }
}

fn valign_of(value: &str) -> Option<Valign> {
    match value.trim().to_ascii_lowercase().as_str() {
        "top" | "text-top" => Some(Valign::Top),
        "middle" | "center" => Some(Valign::Middle),
        "bottom" | "text-bottom" => Some(Valign::Bottom),
        _ => None,
    }
}

/// The size `<font size>` writes: 1 to 7, or a step up or down from 3.
fn font_size_attribute(value: &str, parent: f32, root: f32) -> f32 {
    const SCALE: [f32; 7] = [0.625, 0.8125, 1., 1.125, 1.5, 2., 3.];
    let value = value.trim();
    let step = if let Some(up) = value.strip_prefix('+') {
        up.parse::<i32>().ok().map(|up| 3 + up)
    } else if value.starts_with('-') {
        value.parse::<i32>().ok().map(|down| 3 + down)
    } else {
        value.parse::<i32>().ok()
    };
    match step {
        Some(step) => {
            SCALE.get(usize::try_from(step.clamp(1, 7) - 1).unwrap_or(2)).map_or(parent, |scale| root * scale)
        }
        None => parent,
    }
}

/// The `list-style-type` of a `type` attribute.
fn list_type_attribute(kind: &str) -> Option<String> {
    Some(
        match kind.trim() {
            "1" => "decimal",
            "a" => "lower-alpha",
            "A" => "upper-alpha",
            "i" => "lower-roman",
            "I" => "upper-roman",
            other => match other.to_ascii_lowercase().as_str() {
                "disc" => "disc",
                "circle" => "circle",
                "square" => "square",
                "none" => "none",
                _ => return None,
            },
        }
        .to_owned(),
    )
}

/// The marker of a list without a type of its own.
fn default_list(ordered: bool, depth: usize) -> &'static str {
    if ordered {
        return "decimal";
    }
    match depth {
        0 | 1 => "disc",
        2 => "circle",
        _ => "square",
    }
}

/// Whether the `style` of an element writes a type of list.
fn style_sets_list(element: &Element) -> bool {
    style_has(element, "list-style")
}

/// Whether the `style` of an element writes a property that starts with `name`.
fn style_has(element: &Element, name: &str) -> bool {
    element
        .get("style")
        .is_some_and(|style| css::declarations(style).iter().any(|(property, _)| property.starts_with(name)))
}

/// The marker of item `number` of a list of `kind`; `None` for `none`.
fn marker(kind: &str, number: i64) -> Option<String> {
    Some(match kind {
        "none" => return None,
        "disc" => "•".to_owned(),
        "circle" => "◦".to_owned(),
        "square" => "▪".to_owned(),
        "decimal" => format!("{number}."),
        "decimal-leading-zero" => format!("{number:02}."),
        "lower-alpha" | "lower-latin" => format!("{}.", alphabetic(number)),
        "upper-alpha" | "upper-latin" => format!("{}.", alphabetic(number).to_uppercase()),
        "lower-roman" => format!("{}.", roman(number)),
        "upper-roman" => format!("{}.", roman(number).to_uppercase()),
        "lower-greek" => format!("{}.", greek(number)),
        _ => "•".to_owned(),
    })
}

/// `a` to `z`, then `aa`: the letters of a list.
fn alphabetic(number: i64) -> String {
    if number <= 0 {
        return number.to_string();
    }
    let mut number = number;
    let mut letters = Vec::new();
    while number > 0 {
        number -= 1;
        letters.push(char::from(b'a' + u8::try_from(number % 26).unwrap_or(0)));
        number /= 26;
    }
    letters.iter().rev().collect()
}

fn greek(number: i64) -> String {
    const LETTERS: [char; 24] = [
        'α', 'β', 'γ', 'δ', 'ε', 'ζ', 'η', 'θ', 'ι', 'κ', 'λ', 'μ', 'ν', 'ξ', 'ο', 'π', 'ρ', 'σ', 'τ', 'υ', 'φ', 'χ',
        'ψ', 'ω',
    ];
    if number <= 0 {
        return number.to_string();
    }
    let mut number = number;
    let mut letters = Vec::new();
    while number > 0 {
        number -= 1;
        letters.push(LETTERS.get(usize::try_from(number % 24).unwrap_or(0)).copied().unwrap_or('α'));
        number /= 24;
    }
    letters.iter().rev().collect()
}

/// A number in small Roman numerals; outside 1 to 3999, in digits.
fn roman(number: i64) -> String {
    if !(1..4000).contains(&number) {
        return number.to_string();
    }
    const PARTS: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut number = number;
    let mut out = String::new();
    for (value, letters) in PARTS {
        while number >= value {
            out.push_str(letters);
            number -= value;
        }
    }
    out
}

/// Tabs written as spaces to the next stop of eight.
fn expand_tabs(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut column = 0;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = 8 - column % 8;
            out.extend(std::iter::repeat_n(' ', spaces));
            column += spaces;
        } else {
            out.push(ch);
            column += 1;
        }
    }
    out
}

/// A cell of a table in the slots it covers.
struct GridCell<'a> {
    element: &'a Element,
    row: usize,
    column: usize,
    rows: usize,
    columns: usize,
    /// The `<tr>` of the row it starts in.
    row_element: Option<&'a Element>,
}

/// The table formed: how many rows and columns, and every cell in its slots.
struct Grid<'a> {
    rows: usize,
    columns: usize,
    cells: Vec<GridCell<'a>>,
    row_elements: Vec<&'a Element>,
}

/// A row of a table with the group it is in.
struct RowOf<'a> {
    element: &'a Element,
    group: usize,
}

impl<'a> Grid<'a> {
    /// "Forming a table" of the HTML standard: the head rows first, the foot rows
    /// last, every cell in the first free slot of its row, `rowspan` ending at the
    /// end of its row group.
    fn form(table: &'a Element) -> Self {
        let mut heads = Vec::new();
        let mut bodies = Vec::new();
        let mut feet = Vec::new();
        let mut group = 0;
        let mut loose = false;
        for node in &table.children {
            let Node::Element(child) = node else { continue };
            match child.name.as_str() {
                "thead" | "tbody" | "tfoot" => {
                    group += 1;
                    loose = false;
                    let target = match child.name.as_str() {
                        "thead" => &mut heads,
                        "tfoot" => &mut feet,
                        _ => &mut bodies,
                    };
                    let mut stray = Vec::new();
                    for row in &child.children {
                        if let Node::Element(row) = row {
                            match row.name.as_str() {
                                "tr" => target.push(RowOf { element: row, group }),
                                "td" | "th" => stray.push(row),
                                _ => {}
                            }
                        }
                    }
                    if !stray.is_empty() {
                        // Cells without a row form one row of their group.
                        target.push(RowOf { element: child, group });
                    }
                }
                "tr" => {
                    if !loose {
                        group += 1;
                        loose = true;
                    }
                    bodies.push(RowOf { element: child, group });
                }
                "td" | "th" => {
                    if !loose {
                        group += 1;
                        loose = true;
                    }
                    if bodies.last().is_none_or(|row| !std::ptr::eq(row.element, table)) {
                        bodies.push(RowOf { element: table, group });
                    }
                }
                _ => {}
            }
        }
        let rows: Vec<RowOf<'a>> = heads.into_iter().chain(bodies).chain(feet).collect();
        let mut taken: Vec<Vec<bool>> = vec![Vec::new(); rows.len()];
        let mut cells = Vec::new();
        let mut columns = 0;
        for (index, row) in rows.iter().enumerate() {
            let group_end =
                rows.iter().enumerate().skip(index).take_while(|(_, other)| other.group == row.group).count() + index;
            let mut column = 0;
            for node in &row.element.children {
                let Node::Element(cell) = node else { continue };
                if !matches!(cell.name.as_str(), "td" | "th") {
                    continue;
                }
                while taken.get(index).and_then(|slots| slots.get(column)).copied().unwrap_or(false) {
                    column += 1;
                }
                let span = |key: &str, default: usize, max: usize| {
                    cell.get(key)
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .map_or(default, |value| value.min(max))
                };
                let cols = span("colspan", 1, 1000).max(1);
                let spans = span("rowspan", 1, 65534);
                let rows_covered = if spans == 0 { group_end - index } else { spans.min(group_end - index) }.max(1);
                for covered in taken.iter_mut().skip(index).take(rows_covered) {
                    if covered.len() < column + cols {
                        covered.resize(column + cols, false);
                    }
                    for slot in covered.iter_mut().skip(column).take(cols) {
                        *slot = true;
                    }
                }
                let row_element =
                    (!std::ptr::eq(row.element, table) && row.element.name == "tr").then_some(row.element);
                cells.push(GridCell {
                    element: cell,
                    row: index,
                    column,
                    rows: rows_covered,
                    columns: cols,
                    row_element,
                });
                column += cols;
                columns = columns.max(column);
            }
        }
        let row_elements = rows.iter().map(|row| row.element).collect();
        Grid { rows: rows.len(), columns, cells, row_elements }
    }
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
