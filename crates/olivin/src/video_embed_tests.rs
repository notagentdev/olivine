//! Headless tests of a video file inside a note: the note shows the same player a video tab shows.

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use olivin_core::VaultPath;

use super::{Gate, VideoEmbed, is_video};
use crate::ui_tests::{advance, bounds, click, repaint, selector};
use crate::video::VideoView;

/// One JPEG picture of a flat colour.
fn jpeg(color: [u8; 3]) -> Vec<u8> {
    let picture = RgbImage::from_pixel(2, 2, Rgb(color));
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, 100).encode_image(&picture).unwrap();
    bytes
}

/// One RIFF chunk.
fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(id);
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(body);
    if body.len() % 2 == 1 {
        bytes.push(0);
    }
    bytes
}

/// One RIFF list.
fn list(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut inner = kind.to_vec();
    inner.extend_from_slice(body);
    chunk(b"LIST", &inner)
}

/// A little AVI file with the given number of coloured frames.
#[test]
fn recognizes_mp4_and_avi_embeds() {
    assert!(is_video(&VaultPath::new("movie.MP4").unwrap()));
    assert!(is_video(&VaultPath::new("movie.avi").unwrap()));
    assert!(!is_video(&VaultPath::new("movie.txt").unwrap()));
}

fn avi(frames: usize) -> Vec<u8> {
    let mut avih = vec![0_u8; 56];
    avih[24..28].copy_from_slice(&1_u32.to_le_bytes());
    avih[32..36].copy_from_slice(&2_u32.to_le_bytes());
    avih[36..40].copy_from_slice(&2_u32.to_le_bytes());

    let mut strh = vec![0_u8; 32];
    strh[0..4].copy_from_slice(b"vids");
    strh[4..8].copy_from_slice(b"MJPG");
    strh[20..24].copy_from_slice(&1_u32.to_le_bytes());
    strh[24..28].copy_from_slice(&2_u32.to_le_bytes());

    let mut strf = vec![0_u8; 20];
    strf[4..8].copy_from_slice(&2_u32.to_le_bytes());
    strf[8..12].copy_from_slice(&2_u32.to_le_bytes());
    strf[16..20].copy_from_slice(b"MJPG");

    let mut header = Vec::new();
    header.extend_from_slice(&chunk(b"avih", &avih));
    let mut stream = Vec::new();
    stream.extend_from_slice(&chunk(b"strh", &strh));
    stream.extend_from_slice(&chunk(b"strf", &strf));
    header.extend_from_slice(&list(b"strl", &stream));

    let mut movie = Vec::new();
    for number in 0..frames {
        let color = if number % 2 == 0 { [220, 30, 10] } else { [10, 30, 220] };
        movie.extend_from_slice(&chunk(b"00dc", &jpeg(color)));
    }

    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&list(b"hdrl", &header));
    body.extend_from_slice(&list(b"movi", &movie));

    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

/// A gate that says the note is hidden while `hidden` is set.
fn gate(hidden: Rc<RefCell<bool>>) -> Gate {
    Rc::new(move |_| *hidden.borrow())
}

/// The embed in a window, and the window.
fn window(cx: &mut TestAppContext) -> (Entity<VideoEmbed>, Rc<RefCell<bool>>, &mut VisualTestContext) {
    let hidden = Rc::new(RefCell::new(false));
    cx.update(olivin_ui::init);
    let (embed, cx) = cx.add_window_view(|_, _| VideoEmbed::reading("clip.avi".to_owned()));
    cx.simulate_resize(size(px(500.), px(400.)));
    repaint(cx);
    (embed, hidden, cx)
}

/// Opens `path` of the vault at `root` in the embed and waits for its player.
fn open(
    embed: &Entity<VideoEmbed>,
    path: VaultPath,
    root: PathBuf,
    hidden: Rc<RefCell<bool>>,
    cx: &mut VisualTestContext,
) {
    let gate = gate(hidden);
    embed.update(cx, |embed, cx| embed.open(path, root, gate, cx));
    for _ in 0..20 {
        advance(cx, 50);
        if cx.debug_bounds(selector("video-play")).is_some() || cx.debug_bounds(selector("video-error")).is_some() {
            break;
        }
    }
}

/// The player of the embed, once it is ready.
fn player(embed: &Entity<VideoEmbed>, cx: &mut VisualTestContext) -> Entity<VideoView> {
    embed.read_with(cx, |embed, _| embed.player_for_test()).expect("the embed has a player")
}

/// Whether the player is playing.
fn playing(player: &Entity<VideoView>, cx: &mut VisualTestContext) -> bool {
    player.read_with(cx, |player, _| player.is_playing())
}

#[gpui::test]
fn a_video_file_in_a_note_shows_its_player(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temporary vault");
    fs::write(dir.path().join("clip.avi"), avi(2)).expect("write the video file");
    let Some(path) = VaultPath::new("clip.avi") else { panic!("a plain file name") };

    let (embed, hidden, cx) = window(cx);
    open(&embed, path, dir.path().to_path_buf(), hidden, cx);

    bounds(cx, "video-embed");
    bounds(cx, "video-name");
    bounds(cx, "video-play");
}

