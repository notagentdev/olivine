//! Headless tests of a movie in the tab of a file: a movie that is played, a file that cannot be
//! shown and the button that opens a movie in the app of the system.

use std::fs;
use std::time::Duration;

use gpui::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

use crate::root::Launch;
use crate::ui_tests::{Fixture, bounds, click, opening, path, repaint, start, workspace};
use crate::workspace::Workspace;

use super::video_tab;
use super::{Content, FileView, load};

fn put(fixture: &Fixture, name: &str, bytes: &[u8]) {
    fs::write(fixture.root.join(name), bytes).expect("write a test file");
}

/// The bytes of an AVI file with one stream of the kind `kind`: "vids" for a video stream and
/// "auds" for an audio stream.
fn avi(kind: &str) -> Vec<u8> {
    let mut avih = vec![0u8; 56];
    avih[24..28].copy_from_slice(&1u32.to_le_bytes());
    avih[32..36].copy_from_slice(&2u32.to_le_bytes());
    avih[36..40].copy_from_slice(&2u32.to_le_bytes());
    let mut strh = vec![0u8; 56];
    strh[0..4].copy_from_slice(kind.as_bytes());
    strh[4..8].copy_from_slice(b"MJPG");
    strh[20..24].copy_from_slice(&1u32.to_le_bytes());
    strh[24..28].copy_from_slice(&2u32.to_le_bytes());
    let mut strf = vec![0u8; 20];
    strf[4..8].copy_from_slice(&2u32.to_le_bytes());
    strf[8..12].copy_from_slice(&2u32.to_le_bytes());
    strf[16..20].copy_from_slice(b"MJPG");
    let chunk = |id: &str, body: &[u8]| {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(id.as_bytes());
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend_from_slice(body);
        if body.len() % 2 == 1 {
            bytes.push(0);
        }
        bytes
    };
    let list = |kind: &str, body: Vec<u8>| {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&((body.len() + 4) as u32).to_le_bytes());
        bytes.extend_from_slice(kind.as_bytes());
        bytes.extend_from_slice(&body);
        bytes
    };
    let mut streams = Vec::new();
    streams.extend_from_slice(&chunk("strh", &strh));
    streams.extend_from_slice(&chunk("strf", &strf));
    let mut header = Vec::new();
    header.extend_from_slice(&chunk("avih", &avih));
    header.extend_from_slice(&list("strl", streams));
    let header = list("hdrl", header);
    let mut picture = Vec::new();
    let image = RgbImage::from_pixel(2, 2, Rgb([120, 40, 20]));
    JpegEncoder::new_with_quality(&mut picture, 90).encode_image(&image).unwrap();
    let mut frames = Vec::new();
    for _ in 0..10 {
        frames.extend_from_slice(&chunk("00dc", &picture));
    }
    let movi = list("movi", frames);
    let body_len = header.len() + movi.len();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&((body_len + 4) as u32).to_le_bytes());
    bytes.extend_from_slice(b"AVI ");
    bytes.extend_from_slice(&header);
    bytes.extend_from_slice(&movi);
    bytes
}

fn avi_with_pcm(tag: u16) -> Vec<u8> {
    let mut bytes = avi("vids");
    let hdrl = bytes.windows(4).position(|part| part == b"hdrl").expect("header");
    let avih = bytes.windows(4).position(|part| part == b"avih").expect("main header");
    bytes[avih + 32..avih + 36].copy_from_slice(&2u32.to_le_bytes());
    let movi = bytes.windows(4).position(|part| part == b"movi").expect("movie list") - 8;
    let mut header = vec![0u8; 56];
    header[..4].copy_from_slice(b"auds");
    let mut format = vec![0u8; 16];
    format[..2].copy_from_slice(&tag.to_le_bytes());
    format[2..4].copy_from_slice(&1u16.to_le_bytes());
    format[4..8].copy_from_slice(&8000u32.to_le_bytes());
    format[8..12].copy_from_slice(&8000u32.to_le_bytes());
    format[12..14].copy_from_slice(&1u16.to_le_bytes());
    format[14..16].copy_from_slice(&8u16.to_le_bytes());
    let mut stream = Vec::new();
    stream.extend_from_slice(b"LIST");
    stream.extend_from_slice(&92u32.to_le_bytes());
    stream.extend_from_slice(b"strlstrh");
    stream.extend_from_slice(&56u32.to_le_bytes());
    stream.extend_from_slice(&header);
    stream.extend_from_slice(b"strf");
    stream.extend_from_slice(&16u32.to_le_bytes());
    stream.extend_from_slice(&format);
    let added = stream.len() as u32;
    let old_hdrl = u32::from_le_bytes(bytes[hdrl - 4..hdrl].try_into().expect("size"));
    bytes[hdrl - 4..hdrl].copy_from_slice(&(old_hdrl + added).to_le_bytes());
    let old_riff = u32::from_le_bytes(bytes[4..8].try_into().expect("size"));
    bytes[4..8].copy_from_slice(&(old_riff + added).to_le_bytes());
    bytes.splice(movi..movi, stream);
    bytes
}

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: vec!["a.md".into()], ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn show(cx: &mut VisualTestContext, ws: &Entity<Workspace>, file: &str) {
    let file = path(file);
    cx.update(|window, app| ws.update(app, |ws, cx| ws.open_path(&file, window, cx)));
    repaint(cx);
}

