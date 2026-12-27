use std::cell::Cell;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::Path;

use image::{Rgb, RgbImage};
use olivin_extract::{ExtractError, Kind, Ocr, extract, kind_of};
use tempfile::tempdir;
use zip::write::SimpleFileOptions;

#[test]
fn extensions_are_case_insensitive() {
    for (extension, kind) in [
        ("pdf", Kind::Pdf),
        ("docx", Kind::Docx),
        ("xlsx", Kind::Xlsx),
        ("png", Kind::Image),
        ("jpg", Kind::Image),
        ("jpeg", Kind::Image),
        ("webp", Kind::Image),
        ("gif", Kind::Image),
        ("bmp", Kind::Image),
    ] {
        assert_eq!(kind_of(Path::new(&format!("file.{extension}"))), Some(kind));
        assert_eq!(kind_of(Path::new(&format!("file.{}", extension.to_uppercase()))), Some(kind));
    }
    assert_eq!(kind_of(Path::new("file")), None);
    assert_eq!(kind_of(Path::new("file.md")), None);
}

fn pdf(media_box: &str) -> Result<String, std::fmt::Error> {
    let stream = |word| {
        let content = format!("BT /F1 14 Tf 40 100 Td ({word}) Tj ET\n");
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len())
    };
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        format!("<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 {media_box} >>"),
        "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 6 0 R >>".into(),
        "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 7 0 R >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        stream("Hello PDF"),
        stream("Second page"),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = String::new();
    for (index, object) in objects.iter().enumerate() {
        writeln!(offsets, "{:010} 00000 n ", pdf.len())?;
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1)?;
    }
    let xref = pdf.len();
    let size = objects.len() + 1;
    writeln!(
        pdf,
        "xref\n0 {size}\n0000000000 65535 f \n{offsets}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    )?;
    Ok(pdf)
}

#[test]
fn pdf_joins_pages_with_a_newline() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("good.pdf");
    fs::write(&path, pdf("/MediaBox [0 0 300 300]").unwrap()).unwrap();
    assert_eq!(extract(&path, Kind::Pdf, None).unwrap(), "Hello PDF\nSecond page");
}

#[test]
fn invalid_pdf_encryption_does_not_expose_page_text() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("locked.pdf");
    let contents = pdf("/MediaBox [0 0 300 300]").unwrap().replace("/Root 1 0 R", "/Root 1 0 R /Encrypt 5 0 R");
    fs::write(&path, contents).unwrap();
    assert!(matches!(extract(&path, Kind::Pdf, None), Err(ExtractError::Unreadable(_))));
}

#[test]
fn broken_pdf_returns_unreadable() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("broken.pdf");
    for contents in ["not a PDF".into(), pdf("").unwrap()] {
        fs::write(&path, contents).unwrap();
        assert!(matches!(extract(&path, Kind::Pdf, None), Err(ExtractError::Unreadable(_))));
    }
}

fn zip_file(path: &Path, entries: &[(&str, &str)]) -> zip::result::ZipResult<()> {
    let mut zip = zip::ZipWriter::new(File::create(path)?);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, contents) in entries {
        zip.start_file(*name, options)?;
        zip.write_all(contents.as_bytes())?;
    }
    zip.finish()?;
    Ok(())
}

#[test]
fn docx_reads_paragraphs_and_preserves_run_text() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mini.docx");
    zip_file(
        &path,
        &[(
            "word/document.xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<word:document xmlns:word="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <word:body>
    <word:p><word:r><word:t xml:space="preserve">Word &amp; </word:t></word:r><word:r><word:t>café</word:t></word:r></word:p>
    <word:p/>
    <word:p><word:r><word:t>&#x3C;hi&#62;</word:t><word:tab/><word:t><![CDATA[raw&text]]></word:t></word:r></word:p>
  </word:body>
</word:document>"#,
        )],
    ).unwrap();
    assert_eq!(extract(&path, Kind::Docx, None).unwrap(), "Word & café\n\n<hi>\traw&text");
}

#[test]
fn xlsx_reads_every_sheet_in_order() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mini.xlsx");
    let entries = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
</Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="First" sheetId="1" r:id="rId1"/><sheet name="Second" sheetId="2" r:id="rId2"/></sheets>
</workbook>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<sheetData>
  <row r="1"><c r="A1" t="inlineStr"><is><t>Apple</t></is></c><c r="B1"><v>42</v></c></row>
  <row r="2"><c r="B2" t="inlineStr"><is><t>Pear</t></is></c></row>
</sheetData></worksheet>"#,
        ),
        (
            "xl/worksheets/sheet2.xml",
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Orange</t></is></c></row></sheetData>
</worksheet>"#,
        ),
    ];
    zip_file(&path, &entries).unwrap();
    assert_eq!(extract(&path, Kind::Xlsx, None).unwrap(), "Apple\t42\n\tPear\nOrange");
}

#[test]
fn missing_files_and_directories_report_io_even_without_models() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("图.png");
    assert!(
        matches!(extract(&path, Kind::Image, None), Err(ExtractError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound)
    );
    fs::create_dir(&path).unwrap();
    assert!(matches!(extract(&path, Kind::Image, None), Err(ExtractError::Io(_))));
}

#[test]
fn unrelated_zip_is_not_an_empty_office_document() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("empty.zip");
    zip_file(&path, &[("notes.txt", "not the document")]).unwrap();
    for kind in [Kind::Docx, Kind::Xlsx] {
        assert!(matches!(extract(&path, kind, None), Err(ExtractError::Unreadable(_))), "{kind:?}");
    }
}

