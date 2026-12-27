use lopdf::{EncryptionState, EncryptionVersion, Object, Permissions, Stream, dictionary};
use olivin_pdf::engine::{Document, OpenError};
use olivin_pdf::{Destination, LinkTarget, PageInfo, PdfRect};

fn fixture() -> lopdf::Document {
    let mut pdf = lopdf::Document::with_version("1.6");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica"});
    let contents = pdf.add_object(Stream::new(dictionary! {}, b"BT /F1 14 Tf 40 60 Td (Hi) Tj ET".to_vec()));
    let rect = Object::Array(vec![30.into(), 50.into(), 70.into(), 80.into()]);
    let highlight = pdf.add_object(dictionary! {
        "Subtype"=>"Highlight", "Rect"=>rect.clone(), "Contents"=>lopdf::text_string("Check this"),
        "T"=>lopdf::text_string("李 🌿 Müller"),
        "QuadPoints"=>vec![30.into(),80.into(),70.into(),80.into(),30.into(),50.into(),70.into(),50.into()],
        "C"=>vec![1.into(),0.into(),0.into()],
    });
    let mut marks = vec![highlight.into()];
    for action in [
        dictionary! {"S"=>"GoTo", "D"=>Object::string_literal("intro")},
        dictionary! {"S"=>"URI", "URI"=>Object::string_literal("https://example.org")},
        dictionary! {"S"=>"URI", "URI"=>Object::string_literal("file:///local")},
        dictionary! {"S"=>"JavaScript"},
    ] {
        marks.push(pdf.add_object(dictionary! {"Subtype"=>"Link", "Rect"=>rect.clone(), "A"=>action}).into());
    }
    let page = pdf.add_object(dictionary! {
        "Type"=>"Page", "Parent"=>pages, "Rotate"=>90, "CropBox"=>vec![10.into(),20.into(),110.into(),220.into()],
        "Resources"=>dictionary! {"Font"=>dictionary! {"F1"=>font}}, "Contents"=>contents, "Annots"=>marks,
    });
    let second = pdf.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages});
    pdf.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages", "Kids"=>vec![page.into(),second.into()], "Count"=>2,
        "MediaBox"=>vec![0.into(),0.into(),200.into(),300.into()]}
        .into(),
    );
    let child = pdf.add_object(
        dictionary! {"Title"=>lopdf::text_string("Details"),"Dest"=>vec![second.into(),"FitH".into(),200.into()]},
    );
    let first = pdf.new_object_id();
    pdf.objects.insert(
        first,
        dictionary! {
            "Title"=>lopdf::text_string("Chapter"), "Dest"=>"intro", "First"=>child, "Next"=>first
        }
        .into(),
    );
    let destinations = pdf.add_object(dictionary! {"Names"=>vec![Object::string_literal("intro"),
    Object::Array(vec![page.into(),"XYZ".into(),30.into(),50.into(),2.into()])]});
    let root = pdf.add_object(dictionary! {
        "Type"=>"Catalog", "Pages"=>pages, "Outlines"=>dictionary! {"First"=>first},
        "Names"=>dictionary! {"Dests"=>dictionary! {"Kids"=>vec![destinations.into()]}},
        "Dests"=>dictionary! {
            "end"=>vec![second.into(),"Fit".into()],
            "column"=>dictionary! {"D"=>vec![1.into(),"FitV".into(),12.into()]},
            "area"=>vec![page.into(),"FitR".into(),30.into(),50.into(),70.into(),80.into()],
            "invalid"=>vec![page.into(),"Unknown".into()]
        },
        "PageLabels"=>dictionary! {"Nums"=>vec![0.into(),dictionary! {"S"=>"r", "St"=>4}.into(),
            1.into(),dictionary! {"S"=>"A", "P"=>Object::string_literal("App. "), "St"=>27}.into()]},
    });
    pdf.trailer.set("Root", root);
    pdf.trailer.set("ID", vec![Object::string_literal("0123456789abcdef"); 2]);
    pdf
}

fn bytes(mut pdf: lopdf::Document) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes)?;
    Ok(bytes)
}

