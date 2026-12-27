//! Files made here, changed, and read again with the engine of the viewer: what was changed is there, everything else
//! stays, and the bytes that a change did not touch keep their old place or their old value.

use lopdf::{EncryptionState, EncryptionVersion, Object, ObjectId, Permissions, Stream, dictionary, text_string};
use olivin_pdf::engine::Document as Engine;
use olivin_pdf::{Destination, LabelRange, LinkTarget, PdfRect};

use crate::{Change, Error, Markup, Moved, Place, Target, apply, check};

fn save(doc: &mut lopdf::Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("a file made here saves");
    bytes
}

fn modern(doc: &mut lopdf::Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    doc.save_modern(&mut bytes).expect("a file made here saves");
    bytes
}

fn content(i: usize) -> Stream {
    Stream::new(dictionary! {}, format!("BT /F1 12 Tf 20 40 Td (Page {}) Tj ET", i).into_bytes())
}

/// `pages` pages, one flat page tree that carries the media box and the font for all of them.
fn flat(pages: usize) -> lopdf::Document {
    let mut doc = lopdf::Document::with_version("1.7");
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let root = doc.new_object_id();
    let ids: Vec<ObjectId> = (0..pages)
        .map(|i| {
            let stream = doc.add_object(content(i + 1));
            doc.add_object(dictionary! { "Type" => "Page", "Parent" => root, "Contents" => stream })
        })
        .collect();
    insert_pages(&mut doc, root, &ids);
    let catalog = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => root,
        "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
    });
    doc.trailer.set("Root", catalog);
    doc
}

fn insert_pages(doc: &mut lopdf::Document, node: ObjectId, kids: &[ObjectId]) {
    let count = i64::try_from(kids.len()).expect("few pages");
    let kids: Vec<Object> = kids.iter().map(|&id| Object::from(id)).collect();
    doc.objects.insert(node, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into());
}

/// Four pages under two intermediate nodes: the page tree has levels.
fn nested() -> lopdf::Document {
    let mut doc = lopdf::Document::with_version("1.7");
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let root = doc.new_object_id();
    let mut groups = Vec::new();
    for group in 0..2 {
        let node = doc.new_object_id();
        let ids: Vec<ObjectId> = (0..2)
            .map(|i| {
                let stream = doc.add_object(content(1 + group * 2 + i));
                doc.add_object(
                    dictionary! { "Type" => "Page", "Parent" => node, "Contents" => stream, "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } } },
                )
            })
            .collect();
        insert_pages(&mut doc, node, &ids);
        groups.push(node);
    }
    insert_pages(&mut doc, root, &groups);
    let catalog = doc.add_object(dictionary! {
        "Type" => "Catalog", "Pages" => root,
        "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()],
    });
    doc.trailer.set("Root", catalog);
    doc
}

/// Pages with a rotation and a crop box of their own.
fn turned() -> lopdf::Document {
    let mut doc = flat(2);
    let pages: Vec<ObjectId> = doc.page_iter().collect();
    for (page, rotation) in pages.into_iter().zip([90, 180]) {
        doc.get_dictionary_mut(page).expect("a page").set("Rotate", rotation);
        doc.get_dictionary_mut(page)
            .expect("a page")
            .set("CropBox", vec![10.into(), 20.into(), 160.into(), 280.into()]);
    }
    doc
}

/// Four pages and an outline of two levels.
fn outlined() -> lopdf::Document {
    let mut doc = flat(4);
    let pages: Vec<ObjectId> = doc.page_iter().collect();
    let dest = |i: usize| Object::Array(vec![Object::from(pages[i]), "Fit".into()]);
    let root = doc.new_object_id();
    let first = doc.new_object_id();
    let child = doc.new_object_id();
    let second = doc.new_object_id();
    let (d0, d1, d2) = (dest(0), dest(1), dest(2));
    doc.objects.insert(
        first,
        dictionary! { "Title" => text_string("Chapter 1"), "Parent" => root, "Dest" => d0,
        "First" => child, "Last" => child, "Count" => 1, "Next" => second }
        .into(),
    );
    doc.objects
        .insert(child, dictionary! { "Title" => text_string("Section 1.1"), "Parent" => first, "Dest" => d1 }.into());
    doc.objects.insert(
        second,
        dictionary! { "Title" => text_string("Chapter 2"), "Parent" => root, "Prev" => first, "Dest" => d2 }.into(),
    );
    doc.objects
        .insert(root, dictionary! { "Type" => "Outlines", "First" => first, "Last" => second, "Count" => 3 }.into());
    doc.catalog_mut().expect("a catalog").set("Outlines", root);
    doc
}

fn texts(doc: &Engine) -> Vec<String> {
    (0..doc.page_count()).map(|page| doc.glyphs(page).iter().map(|glyph| glyph.text.as_str()).collect()).collect()
}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> PdfRect {
    PdfRect { x0, y0, x1, y1 }
}

fn near(a: PdfRect, b: PdfRect) -> bool {
    (a.x0 - b.x0).abs() < 0.05 && (a.y0 - b.y0).abs() < 0.05 && (a.x1 - b.x1).abs() < 0.05 && (a.y1 - b.y1).abs() < 0.05
}

fn outl_titles(engine: &Engine) -> Vec<String> {
    fn walk(items: &[olivin_pdf::OutlineItem], out: &mut Vec<String>) {
        for item in items {
            out.push(item.title.clone());
            walk(&item.children, out);
        }
    }
    let mut out = Vec::new();
    walk(&engine.outline(), &mut out);
    out
}

#[test]
fn a_highlight_and_an_underline_are_written_into_the_file() {
    let original = save(&mut flat(1));
    let before = Engine::open(original.clone(), None).expect("a file made here opens");
    let mark = rect(20., 100., 120., 120.);
    let saved = apply(
        &original,
        None,
        &Change::AddMarkup {
            page: 0,
            kind: Markup::Highlight,
            quads: vec![mark],
            color: [1., 0.8, 0.],
            contents: Some("Check this".into()),
        },
    )
    .expect("a highlight lands");
    let after = Engine::open(saved.bytes.clone(), None).expect("the changed file opens");
    assert_eq!(after.page_count(), 1);
    assert_eq!(after.page(0), before.page(0));
    assert_eq!(texts(&after), texts(&before));
    let marks = after.annotations(0);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].kind, "Highlight");
    assert_eq!(marks[0].contents.as_deref(), Some("Check this"));
    assert_eq!(marks[0].color, Some([1., 0.8, 0.]));
    assert_eq!(marks[0].quads.len(), 1);
    assert!(near(marks[0].quads[0], mark), "{} vs {mark:?}", marks[0].rect.x0);
    assert!(near(marks[0].rect, mark));

    // The same on a page that is turned and cropped: the place stays where the reader sees it.
    let original = save(&mut turned());
    let before = Engine::open(original.clone(), None).expect("a file made here opens");
    let mark = rect(10., 20., 60., 40.);
    let saved = apply(
        &original,
        None,
        &Change::AddMarkup {
            page: 0,
            kind: Markup::Underline,
            quads: vec![mark],
            color: [0., 0.5, 1.],
            contents: None,
        },
    )
    .expect("an underline lands");
    let after = Engine::open(saved.bytes.clone(), None).expect("the changed file opens");
    assert_eq!(after.page(0), before.page(0));
    assert_eq!(after.page(0).expect("a page").rotation, 90);
    assert_eq!(texts(&after), texts(&before));
    assert_eq!(after.annotations(0)[0].kind, "Underline");
    assert!(near(after.annotations(0)[0].quads[0], mark));
    assert_eq!(after.annotations(0)[0].contents, None);
}

