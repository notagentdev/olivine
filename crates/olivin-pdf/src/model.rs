//! The shared data of the PDF packages. Declared by the orchestrator; ask before changing a type.
//! Coordinates are PDF user space of the page in points, origin at the bottom left of the crop box, after the
//! page's rotation is applied (so a rotated page is wider than tall when shown so).

/// A rectangle in page points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PdfRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

/// One page: its size as shown (crop box after rotation) and its label (`iv`, `12`), when the file has labels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageInfo {
    pub width: f32,
    pub height: f32,
    /// 0, 90, 180 or 270.
    pub rotation: u16,
    pub label: Option<String>,
}

/// One glyph of a page, in content order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glyph {
    /// The text of the glyph (a ligature can give more than one character; empty when the file has no mapping).
    pub text: String,
    /// The box of the glyph on the page.
    pub rect: PdfRect,
    /// The font size in points after the text matrix.
    pub size: f32,
    /// Vertical writing.
    pub vertical: bool,
}

/// Where a link or an outline item goes inside the document.
#[derive(Clone, Debug, PartialEq)]
pub struct Destination {
    /// 0-based page index.
    pub page: usize,
    /// The point to show at the top left, when the destination names one (`XYZ`, `FitH`, `FitR` …).
    pub left: Option<f32>,
    pub top: Option<f32>,
    pub zoom: Option<f32>,
}

/// What a link of a page does.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkTarget {
    Internal(Destination),
    /// A named destination that could not be resolved.
    Named(String),
    Uri(String),
    /// Another file (`GoToR`, `Launch`): its path as written, relative to the folder of this file, and the
    /// 0-based page of a `GoToR`.
    File {
        path: String,
        page: Option<usize>,
        /// The untransformed point from a remote XYZ destination. Only the target file
        /// knows the crop and rotation of the page it belongs to.
        at: Option<(f32, f32)>,
    },
    /// Any other action (launch, JavaScript, …): shown, never run.
    Unsupported(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageLink {
    /// The link's object number in the file, for changing it (`engine::inline_annotations` for one without).
    pub id: u32,
    pub rect: PdfRect,
    pub target: LinkTarget,
}

/// One item of the document outline, with its children.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineItem {
    pub title: String,
    pub target: Option<LinkTarget>,
    pub children: Vec<OutlineItem>,
}

/// An annotation that is already in the file (read only).
#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    /// The annotation's id in the file (`object number`), for links to it.
    pub id: u32,
    /// `Highlight`, `Underline`, `Text`, `FreeText`, `Ink`, … as written.
    pub kind: String,
    pub rect: PdfRect,
    /// The quadrilaterals of a markup annotation, as rectangles.
    pub quads: Vec<PdfRect>,
    pub contents: Option<String>,
    pub author: Option<String>,
    /// RGB 0..=1.
    pub color: Option<[f32; 3]>,
    /// Whether a new colour can be seen: the look of this kind can be written again (`engine::recolorable`).
    pub recolor: bool,
}

/// One range of page labels (ISO 32000-1, 12.4.2): from page `start` (0-based) on, until the next range.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelRange {
    pub start: usize,
    /// `D` decimal, `r` `R` Roman, `a` `A` letters, `None` the prefix alone.
    pub style: Option<char>,
    pub prefix: String,
    /// The number of the first page of the range, 1 or more.
    pub first: usize,
}