#[gpui::test]
fn reopening_a_video_embed_stops_the_old_player_before_reading(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("clip.avi"), avi(2)).unwrap();
    let path = VaultPath::new("clip.avi").unwrap();
    let (embed, hidden, cx) = window(cx);
    open(&embed, path.clone(), dir.path().to_path_buf(), hidden.clone(), cx);
    let old = player(&embed, cx);
    click(cx, "video-play");
    assert!(playing(&old, cx));
    embed.update(cx, |embed, cx| embed.open(path, dir.path().to_path_buf(), gate(hidden), cx));
    assert!(!playing(&old, cx));
    assert!(embed.read_with(cx, |embed, _| embed.player_for_test()).is_none());
}

#[gpui::test]
fn a_note_that_is_hidden_pauses_its_player(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temporary vault");
    fs::write(dir.path().join("clip.avi"), avi(2)).expect("write the video file");
    let Some(path) = VaultPath::new("clip.avi") else { panic!("a plain file name") };

    let (embed, hidden, cx) = window(cx);
    open(&embed, path, dir.path().to_path_buf(), hidden.clone(), cx);

    let player = player(&embed, cx);
    click(cx, "video-play");
    assert!(playing(&player, cx), "the press starts the movie");

    // The tab of the note is no longer the one on screen: the next beat pauses it.
    *hidden.borrow_mut() = true;
    advance(cx, 500);
    assert!(!playing(&player, cx), "a hidden note is not watched");

    // Coming back does not start it again: it waits for the button.
    *hidden.borrow_mut() = false;
    advance(cx, 500);
    assert!(!playing(&player, cx), "a shown note does not start itself");
}

#[gpui::test]
fn a_video_loaded_while_hidden_waits_for_a_play_press(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temporary vault");
    fs::write(dir.path().join("clip.avi"), avi(2)).expect("write the video");
    let path = VaultPath::new("clip.avi").expect("a file name");
    let (embed, hidden, cx) = window(cx);
    *hidden.borrow_mut() = true;
    open(&embed, path, dir.path().to_path_buf(), hidden.clone(), cx);
    let player = player(&embed, cx);
    assert!(!playing(&player, cx));
    *hidden.borrow_mut() = false;
    advance(cx, 500);
    assert!(!playing(&player, cx));
    click(cx, "video-play");
    assert!(playing(&player, cx));
}

#[gpui::test]
fn a_video_file_that_cannot_be_read_says_why(cx: &mut TestAppContext) {
    let (embed, hidden, cx) = window(cx);
    let Some(missing) = VaultPath::new("missing.avi") else { panic!("a plain file name") };
    open(&embed, missing, std::env::temp_dir(), hidden, cx);

    let trouble = embed.read_with(cx, |embed, _| embed.trouble_for_test().map(str::to_owned));
    assert!(
        trouble.as_deref().is_some_and(|trouble| trouble.contains("cannot be read")),
        "the file says why it is not a movie: {trouble:?}"
    );
    bounds(cx, "video-embed-error");
    assert!(cx.debug_bounds(selector("video-play")).is_none(), "there is nothing to play");
}

#[gpui::test]
fn an_oversized_video_embed_says_why(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temporary vault");
    let path = VaultPath::new("large.avi").expect("a file name");
    fs::File::create(path.to_fs(dir.path()))
        .expect("a file")
        .set_len(crate::video::read::MAX_BYTES + 1)
        .expect("a large file");
    let (embed, hidden, cx) = window(cx);
    open(&embed, path, dir.path().to_path_buf(), hidden, cx);
    assert_eq!(
        embed.read_with(cx, |embed, _| embed.trouble_for_test().map(str::to_owned)).as_deref(),
        Some(super::TOO_LARGE)
    );
    bounds(cx, "video-embed-error");
}

#[gpui::test]
fn a_file_that_is_not_a_movie_says_why(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temporary vault");
    fs::write(dir.path().join("clip.avi"), b"not an avi file").expect("write the broken file");
    let Some(path) = VaultPath::new("clip.avi") else { panic!("a plain file name") };

    let (embed, hidden, cx) = window(cx);
    open(&embed, path, dir.path().to_path_buf(), hidden, cx);

    bounds(cx, "video-error");
    assert!(cx.debug_bounds(selector("video-play")).is_none(), "there is nothing to play");
}

#[gpui::test]
fn an_mp4_embed_has_playback_controls(cx: &mut TestAppContext) {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("clip.mp4"), include_bytes!("../tests/fixtures/short.mp4")).unwrap();
    let (embed, hidden, cx) = window(cx);
    open(&embed, VaultPath::new("clip.mp4").unwrap(), dir.path().to_path_buf(), hidden, cx);
    bounds(cx, "video-embed");
    bounds(cx, "video-play");
}