fn view(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Entity<FileView> {
    ws.read_with(cx, |ws, _| ws.file_view_for_test().cloned()).expect("a tab of a file")
}

#[gpui::test]
fn a_movie_opens_in_its_tab_and_is_read_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "movie.avi", &avi("vids"));
    let (ws, cx) = open(cx, &fixture);
    show(cx, &ws, "movie.avi");
    let tab = view(cx, &ws);
    assert!(tab.read_with(cx, |view, _| view.shows_video()), "the movie is shown in its tab");
    assert_eq!(tab.read_with(cx, |view, _| view.fault()), None);
    // The file is read again and is no movie: the tab shows the page with the button that opens it.
    put(&fixture, "movie.avi", b"not a movie");
    cx.update(|_window, app| tab.update(app, |tab, cx| tab.reload(cx)));
    repaint(cx);
    assert!(!tab.read_with(cx, |view, _| view.shows_video()));
    assert_eq!(tab.read_with(cx, |view, _| view.fault()), Some(video_tab::CANNOT_SHOW));
    bounds(cx, "file-fault");
    bounds(cx, "file-open");
}

#[gpui::test]
fn switching_away_pauses_the_same_movie_without_auto_resume(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "movie.avi", &avi("vids"));
    let (ws, cx) = open(cx, &fixture);
    show(cx, &ws, "movie.avi");
    let tab = view(cx, &ws);
    for _ in 0..20 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        repaint(cx);
        if tab.read_with(cx, |tab, _| tab.video_for_test()).is_some() {
            break;
        }
    }
    let player = tab.read_with(cx, |tab, _| tab.video_for_test()).expect("movie").upgrade().expect("live movie");
    for _ in 0..20 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        repaint(cx);
        if player.read_with(cx, |player, _| player.current_frame()).is_some() {
            break;
        }
    }
    assert!(player.read_with(cx, |player, _| player.current_frame()).is_some(), "playable movie loaded");
    assert_eq!(ws.read_with(cx, |ws, _| ws.active_path_for_test()).as_deref(), Some("movie.avi"));
    click(cx, "video-play");
    assert!(player.read_with(cx, |player, _| player.is_playing()));
    show(cx, &ws, "a.md");
    assert_eq!(ws.read_with(cx, |ws, _| ws.active_path_for_test()).as_deref(), Some("a.md"));
    assert!(!player.read_with(cx, |player, _| player.is_playing()));
    show(cx, &ws, "movie.avi");
    let returned =
        view(cx, &ws).read_with(cx, |tab, _| tab.video_for_test()).expect("movie").upgrade().expect("live movie");
    assert_eq!(returned.entity_id(), player.entity_id());
    assert!(!player.read_with(cx, |player, _| player.is_playing()));
    click(cx, "video-play");
    assert!(player.read_with(cx, |player, _| player.is_playing()));
    cx.update(|_window, app| {
        tab.update(app, |tab, cx| {
            tab.set_path(path("other.avi"), cx);
            assert!(matches!(tab.content, Content::Loading));
            assert!(!player.read(cx).is_playing(), "superseded movie stops before the new load finishes");
        })
    });
    repaint(cx);
    assert!(!player.read_with(cx, |player, _| player.is_playing()));
}

#[gpui::test]
fn closing_a_playing_movie_and_reopening_the_same_path_uses_a_new_paused_player(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "movie.avi", &avi("vids"));
    let (ws, cx) = open(cx, &fixture);
    show(cx, &ws, "movie.avi");
    let tab = view(cx, &ws);
    for _ in 0..20 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        repaint(cx);
        if tab.read_with(cx, |tab, _| tab.video_for_test()).is_some() {
            break;
        }
    }
    let old = tab.read_with(cx, |tab, _| tab.video_for_test()).expect("movie").upgrade().expect("live movie");
    for _ in 0..20 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        repaint(cx);
        if old.read_with(cx, |player, _| player.current_frame()).is_some() {
            break;
        }
    }
    assert!(old.read_with(cx, |player, _| player.current_frame()).is_some());
    click(cx, "video-play");
    assert!(old.read_with(cx, |player, _| player.is_playing()));
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    assert_ne!(ws.read_with(cx, |ws, _| ws.active_path_for_test()).as_deref(), Some("movie.avi"));
    assert!(!old.read_with(cx, |player, _| player.is_playing()), "closing pauses the removed movie");

    show(cx, &ws, "movie.avi");
    let reopened = view(cx, &ws);
    for _ in 0..20 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        repaint(cx);
        if reopened.read_with(cx, |tab, _| tab.video_for_test()).is_some() {
            break;
        }
    }
    let new = reopened.read_with(cx, |tab, _| tab.video_for_test()).expect("movie").upgrade().expect("live movie");
    assert_ne!(old.entity_id(), new.entity_id());
    assert!(!new.read_with(cx, |player, _| player.is_playing()));
}

