//! In-memory EPUB packages. All paths are book URLs, never host file names.
mod package;

use futures_lite::{AsyncReadExt, future::block_on, io::Cursor};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, Options, Parser, TagEnd};
use regex::RegexBuilder;
use std::{collections::HashMap, ops::Range};

#[derive(Debug, thiserror::Error)]
pub enum EpubError {
    #[error("Cannot read EPUB archive: {0}")]
    Zip(#[from] async_zip::error::ZipError),
    #[error("Cannot read EPUB: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid EPUB XML: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("Missing or invalid EPUB file: {0}")]
    Missing(String),
    #[error("Invalid EPUB: {0}")]
    Invalid(&'static str),
    #[error("This book is encrypted. DRM-protected books cannot be read.")]
    Encrypted,
}

#[derive(Debug)]
pub struct Book {
    pub title: String,
    pub author: String,
    pub language: String,
    chapters: Vec<Chapter>,
    toc: Vec<TocItem>,
    files: HashMap<String, Vec<u8>>,
}

#[derive(Debug)]
pub struct Chapter {
    pub href: String,
    pub title: String,
    pub markdown: String,
    anchors: HashMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TocItem {
    pub title: String,
    pub chapter: usize,
    pub anchor: Option<String>,
    pub depth: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub chapter: usize,
    /// Byte range in the chapter's Markdown, including any intervening formatting.
    pub range: Range<usize>,
}

/// A small file that unpacks to more than this is taken for a hostile one.
const MOST_MEMORY: u64 = 4 << 30;
/// The least size of a file in the directory of an archive.
const DIRECTORY_ENTRY: usize = 46;

/// How many files a ZIP64 archive says it has.
fn zip64_files(bytes: &[u8]) -> Option<u64> {
    let number = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at.checked_add(8)?)?.try_into().ok()?));
    let from_end = bytes.windows(4).rev().take(65_580).position(|s| s == b"PK\x06\x07")?;
    let locator = bytes.len().checked_sub(from_end + 4)?;
    let record = usize::try_from(number(locator + 8)?).ok()?;
    number(record.checked_add(32)?)
}

impl Book {
    pub fn open(bytes: &[u8]) -> Result<Self, EpubError> {
        // async_zip reserves the ZIP64 directory's declared count before reading entries.
        if zip64_files(bytes).is_some_and(|count| count > (bytes.len() / DIRECTORY_ENTRY) as u64) {
            return Err(EpubError::Invalid("damaged ZIP directory"));
        }
        block_on(async {
            // Bound actual output, not just sizes supplied by the central directory.
            let mut remaining = MOST_MEMORY;
            let mut zip = async_zip::base::read::seek::ZipFileReader::new(Cursor::new(bytes)).await?;
            let mut files = HashMap::new();
            for i in 0..zip.file().entries().len() {
                let mut reader = zip.reader_with_entry(i).await?;
                let name = reader.entry().filename().as_str()?.to_owned();
                let mut data = Vec::new();
                (&mut reader).take(remaining + 1).read_to_end(&mut data).await?;
                remaining = remaining.checked_sub(data.len() as u64).ok_or(EpubError::Invalid("book too large"))?;
                if reader.compute_hash() != reader.entry().crc32()
                    || reader.entry().uncompressed_size() != data.len() as u64
                {
                    return Err(EpubError::Invalid("damaged ZIP entry"));
                }
                files.insert(name, data);
            }
            package::read(files)
        })
    }

    pub fn chapters(&self) -> &[Chapter] {
        &self.chapters
    }
    pub fn toc(&self) -> &[TocItem] {
        &self.toc
    }
    pub fn resource(&self, href: &str) -> Option<&[u8]> {
        self.files.get(decode(href).as_str()).map(Vec::as_slice)
    }

    pub fn find(&self, query: &str, case: bool) -> Vec<Hit> {
        if query.is_empty() {
            return Vec::new();
        }
        let Ok(pattern) = RegexBuilder::new(&regex::escape(query)).case_insensitive(!case).build() else {
            return Vec::new();
        };
        let mut hits = Vec::new();
        for (chapter, item) in self.chapters.iter().enumerate() {
            let (text, map) = item.visible(0..item.markdown.len());
            for found in pattern.find_iter(&text) {
                if let (Some(start), Some(end)) = (map.get(found.start()), map.get(found.end() - 1)) {
                    hits.push(Hit { chapter, range: *start..end + 1 });
                }
            }
        }
        hits
    }
}

fn decode(value: &str) -> String {
    percent_decode_str(value).decode_utf8_lossy().into_owned()
}

impl Chapter {
    pub fn anchor(&self, id: &str) -> Option<usize> {
        self.anchors.get(id).copied()
    }

    /// Resolve a quoted passage without searching unrelated chapters.
    pub fn first_match(&self, quote: &str) -> Option<Range<usize>> {
        if quote.is_empty() {
            return None;
        }
        let (text, map) = self.visible(0..self.markdown.len());
        let start = text.find(quote)?;
        Some(*map.get(start)?..map.get(start + quote.len() - 1)? + 1)
    }

    pub fn selected_text(&self, range: Range<usize>) -> String {
        self.visible(range).0
    }

    // Keep source byte positions while skipping formatting and link destinations.
    fn visible(&self, range: Range<usize>) -> (String, Vec<usize>) {
        let mut text = String::new();
        let mut map = Vec::new();
        let mut newline = false;
        for (event, span) in Parser::new_ext(&self.markdown, Options::ENABLE_TABLES).into_offset_iter() {
            if span.start >= range.end {
                break;
            }
            match event {
                Event::Text(_) | Event::Code(_) => {
                    let mut start = span.start.max(range.start);
                    let mut end = span.end.min(range.end);
                    if matches!(event, Event::Code(_))
                        && let Some(src) = self.markdown.get(span.clone())
                    {
                        let ticks = src.len() - src.trim_start_matches('`').len();
                        start = start.max(span.start + ticks);
                        end = end.min(span.end - ticks);
                    }
                    if let Some(part) = self.markdown.get(start..end).filter(|s| !s.is_empty()) {
                        if newline && !text.is_empty() {
                            text.push('\n');
                            map.push(start.saturating_sub(1));
                        }
                        newline = false;
                        text.push_str(part);
                        map.extend(start..end);
                    }
                }
                Event::SoftBreak
                | Event::HardBreak
                | Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::TableCell) => {
                    newline = true
                }
                _ => {}
            }
        }
        (text, map)
    }
}

#[cfg(test)]
mod tests;