#[test]
fn an_annotation_changes_its_colour_and_comment_and_is_deleted() {
    let original = save(&mut flat(2));
    let saved = apply(
        &original,
        None,
        &Change::AddMarkup {
            page: 1,
            kind: Markup::Highlight,
            quads: vec![rect(20., 100., 120., 120.)],
            color: [1., 0., 0.],
            contents: None,
        },
    )
    .expect("a highlight lands");
    let id = Engine::open(saved.bytes.clone(), None).expect("it opens").annotations(1)[0].id;

    let saved = apply(&saved.bytes, None, &Change::SetColor { annotation: id, color: [0., 1., 0.] }).expect("colour");
    let saved =
        apply(&saved.bytes, None, &Change::SetContents { annotation: id, contents: "Later".into() }).expect("comment");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(engine.page_count(), 2);
    assert!(engine.annotations(0).is_empty());
    assert_eq!(engine.annotations(1)[0].color, Some([0., 1., 0.]));
    assert_eq!(engine.annotations(1)[0].contents.as_deref(), Some("Later"));

    let saved = apply(&saved.bytes, None, &Change::DeleteAnnotation { annotation: id }).expect("delete");
    let engine = Engine::open(saved.bytes, None).expect("it opens");
    assert_eq!(engine.page_count(), 2);
    assert!(engine.annotations(1).is_empty());
    assert_eq!(texts(&engine), vec!["Page 1".to_string(), "Page 2".to_string()]);
}

#[test]
fn a_link_goes_to_a_page_a_file_and_an_address_and_can_change_and_go() {
    let original = save(&mut flat(3));
    let place = Destination { page: 2, left: Some(20.), top: Some(40.), zoom: None };
    let saved = apply(
        &original,
        None,
        &Change::AddLink { page: 0, rects: vec![rect(20., 100., 80., 110.)], target: Target::Page(place.clone()) },
    )
    .expect("a link lands");
    let saved = apply(
        &saved.bytes,
        None,
        &Change::AddLink {
            page: 0,
            rects: vec![rect(20., 80., 80., 90.)],
            target: Target::File { path: "notes/book.pdf".into(), page: Some(1), at: None },
        },
    )
    .expect("a file link lands");
    let saved = apply(
        &saved.bytes,
        None,
        &Change::AddLink {
            page: 0,
            rects: vec![rect(20., 60., 80., 70.)],
            target: Target::Uri("https://example.org".into()),
        },
    )
    .expect("an address link lands");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(engine.page_count(), 3);
    let links = engine.links(0);
    assert_eq!(links.len(), 3);
    assert_eq!(links[0].target, LinkTarget::Internal(place.clone()));
    assert_eq!(links[1].target, LinkTarget::File { path: "notes/book.pdf".into(), page: Some(1), at: None });
    assert_eq!(links[2].target, LinkTarget::Uri("https://example.org".into()));
    assert!(engine.annotations(0).is_empty());

    let id = links[0].id;
    let saved = apply(
        &saved.bytes,
        None,
        &Change::SetLinkTarget { link: id, target: Target::Uri("mailto:someone@example.org".into()) },
    )
    .expect("the target changes");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(engine.links(0)[0].target, LinkTarget::Uri("mailto:someone@example.org".into()));
    assert_eq!(engine.links(0).len(), 3);

    let saved = apply(&saved.bytes, None, &Change::DeleteLink { link: id }).expect("the link goes");
    let engine = Engine::open(saved.bytes, None).expect("it opens");
    assert_eq!(engine.links(0).len(), 2);
    assert_eq!(texts(&engine), vec!["Page 1".to_string(), "Page 2".to_string(), "Page 3".to_string()]);
}

