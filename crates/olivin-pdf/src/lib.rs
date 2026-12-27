//! A PDF document read for the viewer (`docs/contracts.md`, "Stage 16: PDF viewer"; behaviour:
//! `docs/features/pdf.md`): pages as pixels, positioned text, outline, links, existing annotations, link fragments,
//! selection and search, page layout. No gpui, no disk: functions take bytes and return data.

pub mod engine;
pub mod layout;
pub mod links;
pub mod model;
pub mod text;

pub use model::{Annotation, Destination, Glyph, LabelRange, LinkTarget, OutlineItem, PageInfo, PageLink, PdfRect};
