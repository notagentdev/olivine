use std::fs::File;
use std::io::Write as _;
use std::time::Duration;

use tempfile::tempdir;
use zip::write::SimpleFileOptions;

use super::*;

const OFFICE: ExtractKinds = ExtractKinds { office: true, pdf: false, images: false };

fn docx(path: &Path, text: &str) {
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("word/document.xml", options).unwrap();
    write!(
        zip,
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
        <w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#
    )
    .unwrap();
    zip.finish().unwrap();
}

#[test]
fn docx_cache_reuses_text_until_size_or_modified_time_changes() {
    let dir = tempdir().unwrap();
    let cache = TextCache::new(dir.path());
    let path = VaultPath::new("mini.docx").unwrap();
    let file = path.to_fs(dir.path());
    let files = [(path.clone(), file.clone())];
    let read = || cache.read_all(&files, OFFICE, None, &AtomicBool::new(false));
    docx(&file, "first");
    assert!(!cache.folder.exists());
    assert_eq!(read(), [(path.clone(), "first".into())]);
    assert!(cache.cache_file(&path).is_file());
    assert_eq!(read(), [(path.clone(), "first".into())]);
    assert_eq!(cache.reads.load(Ordering::Relaxed), 1);

    let modified = fs::metadata(&file).unwrap().modified().unwrap();
    docx(&file, "longer");
    File::options().write(true).open(&file).unwrap().set_modified(modified).unwrap();
    assert_eq!(read(), [(path.clone(), "longer".into())]);
    docx(&file, "second");
    File::options().write(true).open(&file).unwrap().set_modified(modified + Duration::from_secs(5)).unwrap();
    assert_eq!(read(), [(path, "second".into())]);
    assert_eq!(cache.reads.load(Ordering::Relaxed), 3);
}

#[test]
fn cache_write_and_removal_errors_do_not_lose_extracted_text() {
    let dir = tempdir().unwrap();
    let cache = TextCache::new(dir.path());
    let path = VaultPath::new("mini.docx").unwrap();
    let file = path.to_fs(dir.path());
    docx(&file, "résumé");
    fs::create_dir_all(cache.cache_file(&path)).unwrap();
    cache.forget(&path);
    let image = VaultPath::new("broken.png").unwrap();
    let broken = image.to_fs(dir.path());
    fs::write(&broken, "not an image").unwrap();
    let files = [(path.clone(), file), (image, broken)];
    let kinds = ExtractKinds { images: true, ..OFFICE };
    assert_eq!(cache.read_all(&files, kinds, None, &AtomicBool::new(false)), [(path, "résumé".into())]);
    assert_eq!(cache.reads.load(Ordering::Relaxed), 2);
}

#[test]
fn disabled_kinds_and_cancel_skip_extraction() {
    let dir = tempdir().unwrap();
    let cache = TextCache::new(dir.path());
    let files = ["mini.docx", "sheet.xlsx", "broken.pdf", "image.png", "note.md"].map(|name| {
        let file = dir.path().join(name);
        fs::write(&file, "not a PDF").unwrap();
        (VaultPath::new(name).unwrap(), file)
    });
    let cancel = AtomicBool::new(true);
    assert!(cache.read_all(&files, OFFICE, None, &cancel).is_empty());
    cancel.store(false, Ordering::Relaxed);
    assert!(cache.read_all(&files, ExtractKinds::default(), None, &cancel).is_empty());
    assert_eq!(cache.reads.load(Ordering::Relaxed), 0);
    let pdf = ExtractKinds { pdf: true, ..Default::default() };
    assert!(cache.read_all(&files, pdf, None, &cancel).is_empty());
    assert_eq!(cache.reads.load(Ordering::Relaxed), 1);
    assert!(!cache.folder.exists());
}

#[test]
fn broken_pdf_is_left_out_and_forget_removes_cached_docx() {
    let dir = tempdir().unwrap();
    let cache = TextCache::new(dir.path());
    let path = VaultPath::new("mini.docx").unwrap();
    let file = path.to_fs(dir.path());
    docx(&file, "kept");
    let broken = dir.path().join("broken.pdf");
    fs::write(&broken, "not a PDF").unwrap();
    let files = [(VaultPath::new("broken.pdf").unwrap(), broken), (path.clone(), file)];
    let kinds = ExtractKinds { pdf: true, ..OFFICE };
    assert_eq!(cache.read_all(&files, kinds, None, &AtomicBool::new(false)), [(path.clone(), "kept".into())]);
    assert_eq!(cache.reads.load(Ordering::Relaxed), 2);
    assert!(cache.cache_file(&path).exists());
    cache.forget(&path);
    assert!(!cache.cache_file(&path).exists());
}