#[test]
fn pages_are_moved_turned_deleted_and_extracted() {
    let original = save(&mut nested());
    let engine = Engine::open(original.clone(), None).expect("a file made here opens");
    assert_eq!(texts(&engine), vec!["Page 1", "Page 2", "Page 3", "Page 4"]);

    // One page of the first group to the end.
    let saved = apply(&original, None, &Change::MovePages { pages: vec![0], to: 4 }).expect("a page moves");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(texts(&engine), vec!["Page 2", "Page 3", "Page 4", "Page 1"]);
    assert_eq!(saved.pages[0], Moved::To(3));
    assert_eq!(saved.pages[1], Moved::To(0));

    // Two pages together to the front.
    let saved = apply(&saved.bytes, None, &Change::MovePages { pages: vec![2, 3], to: 0 }).expect("pages move");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(texts(&engine), vec!["Page 4", "Page 1", "Page 2", "Page 3"]);

    // A turn.
    let saved = apply(&saved.bytes, None, &Change::RotatePages { pages: vec![0, 2], degrees: 90 }).expect("pages turn");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(engine.page(0).expect("a page").rotation, 90);
    assert_eq!(engine.page(1).expect("a page").rotation, 0);
    assert_eq!(engine.page(2).expect("a page").rotation, 90);

    // One page into a file of its own, the rest stays.
    let saved = apply(&saved.bytes, None, &Change::ExtractPages { pages: vec![1] }).expect("a page is taken out");
    let extracted = saved.extracted.expect("the new file");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    let new = Engine::open(extracted, None).expect("the new file opens");
    assert_eq!(texts(&new), vec!["Page 1"]);
    assert_eq!(texts(&engine), vec!["Page 4", "Page 2", "Page 3"]);
    assert_eq!(engine.page(0).expect("a page").rotation, 90);
    assert_eq!(saved.pages[0], Moved::To(0));
    assert_eq!(saved.pages[1], Moved::Extracted(0));
    assert_eq!(saved.pages[2], Moved::To(1));

    // The last page cannot go: a file keeps one page.
    let one = save(&mut flat(1));
    assert!(matches!(apply(&one, None, &Change::DeletePages { pages: vec![0] }), Err(Error::Invalid(_))));
}

#[test]
fn pages_of_another_file_are_inserted_and_appended() {
    let original = save(&mut flat(2));
    let other = save(&mut flat(1));
    let saved = apply(&original, None, &Change::InsertBlankPage { at: 1 }).expect("a page is inserted");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(engine.page_count(), 3);
    assert_eq!(texts(&engine), vec!["Page 1".to_string(), String::new(), "Page 2".to_string()]);
    assert_eq!(saved.pages[1], Moved::To(2));

    let saved = apply(&saved.bytes, None, &Change::InsertPages { at: 0, bytes: other.clone() }).expect("pages come");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(texts(&engine), vec!["Page 1", "Page 1", "", "Page 2"]);
    assert_eq!(saved.pages[0], Moved::To(1));

    let saved = apply(&saved.bytes, None, &Change::AppendFile { bytes: other }).expect("a file is appended");
    let engine = Engine::open(saved.bytes, None).expect("it opens");
    assert_eq!(texts(&engine), vec!["Page 1", "Page 1", "", "Page 2", "Page 1"]);
    assert_eq!(saved.pages.len(), 4);

    assert!(matches!(
        apply(&original, None, &Change::AppendFile { bytes: b"not a pdf".to_vec() }),
        Err(Error::Damaged(_))
    ));
}

