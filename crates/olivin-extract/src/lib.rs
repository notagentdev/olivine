//! The text of files that are not notes: PDF, Word, Excel and pictures. See `docs/contracts.md`,
//! "Stage 11, third set".

mod ocr;
mod office;

pub use ocr::Ocr;

use std::fmt::Display;
use std::path::Path;
use std::{fs, io};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Pdf,
    Docx,
    Xlsx,
    Image,
}

pub fn kind_of(path: &Path) -> Option<Kind> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "pdf" => Some(Kind::Pdf),
        "docx" => Some(Kind::Docx),
        "xlsx" => Some(Kind::Xlsx),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => Some(Kind::Image),
        _ => None,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExtractError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("cannot read text: {0}")]
    Unreadable(String),
    #[error("text recognition models are missing")]
    NoModels,
    #[error("cannot download text recognition models: {0}")]
    Download(String),
}

pub fn extract(path: &Path, kind: Kind, ocr: Option<&Ocr>) -> Result<String, ExtractError> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("not a regular file").into());
    }
    if kind == Kind::Image && ocr.is_none() {
        return Err(ExtractError::NoModels);
    }

    let bytes = fs::read(path)?;
    match kind {
        Kind::Pdf => pdf(&bytes),
        Kind::Docx => office::docx(&bytes),
        Kind::Xlsx => office::xlsx(&bytes),
        Kind::Image => ocr.ok_or(ExtractError::NoModels)?.extract(&bytes),
    }
}

fn pdf(bytes: &[u8]) -> Result<String, ExtractError> {
    use pdf_extract::{Document, PlainTextOutput, output_doc_page};

    std::panic::catch_unwind(|| {
        let mut document = Document::load_mem(bytes).map_err(unreadable)?;
        if document.is_encrypted() {
            document.decrypt("").map_err(unreadable)?;
        }
        let mut text = String::new();
        let mut page_text = String::new();
        for (index, page) in document.get_pages().into_keys().enumerate() {
            output_doc_page(&document, &mut PlainTextOutput::new(&mut page_text), page).map_err(unreadable)?;
            if index != 0 {
                text.push('\n');
            }
            text.push_str(page_text.trim_matches(['\r', '\n']));
            page_text.clear();
        }
        Ok(text)
    })
    .map_err(|_| unreadable("the PDF parser panicked"))?
}

fn unreadable(error: impl Display) -> ExtractError {
    ExtractError::Unreadable(error.to_string())
}
