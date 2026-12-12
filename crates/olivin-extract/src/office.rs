use std::fmt::Write;
use std::io::{BufReader, Cursor};

use calamine::{Reader, Xlsx};
use quick_xml::{NsReader, escape::resolve_xml_entity, events::Event, name::ResolveResult};
use zip::ZipArchive;

use crate::{ExtractError, MAX_BYTES, unreadable};

pub(crate) fn docx(bytes: &[u8]) -> Result<String, ExtractError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(unreadable)?;
    let xml = archive.by_name("word/document.xml").map_err(unreadable)?;
    if xml.size() > MAX_BYTES {
        return Err(unreadable("word/document.xml is too large when decompressed"));
    }
    let mut reader = NsReader::from_reader(BufReader::new(xml));
    reader.config_mut().expand_empty_elements = true;
    let mut buffer = Vec::new();
    let mut paragraphs = Vec::<String>::new();
    let mut open = Vec::new();
    let mut in_text = false;
    loop {
        let (namespace, event) = reader.read_resolved_event_into(&mut buffer).map_err(unreadable)?;
        let word = matches!(namespace, ResolveResult::Bound(ns) if matches!(ns.as_ref(),
            b"http://schemas.openxmlformats.org/wordprocessingml/2006/main" | b"http://purl.oclc.org/ooxml/wordprocessingml/main"
        ));
        let paragraph = open.last().and_then(|&index| paragraphs.get_mut(index));
        match event {
            Event::Start(tag) if word => match tag.local_name().as_ref() {
                b"p" => {
                    open.push(paragraphs.len());
                    paragraphs.push(String::new());
                }
                b"t" => in_text = true,
                b"tab" => {
                    if let Some(paragraph) = paragraph {
                        paragraph.push('\t');
                    }
                }
                b"br" | b"cr" => {
                    if let Some(paragraph) = paragraph {
                        paragraph.push(' ');
                    }
                }
                _ => {}
            },
            Event::End(tag) if word => match tag.local_name().as_ref() {
                b"p" => {
                    open.pop();
                }
                b"t" => in_text = false,
                _ => {}
            },
            Event::Text(text) if in_text => {
                if let Some(paragraph) = paragraph {
                    paragraph.push_str(&text.xml10_content().map_err(unreadable)?);
                }
            }
            Event::CData(text) if in_text => {
                if let Some(paragraph) = paragraph {
                    paragraph.push_str(&text.xml10_content().map_err(unreadable)?);
                }
            }
            Event::GeneralRef(reference) if in_text => {
                if let Some(paragraph) = paragraph {
                    if let Some(c) = reference.resolve_char_ref().map_err(unreadable)? {
                        paragraph.push(c);
                    } else {
                        let name = reference.decode().map_err(unreadable)?;
                        paragraph.push_str(resolve_xml_entity(&name).ok_or_else(|| unreadable("unknown XML entity"))?);
                    }
                }
            }
            Event::Eof if open.is_empty() => return Ok(paragraphs.join("\n")),
            Event::Eof => return Err(unreadable("unclosed Word paragraph")),
            _ => {}
        }
        buffer.clear();
    }
}

pub(crate) fn xlsx(bytes: &[u8]) -> Result<String, ExtractError> {
    let mut workbook: Xlsx<_> = calamine::open_workbook_from_rs(Cursor::new(bytes)).map_err(unreadable)?;
    let mut text = String::new();
    let mut first_row = true;
    for sheet in workbook.sheet_names() {
        let range = workbook.worksheet_range(&sheet).map_err(unreadable)?;
        for row in range.rows() {
            if !first_row {
                text.push('\n');
            }
            first_row = false;
            for (index, cell) in row.iter().enumerate() {
                if index != 0 {
                    text.push('\t');
                }
                write!(text, "{cell}").map_err(unreadable)?;
            }
        }
    }
    Ok(text)
}