#[test]
fn outline_entries_are_added_renamed_moved_and_deleted() {
    let original = save(&mut outlined());
    let engine = Engine::open(original.clone(), None).expect("a file made here opens");
    assert_eq!(outl_titles(&engine), vec!["Chapter 1", "Section 1.1", "Chapter 2"]);
    assert_eq!(engine.outline()[0].children.len(), 1);

    let dest = |page| Destination { page, left: Some(10.), top: Some(20.), zoom: None };
    // A new top entry after Chapter 2.
    let saved = apply(
        &original,
        None,
        &Change::AddOutline { at: vec![1], place: Place::After, title: "Chapter 3".into(), destination: dest(3) },
    )
    .expect("an entry lands");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(outl_titles(&engine), vec!["Chapter 1", "Section 1.1", "Chapter 2", "Chapter 3"]);
    assert_eq!(texts(&engine), vec!["Page 1", "Page 2", "Page 3", "Page 4"]);

    // A child of Chapter 2.
    let saved = apply(
        &saved.bytes,
        None,
        &Change::AddOutline { at: vec![1], place: Place::Into, title: "Section 2.1".into(), destination: dest(2) },
    )
    .expect("a child lands");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    let top = engine.outline();
    assert_eq!(top.len(), 3);
    assert_eq!(top[1].children.len(), 1);
    assert_eq!(top[1].children[0].title, "Section 2.1");

    // Renamed.
    let saved = apply(&saved.bytes, None, &Change::RenameOutline { at: vec![0], title: "Intro".into() })
        .expect("it is renamed");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(engine.outline()[0].title, "Intro");
    assert_eq!(engine.outline()[0].children[0].title, "Section 1.1");

    // Chapter 3 before Intro.
    let saved = apply(&saved.bytes, None, &Change::MoveOutline { from: vec![2], to: vec![0], place: Place::Before })
        .expect("it moves");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(outl_titles(&engine), vec!["Chapter 3", "Intro", "Section 1.1", "Chapter 2", "Section 2.1"]);

    // Intro into Chapter 3.
    let saved = apply(&saved.bytes, None, &Change::MoveOutline { from: vec![1], to: vec![0], place: Place::Into })
        .expect("it moves in");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(outl_titles(&engine), vec!["Chapter 3", "Intro", "Section 1.1", "Chapter 2", "Section 2.1"]);
    assert_eq!(engine.outline()[0].children.len(), 1);
    assert_eq!(engine.outline()[0].children[0].title, "Intro");

    // Gone, with its child.
    let saved = apply(&saved.bytes, None, &Change::DeleteOutline { at: vec![1] }).expect("it goes");
    let engine = Engine::open(saved.bytes, None).expect("it opens");
    assert_eq!(outl_titles(&engine), vec!["Chapter 3", "Intro", "Section 1.1"]);

    // A file with no outline gets one.
    let plain = save(&mut flat(2));
    assert!(Engine::open(plain.clone(), None).expect("it opens").outline().is_empty());
    let saved = apply(
        &plain,
        None,
        &Change::AddOutline { at: vec![], place: Place::After, title: "Start".into(), destination: dest(1) },
    )
    .expect("an outline is made");
    let engine = Engine::open(saved.bytes, None).expect("it opens");
    assert_eq!(outl_titles(&engine), vec!["Start"]);

    assert!(matches!(
        apply(&original, None, &Change::RenameOutline { at: vec![9], title: "Nothing".into() }),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn page_labels_are_set_and_taken_away() {
    let original = save(&mut flat(4));
    let ranges = vec![
        LabelRange { start: 0, style: Some('r'), prefix: String::new(), first: 1 },
        LabelRange { start: 2, style: Some('A'), prefix: "App. ".into(), first: 1 },
    ];
    let saved = apply(&original, None, &Change::SetPageLabels { ranges: ranges.clone() }).expect("labels are set");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(engine.page_count(), 4);
    assert_eq!(engine.page(0).expect("a page").label.as_deref(), Some("i"));
    assert_eq!(engine.page(2).expect("a page").label.as_deref(), Some("App. A"));
    assert_eq!(engine.label_ranges(), ranges);
    assert_eq!(texts(&engine), vec!["Page 1", "Page 2", "Page 3", "Page 4"]);

    // A range that starts later gets a decimal range before it.
    let later = apply(
        &original,
        None,
        &Change::SetPageLabels { ranges: vec![LabelRange { start: 1, style: None, prefix: "Cover".into(), first: 1 }] },
    )
    .expect("labels are set");
    let engine = Engine::open(later.bytes, None).expect("it opens");
    assert_eq!(engine.page(0).expect("a page").label.as_deref(), Some("1"));
    assert_eq!(engine.page(1).expect("a page").label.as_deref(), Some("Cover"));

    // Away again.
    let saved = apply(&saved.bytes, None, &Change::SetPageLabels { ranges: Vec::new() }).expect("labels go");
    assert!(Engine::open(saved.bytes, None).expect("it opens").label_ranges().is_empty());

    for bad in [
        vec![LabelRange { start: 4, style: Some('D'), prefix: String::new(), first: 1 }],
        vec![LabelRange { start: 0, style: Some('D'), prefix: String::new(), first: 0 }],
        vec![LabelRange { start: 0, style: Some('z'), prefix: String::new(), first: 1 }],
        vec![
            LabelRange { start: 0, style: Some('D'), prefix: String::new(), first: 1 },
            LabelRange { start: 0, style: Some('r'), prefix: String::new(), first: 1 },
        ],
    ] {
        assert!(matches!(apply(&original, None, &Change::SetPageLabels { ranges: bad }), Err(Error::Invalid(_))));
    }
}

#[test]
fn a_change_that_the_format_allows_keeps_the_old_bytes() {
    let original = save(&mut flat(2));
    for change in [
        Change::AddMarkup {
            page: 0,
            kind: Markup::Highlight,
            quads: vec![rect(20., 100., 120., 120.)],
            color: [1., 1., 0.],
            contents: None,
        },
        Change::AddOutline {
            at: vec![],
            place: Place::After,
            title: "Start".into(),
            destination: Destination { page: 0, left: None, top: None, zoom: None },
        },
        Change::SetPageLabels {
            ranges: vec![LabelRange { start: 0, style: Some('D'), prefix: String::new(), first: 3 }],
        },
    ] {
        let saved = apply(&original, None, &change).expect("the change lands");
        assert!(saved.bytes.starts_with(&original), "{change:?} rewrites the file");
        assert!(saved.bytes.len() > original.len());
    }
    // Pages are rewritten: the old bytes do not survive as they were.
    let saved = apply(&original, None, &Change::RotatePages { pages: vec![0], degrees: 90 }).expect("the page turns");
    assert!(!saved.bytes.starts_with(&original));
}

#[test]
fn a_file_with_object_streams_can_be_changed() {
    let original = modern(&mut flat(2));
    let engine = Engine::open(original.clone(), None).expect("a file made here opens");
    assert_eq!(texts(&engine), vec!["Page 1", "Page 2"]);

    let saved = apply(
        &original,
        None,
        &Change::AddMarkup {
            page: 1,
            kind: Markup::Underline,
            quads: vec![rect(20., 100., 120., 120.)],
            color: [0., 0., 1.],
            contents: Some("Here".into()),
        },
    )
    .expect("a highlight lands in a compressed file");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(texts(&engine), vec!["Page 1", "Page 2"]);
    assert_eq!(engine.annotations(1)[0].contents.as_deref(), Some("Here"));

    let saved = apply(&saved.bytes, None, &Change::MovePages { pages: vec![0], to: 2 }).expect("a page moves");
    let engine = Engine::open(saved.bytes, None).expect("it opens");
    assert_eq!(texts(&engine), vec!["Page 2", "Page 1"]);
    assert_eq!(engine.annotations(0)[0].contents.as_deref(), Some("Here"));
}

#[test]
fn damaged_encrypted_and_forbidden_files_are_refused() {
    assert!(matches!(apply(b"not a pdf", None, &Change::InsertBlankPage { at: 0 }), Err(Error::Damaged(_))));
    let mut one = flat(1);
    let bytes = save(&mut one);
    let mut broken = bytes.clone();
    broken.truncate(bytes.len() / 2);
    assert!(matches!(crate::Pdf::open(&broken, None), Err(Error::Damaged(_))));

    let mut pdf = flat(2);
    pdf.trailer.set("ID", vec![Object::string_literal("0123456789abcdef"); 2]);
    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &pdf,
        owner_password: "owner",
        user_password: "reader",
        key_length: 128,
        permissions: Permissions::all(),
    })
    .expect("the file encrypts");
    pdf.encrypt(&state).expect("the file encrypts");
    let encrypted = save(&mut pdf);
    assert!(matches!(crate::Pdf::open(&encrypted, None), Err(Error::Encrypted)));

    let mut locked = flat(2);
    locked.trailer.set("ID", vec![Object::string_literal("0123456789abcdef"); 2]);
    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &locked,
        owner_password: "owner",
        user_password: "reader",
        key_length: 128,
        permissions: Permissions::PRINTABLE,
    })
    .expect("the file encrypts");
    locked.encrypt(&state).expect("the file encrypts");
    let readonly = save(&mut locked);
    assert!(matches!(
        apply(
            &readonly,
            Some("reader"),
            &Change::AddMarkup {
                page: 0,
                kind: Markup::Highlight,
                quads: vec![rect(20., 100., 120., 120.)],
                color: [1., 0., 0.],
                contents: None
            }
        ),
        Err(Error::NotAllowed)
    ));
    assert!(matches!(
        apply(&readonly, Some("reader"), &Change::MovePages { pages: vec![0], to: 2 }),
        Err(Error::NotAllowed)
    ));
}