#[test]
fn strict_word_document_separates_breaks_and_ignores_foreign_text() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("章 1.docx");
    let xml = r#"<w:document xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main" xmlns:x="urn:other">
        <w:body><w:p><w:r><w:t>甲</w:t><w:br/><x:t>skip</x:t><w:t>乙</w:t><w:cr/><w:t>😀</w:t></w:r></w:p></w:body>
    </w:document>"#;
    zip_file(&path, &[("word/document.xml", xml)]).unwrap();
    assert_eq!(extract(&path, Kind::Docx, None).unwrap(), "甲 乙 😀");
}

#[test]
fn word_ignores_text_cdata_and_entities_outside_paragraphs() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.docx");
    let xml = r#"<w:document xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main">
        <w:t>outside<![CDATA[hidden]]>&amp;</w:t><w:p><w:t><![CDATA[猫 & 犬]]></w:t></w:p></w:document>"#;
    zip_file(&path, &[("word/document.xml", xml)]).unwrap();
    assert_eq!(extract(&path, Kind::Docx, None).unwrap(), "猫 & 犬");
}

/// More than the 50 MB a file could have before.
const LARGE: usize = 50 * 1024 * 1024 + 1;

#[test]
fn word_reads_more_than_50_megabytes_of_xml() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("large.docx");
    let xml = format!(
        r#"<w:document xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main">{}<w:p><w:t>found</w:t></w:p></w:document>"#,
        " ".repeat(LARGE)
    );
    zip_file(&path, &[("word/document.xml", &xml)]).unwrap();
    assert_eq!(extract(&path, Kind::Docx, None).unwrap(), "found");
}

#[test]
fn truncated_word_paragraph_does_not_return_partial_text() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("partial.docx");
    let xml = r#"<w:p xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main"><w:r><w:t>partial</w:t>"#;
    zip_file(&path, &[("word/document.xml", xml)]).unwrap();
    assert!(matches!(extract(&path, Kind::Docx, None), Err(ExtractError::Unreadable(_))));
}

#[test]
fn reads_a_file_of_more_than_50_megabytes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("large.docx");
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("word/media/film.bin", stored).unwrap();
    zip.write_all(&vec![0; LARGE]).unwrap();
    zip.start_file("word/document.xml", stored).unwrap();
    let xml = r#"<w:p xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main"><w:t>found</w:t></w:p>"#;
    zip.write_all(xml.as_bytes()).unwrap();
    zip.finish().unwrap();
    assert!(fs::metadata(&path).unwrap().len() > LARGE as u64);
    assert_eq!(extract(&path, Kind::Docx, None).unwrap(), "found");
}

#[test]
fn image_without_models_returns_no_models() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("image.png");
    RgbImage::new(1, 1).save(&path).unwrap();
    assert!(matches!(extract(&path, Kind::Image, None), Err(ExtractError::NoModels)));
}

#[test]
fn model_presence_requires_two_regular_files() {
    fn shareable<T: Send + Sync>() {}
    shareable::<Ocr>();

    let dir = tempdir().unwrap();
    let [detection, recognition] = Ocr::MODEL_FILES.map(|name| dir.path().join(name));
    fs::write(detection, "not a model").unwrap();
    fs::create_dir(&recognition).unwrap();
    assert!(!Ocr::present(dir.path()));
    assert!(matches!(Ocr::load(dir.path()), Err(ExtractError::NoModels)));
    fs::remove_dir(&recognition).unwrap();
    fs::write(recognition, "not a model").unwrap();
    assert!(Ocr::present(dir.path()));
    assert!(matches!(Ocr::load(dir.path()), Err(ExtractError::Unreadable(_))));
}

#[test]
#[ignore = "downloads 12 MB of OCR models"]
fn downloads_models_and_reads_hello() {
    let dir = tempdir().unwrap();
    let models = dir.path().join("models");
    let progress = Cell::new((0, 0));
    Ocr::download(&models, &|bytes, total| {
        let (previous, previous_total) = progress.get();
        assert!(previous <= bytes && bytes <= total);
        assert!(previous_total == 0 || previous_total == total);
        progress.set((bytes, total));
    })
    .unwrap();
    let (bytes, total) = progress.get();
    assert_eq!(bytes, total);
    assert!(total > 0);
    assert!(Ocr::present(&models));
    let ocr = Ocr::load(&models).unwrap();

    let h = ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"];
    let e = ["#####", "#....", "#....", "####.", "#....", "#....", "#####"];
    let l = ["#....", "#....", "#....", "#....", "#....", "#....", "#####"];
    let o = [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."];
    let mut image = RgbImage::from_pixel(296, 120, Rgb([255; 3]));
    for (letter, glyph) in [h, e, l, l, o].into_iter().enumerate() {
        for (row, pattern) in glyph.into_iter().enumerate() {
            for (column, pixel) in pattern.bytes().enumerate() {
                if pixel == b'#' {
                    let x = 32 + 8 * (letter * 6 + column) as u32;
                    let y = 32 + 8 * row as u32;
                    for dy in 0..8 {
                        for dx in 0..8 {
                            image.put_pixel(x + dx, y + dy, Rgb([0; 3]));
                        }
                    }
                }
            }
        }
    }
    let path = dir.path().join("hello.png");
    image.save(&path).unwrap();
    let text = extract(&path, Kind::Image, Some(&ocr)).unwrap();
    println!("OCR read: {text:?}");
    assert!(text.to_ascii_uppercase().contains("HELL"));
}
