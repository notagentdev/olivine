//! Video embeds exercised through the real workspace and note editor.

use super::*;
use crate::ui_tests::selector;
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut result = id.to_vec();
    result.extend_from_slice(&(body.len() as u32).to_le_bytes());
    result.extend_from_slice(body);
    if body.len() % 2 != 0 {
        result.push(0);
    }
    result
}

fn list(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = kind.to_vec();
    bytes.extend_from_slice(body);
    chunk(b"LIST", &bytes)
}

fn avi() -> Vec<u8> {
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
    let mut stream = chunk(b"strh", &strh);
    stream.extend_from_slice(&chunk(b"strf", &strf));
    let mut header = chunk(b"avih", &avih);
    header.extend_from_slice(&list(b"strl", &stream));
    let picture = RgbImage::from_pixel(2, 2, Rgb([200, 30, 10]));
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 100).encode_image(&picture).unwrap();
    let mut movie = Vec::new();
    for _ in 0..20 {
        movie.extend_from_slice(&chunk(b"00dc", &jpeg));
    }
    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&list(b"hdrl", &header));
    body.extend_from_slice(&list(b"movi", &movie));
    chunk(b"RIFF", &body)
}

#[gpui::test]
fn video_embed_in_a_real_note_pauses_when_another_note_is_shown(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "![[clip.avi]]\n"), ("Other.md", "other")]);
    fs::write(fixture.root.join("clip.avi"), avi()).unwrap();
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    for _ in 0..20 {
        advance(cx, 50);
        if cx.debug_bounds(selector("video-play")).is_some() {
            break;
        }
    }
    bounds(cx, "video-embed");
    let player = ws.read_with(cx, |ws, cx| {
        ws.embeds_for_test()
            .iter()
            .find_map(|(_, embed)| {
                let Embed::View(host) = embed else { return None };
                let view = host.view.clone().downcast::<super::super::video_embed::VideoEmbed>().ok()?;
                view.read(cx).player_for_test()
            })
            .expect("embedded movie player")
    });
    click(cx, "video-play");
    assert!(player.read_with(cx, |movie, _| movie.is_playing()));
    bounds(cx, "video-pause");
    open(cx, &ws, "Other.md");
    advance(cx, 500);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Other.md"));
    assert!(!player.read_with(cx, |movie, _| movie.is_playing()));
    open(cx, &ws, "Host.md");
    advance(cx, 500);
    bounds(cx, "video-play");
}

#[gpui::test]
fn visibility_follows_the_original_editor_through_a_dock_and_close(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "![[clip.avi]]\n"), ("Other.md", "other")]);
    fs::write(fixture.root.join("clip.avi"), avi()).unwrap();
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Other.md", "Host.md"]));
    let ws = workspace(cx, &root);
    let id = cx.read(|app| ws.read(app).note_for_test().unwrap().entity_id());
    let hidden = |cx: &TestAppContext| cx.read(|app| super::super::video_embed::editor_is_hidden(ws.read(app), id));
    assert!(!hidden(cx));
    command(cx, "Dock this note beside the document");
    bounds(cx, "dock-note-body");
    assert!(!hidden(cx), "a docked note remains visible behind the focused document");
    click(cx, "dock-note-centre");
    assert!(!hidden(cx), "returning to the centre keeps the same editor visible");
    press(cx, "secondary-w");
    assert!(hidden(cx), "a closed editor cannot keep playing");
}

#[gpui::test]
fn a_video_in_an_unfocused_split_remains_visible(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "![[clip.avi]]\n"), ("Other.md", "other")]);
    fs::write(fixture.root.join("clip.avi"), avi()).unwrap();
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md", "Other.md"]));
    let ws = workspace(cx, &root);
    press(cx, "secondary-1");
    command(cx, "Split right");
    let id = cx.read(|app| ws.read(app).note_for_test().unwrap().entity_id());
    click(cx, "group-0-tab-1-label");
    assert!(
        cx.read(|app| !super::super::video_embed::editor_is_hidden(ws.read(app), id)),
        "the editor remains visible in its split when the other group has focus"
    );
}

#[gpui::test]
fn failed_video_embed_opens_its_vault_file_only_on_click(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "![[clip.avi]]\n")]);
    let mut broken = avi();
    let packet = broken.windows(4).position(|part| part == b"00dc").unwrap() + 8;
    broken[packet..packet + 2].copy_from_slice(&[0, 0]);
    fs::write(fixture.root.join("clip.avi"), broken).unwrap();
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    for _ in 0..40 {
        advance(cx, 50);
        if cx.debug_bounds(selector("video-error")).is_some() {
            break;
        }
    }
    bounds(cx, "video-error");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Host.md"));
    click(cx, "video-embed-open-file");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("clip.avi"));
}

#[gpui::test]
fn unsupported_video_embed_remains_an_openable_file(cx: &mut TestAppContext) {
    let host = "![[clip.mkv]]\n";
    let fixture = Fixture::new(&[("Host.md", host), ("clip.mkv", "not an avi")]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    assert!(cx.read(|app| ws.read(app).embeds_trace.iter().any(|(_, embed)| matches!(embed, Embed::File { .. }))));
    assert!(cx.debug_bounds(selector("video-embed")).is_none());
    emit(cx, &ws, EditorEvent::OpenLink(parse(host).links.remove(0)));
    assert_eq!(active_path(cx, &ws).as_deref(), Some("clip.mkv"));
}