#[test]
fn a_change_to_a_page_or_annotation_that_is_not_there_is_refused() {
    let original = save(&mut flat(1));
    for change in [
        Change::AddMarkup {
            page: 5,
            kind: Markup::Highlight,
            quads: vec![rect(20., 100., 120., 120.)],
            color: [1., 0., 0.],
            contents: None,
        },
        Change::AddLink { page: 5, rects: vec![rect(20., 100., 80., 110.)], target: Target::Uri("https://a.b".into()) },
        Change::SetColor { annotation: 99, color: [0., 1., 0.] },
        Change::SetContents { annotation: 99, contents: "Nothing".into() },
        Change::DeleteAnnotation { annotation: 99 },
        Change::DeleteLink { link: 99 },
        Change::InsertBlankPage { at: 4 },
        Change::MovePages { pages: vec![1], to: 0 },
        Change::RotatePages { pages: vec![0], degrees: 45 },
        Change::ExtractPages { pages: vec![0, 1] },
    ] {
        assert!(matches!(apply(&original, None, &change), Err(Error::Invalid(_))), "{change:?}");
    }
    // Nothing is left unchecked: the page count the new bytes must have is the one expected.
    assert!(matches!(check(&original, None, 2), Err(Error::Check(_))));
    assert!(check(&original, None, 1).is_ok());
}

#[test]
fn the_marker_of_a_selection_is_refused_when_empty() {
    let original = save(&mut flat(1));
    assert!(matches!(
        apply(
            &original,
            None,
            &Change::AddLink { page: 0, rects: Vec::new(), target: Target::Uri("https://a.b".into()) }
        ),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        apply(
            &original,
            None,
            &Change::AddMarkup {
                page: 0,
                kind: Markup::Highlight,
                quads: Vec::new(),
                color: [1., 0., 0.],
                contents: None
            }
        ),
        Err(Error::Invalid(_))
    ));
}

/// Whether `word` is anywhere in the file: in its bytes, in a stream once it is decompressed, in a string.
fn holds(bytes: &[u8], word: &str) -> bool {
    fn within(object: &Object, word: &[u8]) -> bool {
        let found = |bytes: &[u8]| bytes.windows(word.len()).any(|window| window == word);
        match object {
            Object::String(text, _) | Object::Name(text) => {
                found(text) || lopdf::decode_text_string(object).is_ok_and(|text| found(text.as_bytes()))
            }
            Object::Array(items) => items.iter().any(|item| within(item, word)),
            Object::Dictionary(dict) => dict.iter().any(|(_, value)| within(value, word)),
            Object::Stream(stream) => {
                found(&stream.decompressed_content().unwrap_or_else(|_| stream.content.clone()))
                    || stream.dict.iter().any(|(_, value)| within(value, word))
            }
            _ => false,
        }
    }
    let doc = lopdf::Document::load_mem(bytes).expect("the file loads");
    bytes.windows(word.len()).any(|window| window == word.as_bytes())
        || doc.objects.values().any(|object| within(object, word.as_bytes()))
}

/// Two pages; all that names, describes or draws the second one holds the word `SECRETWORD`.
fn secret() -> lopdf::Document {
    let mut doc = flat(2);
    let pages: Vec<ObjectId> = doc.page_iter().collect();
    let (first, second) = (pages[0], pages[1]);
    let word = || text_string("SECRETWORD");
    let form = doc.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 9.into(), 9.into()] },
        b"BT (SECRETWORD) Tj ET".to_vec(),
    ));
    let shared = doc.add_object(dictionary! { "XObject" => dictionary! { "Fm1" => form } });
    let own = doc.add_object(Stream::new(dictionary! {}, b"/Fm1 Do BT (SECRETWORD) Tj ET".to_vec()));
    let to_second = || vec![Object::from(second), "Fit".into()];
    let link = doc
        .add_object(dictionary! { "Subtype" => "Link", "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()],
        "Dest" => to_second() });
    let widget = doc.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "P" => second,
    "T" => word(), "V" => word(), "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()] });
    let root = doc.new_object_id();
    let whole = doc.new_object_id();
    let one = doc.add_object(dictionary! { "S" => "P", "P" => whole, "Pg" => first, "K" => 0 });
    let two = doc.add_object(
        dictionary! { "S" => "P", "P" => whole, "Pg" => second, "K" => 0, "ActualText" => word(), "ID" => word() },
    );
    doc.objects.insert(
        whole,
        dictionary! { "S" => "Document", "P" => root, "K" => vec![one.into(), two.into()], "Alt" => word() }.into(),
    );
    doc.objects.insert(
        root,
        dictionary! { "Type" => "StructTreeRoot", "K" => whole,
        "ParentTree" => dictionary! { "Nums" => vec![0.into(), vec![Object::from(one)].into(), 1.into(), vec![Object::from(two)].into()] },
        "IDTree" => dictionary! { "Names" => vec![word(), two.into()] } }
        .into(),
    );
    let thread = doc.new_object_id();
    let near = doc.new_object_id();
    let far = doc.new_object_id();
    let square = || vec![0.into(), 0.into(), 9.into(), 9.into()];
    doc.objects
        .insert(near, dictionary! { "P" => first, "N" => far, "V" => far, "T" => thread, "R" => square() }.into());
    doc.objects.insert(far, dictionary! { "P" => second, "N" => near, "V" => near, "R" => square() }.into());
    doc.objects.insert(thread, dictionary! { "F" => near }.into());
    let outlines = doc.new_object_id();
    let entry = doc.add_object(dictionary! { "Title" => word(), "Parent" => outlines, "Dest" => to_second() });
    doc.objects.insert(outlines, dictionary! { "First" => entry, "Last" => entry, "Count" => 1 }.into());
    for (index, page) in [first, second].into_iter().enumerate() {
        let dict = doc.get_dictionary_mut(page).expect("a page");
        dict.set("StructParents", i64::try_from(index).expect("two pages"));
        dict.set("Resources", shared);
    }
    let page = doc.get_dictionary_mut(first).expect("a page");
    page.set("Annots", vec![Object::from(link)]);
    page.set("B", vec![Object::from(near)]);
    let page = doc.get_dictionary_mut(second).expect("a page");
    page.set("Annots", vec![Object::from(widget)]);
    page.set("Contents", own);
    page.set("B", vec![Object::from(far)]);
    let catalog = doc.catalog_mut().expect("a catalog");
    catalog.remove(b"Resources");
    catalog.set("StructTreeRoot", root);
    catalog.set("Outlines", outlines);
    catalog.set("Threads", vec![Object::from(thread)]);
    catalog.set("AcroForm", dictionary! { "Fields" => vec![Object::from(widget)] });
    catalog.set("Names", dictionary! { "Dests" => dictionary! { "Names" => vec![word(), to_second().into()] } });
    doc
}

