use super::*;
use gpui::{Entity, TestAppContext};
use lopdf::{EncryptionState, EncryptionVersion, Object, Permissions, Stream, dictionary};

fn fixture(count: usize, encrypted: bool) -> Vec<u8> {
    fixture_height(count, encrypted, 200)
}

fn fixture_height(count: usize, encrypted: bool, height: i32) -> Vec<u8> {
    fixture_page(count, encrypted, 100, height)
}

fn fixture_page(count: usize, encrypted: bool, width: i32, height: i32) -> Vec<u8> {
    let mut pdf = lopdf::Document::with_version("1.6");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica"});
    let text = pdf.add_object(Stream::new(dictionary! {}, b"BT /F1 14 Tf 40 60 Td (Hi) Tj ET".to_vec()));
    let rect = vec![10.into(), 10.into(), 40.into(), 30.into()];
    let link = pdf.add_object(dictionary! {"Subtype"=>"Link", "Rect"=>rect.clone(),
    "A"=>dictionary! {"S"=>"URI", "URI"=>Object::string_literal("https://example.org")}});
    let note = pdf.add_object(dictionary! {"Subtype"=>"Highlight", "Rect"=>rect});
    let first = pdf.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages, "Contents"=>text,
    "Resources"=>dictionary! {"Font"=>dictionary! {"F1"=>font}}, "Annots"=>vec![link.into(),note.into()]});
    let mut kids = vec![first.into()];
    for _ in 1..count {
        kids.push(pdf.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages}).into());
    }
    pdf.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages", "Kids"=>kids, "Count"=>count as i64,
        "MediaBox"=>vec![0.into(),0.into(),width.into(),height.into()]}
        .into(),
    );
    let chapter =
        pdf.add_object(dictionary! {"Title"=>lopdf::text_string("Intro"), "Dest"=>vec![first.into(),"Fit".into()]});
    let root =
        pdf.add_object(dictionary! {"Type"=>"Catalog", "Pages"=>pages, "Outlines"=>dictionary! {"First"=>chapter}});
    pdf.trailer.set("Root", root);
    if encrypted {
        pdf.trailer.set("ID", vec![Object::string_literal("0123456789abcdef"); 2]);
        let state = EncryptionState::try_from(EncryptionVersion::V2 {
            document: &pdf,
            owner_password: "owner",
            user_password: "reader",
            key_length: 128,
            permissions: Permissions::all(),
        })
        .unwrap();
        pdf.encrypt(&state).unwrap();
    }
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes).unwrap();
    bytes
}

fn reader(bytes: Vec<u8>, cx: &mut TestAppContext) -> Entity<PdfView> {
    let reader = cx.new(|cx| PdfView::new("Book".into(), bytes, Default::default(), cx));
    reader.update(cx, |view, cx| refresh(view, Vec2::new(100., 200.), cx));
    cx.run_until_parked();
    reader
}

#[gpui::test]
fn a_page_larger_than_a_surface_is_drawn_smaller(cx: &mut TestAppContext) {
    let view = reader(fixture_height(1, false, 70_000), cx);
    view.read_with(cx, |v, _| {
        // Too large for the engine at this zoom: drawn smaller, not an error.
        assert!(v.error.is_none());
        assert!(v.session.image(0).is_some());
    });
}

fn pixels(view: &Entity<PdfView>, page: usize, cx: &mut TestAppContext) -> Option<(i32, i32)> {
    view.read_with(cx, |v, _| {
        let size = v.session.image(page)?.size(0);
        Some((size.width.0, size.height.0))
    })
}