#[test]
fn rotated_crop_labels_pixels_and_glyphs_agree() {
    fn send<T: Send>() {}
    send::<Document>();
    let doc = Document::open(bytes(fixture()).unwrap(), None).unwrap();
    assert_eq!(doc.page_count(), 2);
    assert_eq!(doc.page(0).unwrap(), PageInfo { width: 200., height: 100., rotation: 90, label: Some("iv".into()) });
    assert_eq!(doc.page(1).unwrap().label.as_deref(), Some("App. AA"));
    assert_eq!(doc.page(2), None);
    let image = doc.render(0, 2.).unwrap();
    assert_eq!((image.width, image.height, image.pixels.len()), (400, 200, 320000));
    let glyphs = doc.glyphs(0);
    assert_eq!(glyphs.iter().map(|g| g.text.as_str()).collect::<String>(), "Hi");
    for glyph in glyphs {
        assert!((glyph.size - 14.).abs() < 0.01);
        assert!(image.pixels.chunks_exact(4).enumerate().any(|(i, rgba)| {
            let x = (i % 400) as f32 / 2.;
            let y = 100. - (i / 400) as f32 / 2.;
            (glyph.rect.x0..glyph.rect.x1).contains(&x)
                && (glyph.rect.y0..glyph.rect.y1).contains(&y)
                && rgba != [255; 4]
        }));
    }
    assert!(doc.glyphs(1).is_empty());
    let thumb = doc.thumbnail(0, 50).unwrap();
    assert_eq!((thumb.width, thumb.height), (50, 25));
    assert!(doc.render(0, 60.).is_err());
    assert!(doc.render(0, f32::NAN).is_err());
    assert!(doc.render(2, 1.).is_err());
}

#[test]
fn a_document_of_more_than_200_megabytes_opens() {
    let mut pdf = fixture();
    pdf.add_object(Stream::new(dictionary! {}, vec![b' '; 200 * 1024 * 1024 + 1]));
    let doc = Document::open(bytes(pdf).unwrap(), None).unwrap();
    assert_eq!(doc.page_count(), 2);
}

#[test]
fn clipped_fill_and_stroke_text_is_extracted_once() {
    let mut pdf = fixture();
    let page = pdf.get_pages()[&1];
    let contents = pdf.get_page_contents(page)[0];
    pdf.get_object_mut(contents)
        .unwrap()
        .as_stream_mut()
        .unwrap()
        .set_plain_content(b"q 0 0 100 200 re W n 0 0 10 5 re f BT /F1 14 Tf 2 Tr 40 60 Td (Hi) Tj ET Q".to_vec());
    let doc = Document::open(bytes(pdf).unwrap(), None).unwrap();
    assert_eq!(doc.glyphs(0).iter().map(|g| g.text.as_str()).collect::<String>(), "Hi");
}

#[test]
fn named_fit_destinations_respect_page_rotation_and_numeric_indices() {
    let doc = Document::open(bytes(fixture()).unwrap(), None).unwrap();
    assert_eq!(doc.named("column"), Some(Destination { page: 1, left: Some(12.), top: None, zoom: None }));
    assert_eq!(doc.named("area"), Some(Destination { page: 0, left: Some(30.), top: Some(80.), zoom: None }));
    assert_eq!(doc.named("invalid"), None);
}

#[test]
fn flipped_pages_keep_prefix_only_and_decimal_labels() {
    let mut pdf = fixture();
    for (id, rotation) in pdf.get_pages().into_values().zip([180, 270]) {
        pdf.get_dictionary_mut(id).unwrap().set("Rotate", rotation);
    }
    pdf.catalog_mut().unwrap().set("PageLabels", dictionary! {"Nums"=>vec![0.into(),dictionary! {"P"=>Object::string_literal("cover")}.into(),1.into(),dictionary! {"S"=>"D", "St"=>9}.into()]});
    let doc = Document::open(bytes(pdf).unwrap(), None).unwrap();
    assert_eq!(
        doc.page(0).unwrap(),
        PageInfo { width: 100., height: 200., rotation: 180, label: Some("cover".into()) }
    );
    assert_eq!(doc.page(1).unwrap(), PageInfo { width: 300., height: 200., rotation: 270, label: Some("9".into()) });
}