#[test]
fn review_f1_a_page_that_left_is_in_no_byte_of_the_file() {
    let original = save(&mut secret());
    assert!(holds(&original, "SECRETWORD"));
    let deleted = apply(&original, None, &Change::DeletePages { pages: vec![1] }).expect("the page goes").bytes;
    assert!(!holds(&deleted, "SECRETWORD"), "deleted");
    let saved = apply(&original, None, &Change::ExtractPages { pages: vec![1] }).expect("the page is taken out");
    assert!(!holds(&saved.bytes, "SECRETWORD"), "the file it left");
    assert_eq!(texts(&Engine::open(saved.bytes, None).expect("it opens")), vec!["Page 1"]);
    let taken = saved.extracted.expect("the new file");
    assert!(holds(&taken, "SECRETWORD"));
    let engine = Engine::open(taken, None).expect("it opens");
    assert_eq!(outl_titles(&engine), vec!["SECRETWORD"], "what belongs to the page stays");
    assert_eq!(engine.named("SECRETWORD").map(|d| d.page), Some(0));
    let other = apply(&original, None, &Change::ExtractPages { pages: vec![0] }).expect("page one is taken out");
    assert!(!holds(&other.extracted.expect("the new file"), "SECRETWORD"), "the new file of page one");
}

#[test]
fn review_f4_annotations_written_inside_the_page_are_kept_changed_and_deleted() {
    let mut doc = flat(1);
    let square = || vec![0.into(), 0.into(), 9.into(), 9.into()];
    let held = doc.add_object(dictionary! { "Subtype" => "Highlight", "Rect" => square() });
    let page = doc.page_iter().next().expect("a page");
    let annots: Vec<Object> = vec![
        dictionary! { "Subtype" => "Highlight", "Rect" => square(), "RC" => text_string("<p>old</p>") }.into(),
        dictionary! { "Subtype" => "Link", "Rect" => square(), "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://a.b") } }.into(),
        held.into(),
    ];
    doc.get_dictionary_mut(page).expect("a page").set("Annots", annots);
    let original = save(&mut doc);
    let engine = Engine::open(original.clone(), None).expect("it opens");
    let marks = engine.annotations(0);
    let (inline, link) = (marks[0].id, engine.links(0)[0].id);
    assert!(inline != 0 && link != 0 && inline != link);
    let saved = apply(&original, None, &Change::DeleteAnnotation { annotation: u32::try_from(held.0).expect("an id") })
        .expect("delete");
    let engine = Engine::open(saved.bytes, None).expect("it opens");
    assert_eq!((engine.annotations(0).len(), engine.links(0).len()), (1, 1), "the inline ones stay");
    let saved = apply(&original, None, &Change::SetContents { annotation: inline, contents: "new".into() })
        .expect("an inline one changes");
    let loaded = lopdf::Document::load_mem(&saved.bytes).expect("it loads");
    assert!(
        loaded.objects.values().filter_map(|o| o.as_dict().ok()).any(|d| d.has(b"Contents") && !d.has(b"RC")),
        "rich text would hide the new comment"
    );
    let engine = Engine::open(saved.bytes, None).expect("it opens");
    assert_eq!(engine.annotations(0)[0].contents.as_deref(), Some("new"));
    assert_eq!(engine.annotations(0).len(), 2);
    let saved = apply(&original, None, &Change::DeleteLink { link }).expect("an inline link goes");
    let engine = Engine::open(saved.bytes, None).expect("it opens");
    assert_eq!((engine.annotations(0).len(), engine.links(0).len()), (2, 0));
}

#[test]
fn review_f9_any_signature_is_seen() {
    let mut doc = flat(1);
    let signature = dictionary! { "Type" => "Sig", "ByteRange" => vec![0.into(), 10.into(), 20.into(), 30.into()] };
    doc.add_object(dictionary! { "FT" => "Sig", "V" => signature });
    assert!(Engine::open(save(&mut doc), None).expect("it opens").signed(), "it ends long before the file does");
    assert!(!Engine::open(save(&mut flat(1)), None).expect("it opens").signed());
}

fn encrypted(mut doc: lopdf::Document, permissions: Permissions) -> Vec<u8> {
    doc.trailer.set("ID", vec![Object::string_literal("0123456789abcdef"); 2]);
    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &doc,
        owner_password: "owner",
        user_password: "reader",
        key_length: 128,
        permissions,
    })
    .expect("the file encrypts");
    doc.encrypt(&state).expect("the file encrypts");
    save(&mut doc)
}

#[test]
fn review_f11_an_encrypted_file_that_allows_it_is_changed_and_stays_encrypted() {
    let original = encrypted(flat(2), Permissions::all());
    let mark = Change::AddMarkup {
        page: 0,
        kind: Markup::Highlight,
        quads: vec![rect(20., 100., 120., 120.)],
        color: [1., 0., 0.],
        contents: Some("kept".into()),
    };
    let saved = apply(&original, Some("reader"), &mark).expect("a highlight lands");
    let moved =
        apply(&saved.bytes, Some("reader"), &Change::MovePages { pages: vec![0], to: 2 }).expect("a page moves");
    for bytes in [&saved.bytes, &moved.bytes] {
        assert!(matches!(crate::Pdf::open(bytes, None), Err(Error::Encrypted)));
        assert!(!holds_plain(bytes, "kept"));
        assert!(crate::Pdf::open(bytes, Some("owner")).is_ok(), "both passwords stay");
    }
    let engine = Engine::open(moved.bytes, Some("reader")).expect("it opens");
    assert_eq!(texts(&engine), vec!["Page 2", "Page 1"]);
    assert_eq!(engine.annotations(1)[0].contents.as_deref(), Some("kept"));
}