#[gpui::test]
fn a_page_too_large_for_the_zoom_is_drawn_smaller_and_zooming_back_recovers(cx: &mut TestAppContext) {
    let view = reader(fixture_page(1, false, 2384, 3370), cx); // A0 in points.
    for (zoom, large) in [(Zoom::Scale(5.), true), (Zoom::Scale(1.), false)] {
        view.update(cx, |v, cx| {
            v.zoom = zoom;
            refresh(v, Vec2::new(100., 200.), cx);
        });
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert!(v.error.is_none()));
        let (w, h) = pixels(&view, 0, cx).unwrap();
        if large {
            // Drawn from the largest raster allowed, with the page's aspect ratio.
            assert!(i64::from(w) * i64::from(h) <= 64_000_000 && w * h > 2384 * 3370);
            assert!((f64::from(w) / f64::from(h) - 2384. / 3370.).abs() < 0.01);
        } else {
            assert_eq!((w, h), (2384, 3370));
        }
    }
}

#[gpui::test]
fn a_page_that_cannot_be_rendered_leaves_the_other_pages_and_the_zoom_usable(cx: &mut TestAppContext) {
    let mut pdf = lopdf::Document::load_mem(&fixture(2, false)).unwrap();
    let page = *pdf.get_pages().get(&2).unwrap();
    // Half a point wide: the engine's surface has no pixel.
    pdf.get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .unwrap()
        .set("MediaBox", vec![0.into(), 0.into(), 0.5.into(), 200.into()]);
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes).unwrap();
    let view = reader(bytes, cx);
    view.update(cx, |v, cx| {
        v.zoom = Zoom::Scale(0.5);
        refresh(v, Vec2::new(100., 400.), cx);
        assert!(v.session.thumbnail(1, cx).is_none());
    });
    cx.run_until_parked();
    view.update(cx, |v, cx| {
        assert!(v.error.is_none());
        assert_eq!(v.session.pages().len(), 2);
        assert!(v.session.image(1).is_none());
        assert!(v.session.thumbnail(1, cx).is_none());
        assert!(v.session.failed.contains(&(false, 1)) && v.session.failed.contains(&(true, 1)));
    });
    assert_eq!(pixels(&view, 0, cx), Some((50, 100)));
    view.update(cx, |v, cx| {
        v.zoom = Zoom::Scale(1.);
        refresh(v, Vec2::new(100., 400.), cx);
        assert!(v.session.thumbnail(0, cx).is_none());
    });
    cx.run_until_parked();
    assert_eq!(pixels(&view, 0, cx), Some((100, 200)));
    view.update(cx, |v, cx| assert!(v.session.thumbnail(0, cx).is_some()));
}