#[gpui::test]
fn a_movie_that_cannot_be_shown_keeps_the_button_of_the_system(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "movie.avi", b"not a movie");
    let (ws, cx) = open(cx, &fixture);
    show(cx, &ws, "movie.avi");
    let tab = view(cx, &ws);
    assert!(!tab.read_with(cx, |view, _| view.shows_video()));
    assert_eq!(tab.read_with(cx, |view, _| view.fault()), Some(video_tab::CANNOT_SHOW));
    click(cx, "file-open");
    let expected = fixture.root.join("movie.avi");
    assert_eq!(tab.read_with(cx, |view, _| view.opened().to_vec()), vec![expected]);
}

#[gpui::test]
fn a_movie_with_an_audio_stream_is_not_shown(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "movie.avi", &avi("auds"));
    let (ws, cx) = open(cx, &fixture);
    show(cx, &ws, "movie.avi");
    let tab = view(cx, &ws);
    assert!(!tab.read_with(cx, |view, _| view.shows_video()));
    assert_eq!(tab.read_with(cx, |view, _| view.fault()), Some(video_tab::CANNOT_SHOW));
}

#[test]
fn pcm_header_is_accepted_and_unsupported_or_malformed_audio_falls_back() {
    let movie = avi_with_pcm(1);
    assert!(video_tab::supported(&movie));
    assert!(!video_tab::supported(&avi_with_pcm(3)));
    let mut malformed = movie;
    let format = malformed.windows(4).rposition(|part| part == b"strf").expect("audio format");
    malformed[format + 4..format + 8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(!video_tab::supported(&malformed));
}

#[gpui::test]
fn pcm_movie_opens_in_its_tab_without_starting_audio(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "movie.avi", &avi_with_pcm(1));
    let (ws, cx) = open(cx, &fixture);
    show(cx, &ws, "movie.avi");
    let tab = view(cx, &ws);
    assert!(tab.read_with(cx, |view, _| view.shows_video()));
}

#[test]
fn a_movie_that_is_too_large_is_a_page() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let file = path("movie.avi");
    let movie = std::fs::File::create(file.to_fs(dir.path())).expect("a file");
    movie.set_len(crate::video::read::MAX_BYTES + 1).expect("a large file");
    let loaded = load(dir.path(), &file, |_| panic!("a movie is no picture"));
    match loaded.content {
        Content::Page(Some(fault)) => assert_eq!(fault, video_tab::TOO_LARGE),
        _ => panic!("a movie this large is not read"),
    }
}

#[test]
fn a_movie_that_cannot_be_read_is_a_page() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let file = path("movie.avi");
    let loaded = load(dir.path(), &file, |_| panic!("a movie is no picture"));
    match loaded.content {
        Content::Page(Some(fault)) => assert_eq!(fault, super::CANNOT_READ),
        _ => panic!("a movie that is not there is not read"),
    }
}

#[test]
fn a_directory_named_as_a_movie_is_a_page() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let file = path("movie.avi");
    fs::create_dir(file.to_fs(dir.path())).expect("a directory");
    let loaded = load(dir.path(), &file, |_| panic!("a movie is no picture"));
    assert!(matches!(loaded.content, Content::Page(Some(super::CANNOT_READ))));
}

#[gpui::test]
fn a_movie_goes_with_the_tab_that_shows_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "movie.avi", &avi("vids"));
    let root = fixture.root.clone();
    let file = path("movie.avi");
    let tab = cx.update(|app| app.new(|cx| FileView::new(file, root, cx)));
    cx.run_until_parked();
    let movie = tab.read_with(cx, |tab, _| tab.video_for_test()).expect("a movie");
    assert!(movie.upgrade().is_some(), "the movie is alive with its tab");
}

#[test]
fn the_header_of_a_movie_tells_what_it_holds() {
    assert!(video_tab::supported(&avi("vids")));
    assert!(!video_tab::supported(&avi("auds")));
    assert!(!video_tab::supported(b"not a movie"));
    assert!(!video_tab::supported(&[]));
}

#[gpui::test]
fn an_mp4_opens_in_a_video_tab(cx: &mut TestAppContext) {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return;
    }
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "movie.mp4", include_bytes!("../../tests/fixtures/short.mp4"));
    let (ws, cx) = open(cx, &fixture);
    show(cx, &ws, "movie.mp4");
    let tab = view(cx, &ws);
    assert!(tab.read_with(cx, |view, _| view.shows_video()));
}