fn holds_plain(bytes: &[u8], word: &str) -> bool {
    bytes.windows(word.len()).any(|window| window == word.as_bytes())
}

/// One page with a field, a layer, a named destination and a link to it, an outline entry and an attachment, all of
/// the same names in every file made here.
fn furnished() -> Vec<u8> {
    let mut doc = flat(1);
    let page = doc.page_iter().next().expect("a page");
    let square = || vec![0.into(), 0.into(), 9.into(), 9.into()];
    let to_page = vec![Object::from(page), "Fit".into()];
    let widget = doc.add_object(dictionary! { "Subtype" => "Widget", "FT" => "Tx", "T" => text_string("name"),
    "P" => page, "Rect" => square() });
    let link =
        doc.add_object(dictionary! { "Subtype" => "Link", "Rect" => square(), "Dest" => text_string("section.1") });
    let layer = doc.add_object(dictionary! { "Type" => "OCG", "Name" => text_string("Hidden") });
    let outlines = doc.new_object_id();
    let entry = doc.add_object(
        dictionary! { "Title" => text_string("Start"), "Parent" => outlines, "Dest" => text_string("section.1") },
    );
    doc.objects.insert(outlines, dictionary! { "First" => entry, "Last" => entry, "Count" => 1 }.into());
    let file = doc.add_object(dictionary! { "Type" => "Filespec", "F" => text_string("data.txt") });
    doc.get_dictionary_mut(page).expect("a page").set("Annots", vec![Object::from(widget), link.into()]);
    let catalog = doc.catalog_mut().expect("a catalog");
    catalog.set("AcroForm", dictionary! { "Fields" => vec![Object::from(widget)] });
    catalog.set(
        "OCProperties",
        dictionary! { "OCGs" => vec![Object::from(layer)], "D" => dictionary! { "OFF" => vec![Object::from(layer)] } },
    );
    catalog.set("Outlines", outlines);
    catalog.set(
        "Names",
        dictionary! {
            "Dests" => dictionary! { "Names" => vec![text_string("section.1"), to_page.into()] },
            "EmbeddedFiles" => dictionary! { "Names" => vec![text_string("data.txt"), file.into()] },
        },
    );
    save(&mut doc)
}

#[test]
fn review_f17_appended_pages_bring_what_belongs_to_them() {
    let saved = apply(&furnished(), None, &Change::AppendFile { bytes: furnished() }).expect("appended");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!(engine.named("section.1").map(|d| d.page), Some(0));
    assert_eq!(engine.named("section.1-2").map(|d| d.page), Some(1));
    for page in 0..2 {
        let LinkTarget::Internal(dest) = &engine.links(page)[0].target else { panic!("a link that goes nowhere") };
        assert_eq!(dest.page, page, "each link goes to its own file's page");
    }
    assert_eq!(outl_titles(&engine), vec!["Start", "Start"]);
    let Some(LinkTarget::Internal(second)) = &engine.outline()[1].target else { panic!("no target") };
    assert_eq!(second.page, 1);
    let doc = lopdf::Document::load_mem(&saved.bytes).expect("it loads");
    let catalog = doc.catalog().expect("a catalog");
    let entry = |key: &[u8], list: &[u8]| {
        let dict = catalog.get_deref(key, &doc).and_then(Object::as_dict).expect("a dictionary");
        dict.get_deref(list, &doc).and_then(Object::as_array).expect("a list").clone()
    };
    let fields = entry(b"AcroForm", b"Fields");
    let names: Vec<_> = fields
        .iter()
        .map(|field| {
            let dict = doc.dereference(field).expect("a field").1.as_dict().expect("a field");
            lopdf::decode_text_string(dict.get(b"T").expect("a name")).expect("text")
        })
        .collect();
    assert_eq!(names, vec!["name", "name-2"]);
    assert_eq!(entry(b"OCProperties", b"OCGs").len(), 2);
    let state = catalog.get_deref(b"OCProperties", &doc).and_then(Object::as_dict).expect("layers");
    let default = state.get_deref(b"D", &doc).and_then(Object::as_dict).expect("a state");
    assert_eq!(default.get(b"OFF").and_then(Object::as_array).expect("hidden").len(), 2);
    let tree = entry_tree(&doc, b"EmbeddedFiles");
    assert_eq!(tree, vec!["data.txt", "data.txt-2"]);
}

fn entry_tree(doc: &lopdf::Document, tree: &[u8]) -> Vec<String> {
    crate::tree::names(doc, tree).iter().filter_map(|(key, _)| lopdf::decode_text_string(key).ok()).collect()
}

#[test]
fn review_an_object_that_cannot_be_read_is_not_lost() {
    let mut bytes = save(&mut flat(1));
    let at = bytes.windows(10).position(|window| window == b"/Helvetica").expect("the font");
    bytes[at..at + 10].copy_from_slice(b"/Helvetic)");
    assert!(Engine::open(bytes.clone(), None).is_ok(), "the reader shows it");
    let turned = apply(&bytes, None, &Change::RotatePages { pages: vec![0], degrees: 90 });
    assert!(matches!(&turned, Err(Error::Damaged(reason)) if reason.contains("would be lost")), "{turned:?}");
    let mark = Change::AddMarkup {
        page: 0,
        kind: Markup::Highlight,
        quads: vec![rect(20., 100., 120., 120.)],
        color: [1., 0., 0.],
        contents: None,
    };
    assert!(apply(&bytes, None, &mark).expect("an update keeps the old bytes").bytes.starts_with(&bytes));
}