#[gpui::test]
fn reopening_discards_pending_rasters_and_failed_opens(cx: &mut TestAppContext) {
    let view = reader(fixture(1, false), cx);
    view.update(cx, |v, cx| {
        assert!(v.session.thumbnail(0, cx).is_none());
        open(v, vec![], None, cx);
        open(v, fixture(2, false), None, cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(v.error.is_none());
        assert_eq!(v.session.pages().len(), 2);
        assert!(v.session.thumbnails.is_empty());
        assert!(v.session.image(0).is_some());
    });
}

#[gpui::test]
fn opens_pages_and_metadata_and_renders_only_visible_pages(cx: &mut TestAppContext) {
    let reader = reader(fixture(2, false), cx);
    reader.update(cx, |view, cx| {
        assert_eq!(view.layout.as_ref().unwrap().scale, 1.);
        let session = &mut view.session;
        assert_eq!(session.pages().len(), 2);
        assert_eq!(session.outline()[0].title, "Intro");
        assert_eq!(session.links(0).len(), 1);
        assert_eq!(session.annotations(0).len(), 1);
        assert_eq!(session.text(0).unwrap().lines().next().unwrap(), "Hi");
        assert!(session.text(1).unwrap().is_empty());
        assert_eq!(session.texts().count(), 2);
        assert_eq!(session.image(0).unwrap().as_bytes(0).unwrap().len(), 100 * 200 * 4);
        assert!(session.image(1).is_none());
        assert!(session.thumbnail(1, cx).is_none());
        assert!(session.thumbnail(2, cx).is_none());
    });
    cx.run_until_parked();
    reader.update(cx, |view, cx| {
        let thumbnail = view.session.thumbnail(1, cx).unwrap();
        assert_eq!(thumbnail.as_bytes(0).unwrap().len(), 80 * 160 * 4);
        assert!(Arc::ptr_eq(&thumbnail, &view.session.thumbnail(1, cx).unwrap()));
    });
}

#[gpui::test]
fn password_can_be_retried_and_damage_is_not_a_password_prompt(cx: &mut TestAppContext) {
    let reader = reader(fixture(1, true), cx);
    for password in ["wrong", "reader"] {
        reader.update(cx, |view, cx| {
            assert!(view.session.needs_password());
            assert!(view.error.is_some());
            assert!(view.layout.is_none());
            unlock(view, password.into(), cx);
        });
        cx.run_until_parked();
    }
    reader.update(cx, |view, cx| {
        assert!(!view.session.needs_password());
        assert!(view.error.is_none());
        assert!(view.session.image(0).is_some());
        open(view, b"not a PDF".to_vec(), None, cx);
    });
    cx.run_until_parked();
    reader.read_with(cx, |view, _| {
        assert!(!view.session.needs_password());
        assert!(view.error.is_some());
        assert!(view.session.pages().is_empty());
    });
}

#[gpui::test]
fn newest_zoom_and_dark_mode_replace_stale_rasters(cx: &mut TestAppContext) {
    let reader = reader(fixture(1, false), cx);
    reader.update(cx, |view, cx| {
        refresh(view, Vec2::new(150., 200.), cx);
        view.zoom = Zoom::Scale(2.);
        view.options.adapt_to_theme = true;
        refresh(view, Vec2::new(150., 200.), cx);
        assert!(view.session.image(0).is_none());
    });
    cx.run_until_parked();
    reader.update(cx, |view, cx| {
        assert_eq!(view.session.images.len(), 1);
        let image = view.session.image(0).unwrap();
        let bytes = image.as_bytes(0).unwrap();
        assert_eq!(bytes.len(), 200 * 400 * 4);
        assert_eq!(&bytes[..4], &[0, 0, 0, 255]);
        view.options.adapt_to_theme = false;
        refresh(view, Vec2::new(150., 200.), cx);
    });
    cx.run_until_parked();
    reader.read_with(cx, |view, _| assert_eq!(&view.session.image(0).unwrap().as_bytes(0).unwrap()[..4], &[255; 4]));
}

#[gpui::test]
fn every_page_in_view_is_drawn_also_when_there_are_more_than_24(cx: &mut TestAppContext) {
    let view = reader(fixture(40, false), cx);
    view.update(cx, |view, cx| {
        view.zoom = Zoom::Scale(0.02);
        refresh(view, Vec2::new(300., 2000.), cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.session.visible.len(), 40);
        assert!((0..40).all(|page| view.session.image(page).is_some()));
    });
}

#[gpui::test]
fn evicts_the_oldest_of_twenty_five_pages(cx: &mut TestAppContext) {
    let reader = reader(fixture(25, false), cx);
    for page in 1..25 {
        reader.update(cx, |view, cx| {
            view.scroll = view.layout.as_ref().unwrap().scroll_to_page(page).unwrap();
            refresh(view, Vec2::new(100., 200.), cx);
        });
        cx.run_until_parked();
    }
    reader.read_with(cx, |view, _| {
        assert_eq!(view.session.images.len(), 24);
        assert!(view.session.image(0).is_none());
        assert!(view.session.image(24).is_some());
    });
}

#[test]
fn bgra_conversion_preserves_alpha_and_hue() {
    let pixel = || Rgba { width: 1, height: 1, pixels: vec![100, 40, 20, 128] };
    assert_eq!(render_image(pixel(), false).unwrap().as_bytes(0).unwrap(), [20, 40, 100, 128]);
    assert_eq!(render_image(pixel(), true).unwrap().as_bytes(0).unwrap(), [155, 175, 235, 128]);
}