#[test]
fn annotation_colors_accept_gray_and_cmyk_but_not_pairs() {
    for (components, expected) in [(vec![1], Some([1.; 3])), (vec![1, 0, 1, 0], Some([0., 1., 0.])), (vec![1, 0], None)]
    {
        let mut pdf = fixture();
        pdf.get_dictionary_mut((4, 0))
            .unwrap()
            .set("C", Object::Array(components.into_iter().map(Object::from).collect()));
        let doc = Document::open(bytes(pdf).unwrap(), None).unwrap();
        assert_eq!(doc.annotations(0)[0].color, expected);
    }
}

#[test]
fn named_destinations_outline_links_and_annotations() {
    let doc = Document::open(bytes(fixture()).unwrap(), None).unwrap();
    let dest = Destination { page: 0, left: Some(30.), top: Some(80.), zoom: Some(2.) };
    assert_eq!(doc.named("intro"), Some(dest.clone()));
    assert_eq!(doc.named("end").unwrap().page, 1);
    let outline = doc.outline();
    assert_eq!(outline.len(), 1);
    assert_eq!(outline[0].title, "Chapter");
    assert_eq!(outline[0].target, Some(LinkTarget::Internal(dest.clone())));
    assert_eq!(
        outline[0].children[0].target,
        Some(LinkTarget::Internal(Destination { page: 1, left: None, top: Some(200.), zoom: None }))
    );
    let rect = PdfRect { x0: 30., y0: 40., x1: 60., y1: 80. };
    let links = doc.links(0);
    assert_eq!(links[0].rect, rect);
    assert_eq!(
        links.into_iter().map(|l| l.target).collect::<Vec<_>>(),
        vec![
            LinkTarget::Internal(dest),
            LinkTarget::Uri("https://example.org".into()),
            LinkTarget::Unsupported("file:///local".into()),
            LinkTarget::Unsupported("JavaScript".into())
        ]
    );
    let marks = doc.annotations(0);
    let space = doc.page_space(0).unwrap();
    let raw = [30., 50., 70., 80.];
    assert_eq!(space.display(raw), marks.first().unwrap().rect);
    assert_eq!(space.pdf(space.display(raw)), raw);
    assert_eq!(marks.len(), 1);
    let mark = &marks[0];
    assert_eq!(mark.id, 4);
    assert_eq!(mark.kind, "Highlight");
    assert_eq!(mark.rect, rect);
    assert_eq!(mark.quads, vec![rect]);
    assert_eq!(mark.contents.as_deref(), Some("Check this"));
    assert_eq!(mark.author.as_deref(), Some("李 🌿 Müller"));
    assert_eq!(mark.color, Some([1., 0., 0.]));
}

#[test]
fn empty_page_tree_is_reported_as_damage() {
    let mut pdf = lopdf::Document::with_version("1.6");
    let pages = pdf.add_object(dictionary! {"Type"=>"Pages", "Kids"=>Object::Array(Vec::new()), "Count"=>0});
    let root = pdf.add_object(dictionary! {"Type"=>"Catalog", "Pages"=>pages});
    pdf.trailer.set("Root", root);
    assert!(matches!(Document::open(bytes(pdf).unwrap(), None), Err(OpenError::Damaged(_))));
}

#[test]
fn out_of_range_pages_have_no_content_or_thumbnail() {
    let doc = Document::open(bytes(fixture()).unwrap(), None).unwrap();
    for i in [doc.page_count(), usize::MAX] {
        assert!(doc.page_space(i).is_none());
        assert!(doc.thumbnail(i, 50).is_err());
        assert!(doc.glyphs(i).is_empty());
        assert!(doc.links(i).is_empty());
        assert!(doc.annotations(i).is_empty());
    }
}

#[test]
fn damaged_and_password_protected_files() {
    assert!(matches!(Document::open(b"not pdf".to_vec(), None), Err(OpenError::Damaged(_))));
    let mut pdf = fixture();
    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &pdf,
        owner_password: "owner",
        user_password: "reader",
        key_length: 128,
        permissions: Permissions::all(),
    })
    .unwrap();
    pdf.encrypt(&state).unwrap();
    let bytes = bytes(pdf).unwrap();
    for password in [None, Some("wrong")] {
        assert!(matches!(Document::open(bytes.clone(), password), Err(OpenError::Encrypted)));
    }
    let doc = Document::open(bytes, Some("reader")).unwrap();
    assert_eq!(doc.outline()[0].title, "Chapter");
    assert_eq!(doc.glyphs(0).len(), 2);
}
