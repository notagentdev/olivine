//! Changes to a PDF file: the bytes of a file in, the new bytes out. Nothing here touches a disk.
//!
//! Contract: `docs/contracts.md`, "PDF files that can be changed". Open a file with [`Pdf::open`], make one change with
//! one of its methods, and take the new bytes with [`Pdf::save`]; [`apply`] does all three for a [`Change`]. Annotations,
//! links, the outline and page labels are appended as an incremental update (ISO 32000-1, 7.5.6), so the old bytes stay
//! as they are; a change of pages writes the file anew. The new bytes are opened again with `olivin_pdf` and must have
//! the expected pages, else the change fails.
//!
//! Places and rectangles are in the coordinates `olivin_pdf` shows (crop box, after rotation), page indices are 0-based.

mod marks;
mod merge;
mod outline;
mod pages;
mod prune;
mod tree;

use std::collections::BTreeSet;
use std::fmt;

use lopdf::encryption::encrypt_object;
use lopdf::{Dictionary, IncrementalDocument, Object, ObjectId, Permissions};
use olivin_pdf::engine::{Document as Engine, OpenError, PageSpace, last_number, load};
use olivin_pdf::{Destination, LabelRange, PdfRect};

pub use pages::Moved;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The file needs a password, or the one given is wrong.
    Encrypted,
    /// The file is encrypted and does not allow this change.
    NotAllowed,
    /// The file cannot be read.
    Damaged(String),
    /// A page, annotation, link or outline entry that the file does not have, or a change that cannot be made.
    Invalid(String),
    /// The new bytes did not open again as expected; nothing is to be written.
    Check(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Encrypted => f.write_str("the PDF is encrypted and needs its password"),
            Self::NotAllowed => f.write_str("the PDF does not allow this change"),
            Self::Damaged(reason) => write!(f, "the PDF cannot be read: {reason}"),
            Self::Invalid(reason) => f.write_str(reason),
            Self::Check(reason) => write!(f, "the changed PDF did not open again: {reason}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<lopdf::Error> for Error {
    fn from(error: lopdf::Error) -> Self {
        Self::Damaged(error.to_string())
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Damaged(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A text markup annotation (ISO 32000-1, 12.5.6.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Markup {
    Highlight,
    Underline,
}

/// Where a new or changed link goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A page or a place of the same file.
    Page(Destination),
    /// Another file, its path relative to the folder of this file; a PDF with a 0-based page.
    File { path: String, page: Option<usize>, at: Option<(f32, f32)> },
    /// An address (`https:`, `mailto:` …).
    Uri(String),
}

/// Where an outline entry goes, next to another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Before,
    After,
    /// As the last child.
    Into,
}

/// One change, for hosts that pass changes around as values. Each variant is one method of [`Pdf`].
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    AddMarkup {
        page: usize,
        kind: Markup,
        quads: Vec<PdfRect>,
        color: [f32; 3],
        contents: Option<String>,
    },
    SetColor {
        annotation: u32,
        color: [f32; 3],
    },
    SetContents {
        annotation: u32,
        contents: String,
    },
    DeleteAnnotation {
        annotation: u32,
    },
    AddLink {
        page: usize,
        rects: Vec<PdfRect>,
        target: Target,
    },
    SetLinkTarget {
        link: u32,
        target: Target,
    },
    DeleteLink {
        link: u32,
    },
    InsertBlankPage {
        at: usize,
    },
    InsertPages {
        at: usize,
        bytes: Vec<u8>,
    },
    AppendFile {
        bytes: Vec<u8>,
    },
    MovePages {
        pages: Vec<usize>,
        to: usize,
    },
    RotatePages {
        pages: Vec<usize>,
        degrees: i64,
    },
    DeletePages {
        pages: Vec<usize>,
    },
    ExtractPages {
        pages: Vec<usize>,
    },
    AddOutline {
        at: Vec<usize>,
        place: Place,
        title: String,
        destination: Destination,
    },
    RenameOutline {
        at: Vec<usize>,
        title: String,
    },
    DeleteOutline {
        at: Vec<usize>,
    },
    MoveOutline {
        from: Vec<usize>,
        to: Vec<usize>,
        place: Place,
    },
    SetPageLabels {
        ranges: Vec<LabelRange>,
    },
    /// Several of these in one file and one step (a mark over several pages). None of them moves a page.
    Together(Vec<Change>),
}

/// The result of a change.
#[derive(Debug)]
pub struct Saved {
    pub bytes: Vec<u8>,
    /// Where each page of the old file is now, by its old index.
    pub pages: Vec<Moved>,
    /// The new file of [`Pdf::extract_pages`].
    pub extracted: Option<Vec<u8>>,
}

/// A file opened for one change.
pub struct Pdf {
    bytes: Vec<u8>,
    password: Option<String>,
    doc: lopdf::Document,
    spaces: Vec<PageSpace>,
    /// The page objects as the file had them.
    original: Vec<ObjectId>,
    /// Objects changed or added, for an incremental update.
    touched: BTreeSet<ObjectId>,
    /// The file is written anew (pages changed).
    rewrite: bool,
    extracted: Option<lopdf::Document>,
    extracted_pages: Vec<ObjectId>,
}

impl Pdf {
    pub fn open(bytes: &[u8], password: Option<&str>) -> Result<Self> {
        let engine = Engine::open(bytes.to_vec(), password).map_err(|error| match error {
            OpenError::Encrypted => Error::Encrypted,
            OpenError::Damaged(reason) => Error::Damaged(reason),
        })?;
        let spaces = (0..engine.page_count())
            .map(|page| engine.page_space(page).ok_or_else(|| Error::Damaged("missing page".into())))
            .collect::<Result<Vec<_>>>()?;
        let doc = load(bytes, password.unwrap_or(""))?;
        let original: Vec<_> = doc.page_iter().collect();
        if original.len() != spaces.len() {
            return Err(Error::Damaged("invalid page tree".into()));
        }
        Ok(Self {
            bytes: bytes.to_vec(),
            password: password.map(str::to_owned),
            doc,
            spaces,
            original,
            touched: BTreeSet::new(),
            rewrite: false,
            extracted: None,
            extracted_pages: Vec::new(),
        })
    }

    /// The pages of the file as it is now, in order.
    fn pages(&self) -> Vec<ObjectId> {
        self.doc.page_iter().collect()
    }

    fn page_id(&self, page: usize) -> Result<ObjectId> {
        self.original.get(page).copied().ok_or_else(|| Error::Invalid(format!("the PDF has no page {}", page + 1)))
    }

    fn space(&self, page: usize) -> Result<PageSpace> {
        self.spaces.get(page).copied().ok_or_else(|| Error::Invalid(format!("the PDF has no page {}", page + 1)))
    }

    /// Fails when the file is encrypted without one of these rights.
    fn allow(&self, rights: Permissions) -> Result<()> {
        match &self.doc.encryption_state {
            Some(state) if !state.permissions().intersects(rights) => Err(Error::NotAllowed),
            _ => Ok(()),
        }
    }

    fn add(&mut self, object: impl Into<Object>) -> ObjectId {
        let id = self.doc.add_object(object);
        self.touched.insert(id);
        id
    }

    /// A dictionary object to change; it goes into the update.
    fn dict_mut(&mut self, id: ObjectId) -> Result<&mut Dictionary> {
        self.touched.insert(id);
        Ok(self.doc.get_dictionary_mut(id)?)
    }

    fn catalog_id(&self) -> Result<ObjectId> {
        Ok(self.doc.trailer.get(b"Root")?.as_reference()?)
    }

    /// The new bytes, opened again and checked: the old pages, or the new ones after a change of pages.
    pub fn save(mut self) -> Result<Saved> {
        let state = self.doc.encryption_state.clone();
        let pages = pages::moved(&self.original, &self.pages(), &self.extracted_pages);
        let expected = self.pages().len();
        let bytes = if self.rewrite {
            pages::write(&mut self.doc, state.as_ref())?
        } else {
            let mut changed = Vec::new();
            for id in &self.touched {
                let mut object = self.doc.get_object(*id)?.clone();
                if let Some(state) = &state {
                    encrypt_object(state, *id, &mut object).map_err(|e| Error::Damaged(e.to_string()))?;
                }
                changed.push((*id, object));
            }
            let max_id = self.doc.max_id;
            // `lopdf` counts every offset from the header: what stands before it is set aside and put back.
            let mut old = std::mem::take(&mut self.bytes);
            let header = old.windows(5).position(|window| window == b"%PDF-").unwrap_or(0);
            let body = old.split_off(header);
            let mut update = IncrementalDocument::create_from(body, self.doc);
            let version = update.get_prev_documents().version.clone();
            // An old cross-reference stream's own keys (`W`, `Index`, `DecodeParms` …) must not describe the new one.
            let mut trailer = Dictionary::new();
            for key in [b"Root".as_slice(), b"Info", b"ID", b"Prev"] {
                if let Ok(value) = update.new_document.trailer.get(key) {
                    trailer.set(key, value.clone());
                }
            }
            // `lopdf` may have read a copy with more behind it: the table before is the one of these bytes. A hybrid
            // file keeps some objects in a stream only, which the newest trailer has to name.
            if let Some(start) = last_number(update.get_prev_documents_bytes(), "startxref") {
                trailer.set("Prev", start);
            }
            if let Some(stream) = last_number(update.get_prev_documents_bytes(), "/XRefStm") {
                trailer.set("XRefStm", stream);
            }
            let new = &mut update.new_document;
            new.version = version;
            new.max_id = max_id;
            new.trailer = trailer;
            new.objects.extend(changed);
            if let Some(state) = &state {
                let id = new.add_object(state.encode().map_err(|e| Error::Damaged(e.to_string()))?);
                new.trailer.set("Encrypt", id);
            }
            let mut out = Vec::new();
            update.save_to(&mut out)?;
            old.append(&mut out);
            old
        };
        let password = self.password.as_deref();
        check(&bytes, password, expected)?;
        let extracted = match self.extracted.take() {
            Some(mut doc) => {
                let bytes = pages::write(&mut doc, state.as_ref())?;
                check(&bytes, password, self.extracted_pages.len())?;
                Some(bytes)
            }
            None => None,
        };
        Ok(Saved { bytes, pages, extracted })
    }
}

/// Opens `bytes` with the engine of the viewer and checks the number of pages.
pub fn check(bytes: &[u8], password: Option<&str>, pages: usize) -> Result<Engine> {
    let doc = Engine::open(bytes.to_vec(), password).map_err(|error| Error::Check(format!("{error:?}")))?;
    if doc.page_count() == pages {
        Ok(doc)
    } else {
        Err(Error::Check(format!("{} pages instead of {pages}", doc.page_count())))
    }
}

/// Opens `bytes`, makes the change, saves and checks the result.
pub fn apply(bytes: &[u8], password: Option<&str>, change: &Change) -> Result<Saved> {
    let mut pdf = Pdf::open(bytes, password)?;
    make(&mut pdf, change)?;
    pdf.save()
}

fn make(pdf: &mut Pdf, change: &Change) -> Result<()> {
    match change.clone() {
        Change::AddMarkup { page, kind, quads, color, contents } => {
            pdf.add_markup(page, kind, &quads, color, contents.as_deref()).map(drop)?
        }
        Change::SetColor { annotation, color } => pdf.set_color(annotation, color)?,
        Change::SetContents { annotation, contents } => pdf.set_contents(annotation, &contents)?,
        Change::DeleteAnnotation { annotation } => pdf.delete_annotation(annotation)?,
        Change::AddLink { page, rects, target } => pdf.add_link(page, &rects, &target).map(drop)?,
        Change::SetLinkTarget { link, target } => pdf.set_link_target(link, &target)?,
        Change::DeleteLink { link } => pdf.delete_annotation(link)?,
        Change::InsertBlankPage { at } => pdf.insert_blank_page(at)?,
        Change::InsertPages { at, bytes } => pdf.insert_pages(at, &bytes)?,
        Change::AppendFile { bytes } => pdf.append_file(&bytes)?,
        Change::MovePages { pages, to } => pdf.move_pages(&pages, to)?,
        Change::RotatePages { pages, degrees } => pdf.rotate_pages(&pages, degrees)?,
        Change::DeletePages { pages } => pdf.delete_pages(&pages)?,
        Change::ExtractPages { pages } => pdf.extract_pages(&pages)?,
        Change::AddOutline { at, place, title, destination } => pdf.add_outline(&at, place, &title, &destination)?,
        Change::RenameOutline { at, title } => pdf.rename_outline(&at, &title)?,
        Change::DeleteOutline { at } => pdf.delete_outline(&at)?,
        Change::MoveOutline { from, to, place } => pdf.move_outline(&from, &to, place)?,
        Change::SetPageLabels { ranges } => pdf.set_page_labels(&ranges)?,
        Change::Together(changes) => {
            for change in &changes {
                make(pdf, change)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod edit_tests;