/// A hybrid file as old writers make it: the annotation of the page stands only in the stream `XRefStm`.
fn hybrid() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 200 300] >>",
        "<< /Type /Page /Parent 2 0 R /Annots [4 0 R] >>",
        "<< /Subtype /Highlight /Rect [1 1 9 9] >>",
    ];
    let mut out = b"%PDF-1.5\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let stream = out.len();
    let mut entry = vec![1u8];
    entry.extend_from_slice(&u32::try_from(offsets[3]).expect("small").to_be_bytes());
    entry.extend_from_slice(&[0, 0]);
    out.extend_from_slice(
        b"5 0 obj\n<< /Type /XRef /Size 6 /W [1 4 2] /Index [4 1] /Root 1 0 R /Length 7 >>\nstream\n",
    );
    out.extend_from_slice(&entry);
    out.extend_from_slice(b"\nendstream\nendobj\n");
    let table = out.len();
    out.extend_from_slice(b"xref\n0 4\n0000000000 65535 f \n");
    for offset in offsets.iter().take(3) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size 6 /Root 1 0 R /XRefStm {stream} >>\nstartxref\n{table}\n%%EOF\n").as_bytes(),
    );
    out
}

#[test]
fn review_a_hybrid_file_keeps_what_only_its_stream_lists() {
    let original = hybrid();
    assert_eq!(Engine::open(original.clone(), None).expect("it opens").annotations(0).len(), 1);
    let comment =
        apply(&original, None, &Change::SetContents { annotation: 4, contents: "seen".into() }).expect("an update");
    for bytes in [comment.bytes, original] {
        let turned = apply(&bytes, None, &Change::RotatePages { pages: vec![0], degrees: 90 }).expect("it turns");
        assert_eq!(Engine::open(turned.bytes, None).expect("it opens").annotations(0).len(), 1);
    }
}

#[test]
fn review_a_file_with_bytes_before_its_header_is_changed() {
    let mut original = b"junk before the header\n".to_vec();
    original.extend(save(&mut flat(1)));
    let mark = Change::AddMarkup {
        page: 0,
        kind: Markup::Highlight,
        quads: vec![rect(20., 100., 120., 120.)],
        color: [1., 0., 0.],
        contents: None,
    };
    let saved = apply(&original, None, &mark).expect("a highlight lands");
    assert!(saved.bytes.starts_with(&original));
    assert_eq!(Engine::open(saved.bytes, None).expect("it opens").annotations(0).len(), 1);
}

#[test]
fn review_f22_a_new_colour_is_drawn_for_other_kinds() {
    let mut doc = flat(1);
    let page = doc.page_iter().next().expect("a page");
    let numbers = |values: &[i64]| values.iter().map(|&n| Object::from(n)).collect::<Vec<_>>();
    let ids: Vec<Object> = [
        dictionary! { "Subtype" => "StrikeOut", "Rect" => numbers(&[0, 0, 40, 10]),
        "QuadPoints" => numbers(&[0, 10, 40, 10, 0, 0, 40, 0]) },
        dictionary! { "Subtype" => "Squiggly", "Rect" => numbers(&[0, 20, 40, 30]) },
        dictionary! { "Subtype" => "Circle", "Rect" => numbers(&[0, 40, 40, 60]) },
        dictionary! { "Subtype" => "Ink", "Rect" => numbers(&[0, 70, 40, 90]),
        "InkList" => vec![Object::from(numbers(&[1, 71, 30, 80]))] },
        dictionary! { "Subtype" => "Stamp", "Rect" => numbers(&[0, 100, 40, 120]) },
    ]
    .into_iter()
    .map(|annot| doc.add_object(annot).into())
    .collect();
    doc.get_dictionary_mut(page).expect("a page").set("Annots", ids);
    let original = save(&mut doc);
    let marks = Engine::open(original.clone(), None).expect("it opens").annotations(0);
    assert_eq!(marks.iter().map(|mark| mark.recolor).collect::<Vec<_>>(), [true, true, true, true, false]);
    for mark in marks.iter().filter(|mark| mark.recolor) {
        let saved =
            apply(&original, None, &Change::SetColor { annotation: mark.id, color: [0., 1., 0.] }).expect("colour");
        let loaded = lopdf::Document::load_mem(&saved.bytes).expect("it loads");
        let dict = loaded.get_dictionary((mark.id, 0)).expect("the annotation");
        let ap = dict.get(b"AP").and_then(Object::as_dict).expect("a new look");
        let form = ap.get(b"N").and_then(Object::as_reference).expect("a form");
        let content = loaded.get_object(form).and_then(Object::as_stream).expect("a stream").content.clone();
        assert!(String::from_utf8_lossy(&content).contains("0.000 1.000 0.000"), "{}", mark.kind);
    }
}

#[test]
fn review_f13_f19_several_changes_are_one_and_a_place_of_another_file_is_exact() {
    let link = |page| Change::AddLink {
        page,
        rects: vec![rect(20., 100., 80., 110.)],
        target: Target::File { path: "../other.pdf".into(), page: Some(2), at: Some((30., 200.)) },
    };
    let saved = apply(&save(&mut flat(2)), None, &Change::Together(vec![link(0), link(1)])).expect("both");
    let engine = Engine::open(saved.bytes.clone(), None).expect("it opens");
    assert_eq!((engine.links(0).len(), engine.links(1).len()), (1, 1));
    for page in [0, 1] {
        assert_eq!(
            engine.links(page)[0].target,
            LinkTarget::File { path: "../other.pdf".into(), page: Some(2), at: Some((30., 200.)) }
        );
    }
    let doc = lopdf::Document::load_mem(&saved.bytes).expect("it loads");
    let actions = doc.objects.values().filter_map(|o| o.as_dict().ok()?.get(b"A").ok()?.as_dict().ok());
    for action in actions {
        let place = action.get(b"D").and_then(Object::as_array).expect("a destination");
        assert_eq!(place[1].as_name().expect("a kind"), b"XYZ");
        assert_eq!((place[2].as_float().expect("x"), place[3].as_float().expect("y")), (30., 200.));
    }
}
