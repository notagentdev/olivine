//! The video player through its window: play, pause, seek, replay and a file
//! that cannot be read.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyView, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

use super::VideoView;

/// The window the player is drawn in.
const WINDOW: (f32, f32) = (320.0, 240.0);

/// A selector gpui can keep for the rest of the test.
fn selector(key: &str) -> &'static str {
    Box::leak(key.to_string().into_boxed_str())
}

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
fn avi(frames: usize) -> Vec<u8> {
    avi_with_audio(frames, false)
}

fn avi_with_audio(frames: usize, audio: bool) -> Vec<u8> {
    let mut avih = vec![0_u8; 56];
    avih[24..28].copy_from_slice(&(if audio { 2_u32 } else { 1_u32 }).to_le_bytes());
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
    if audio {
        let mut strh = vec![0; 56];
        strh[..4].copy_from_slice(b"auds");
        let mut format = Vec::new();
        format.extend_from_slice(&1_u16.to_le_bytes());
        format.extend_from_slice(&1_u16.to_le_bytes());
        format.extend_from_slice(&8000_u32.to_le_bytes());
        format.extend_from_slice(&16000_u32.to_le_bytes());
        format.extend_from_slice(&2_u16.to_le_bytes());
        format.extend_from_slice(&16_u16.to_le_bytes());
        header.extend_from_slice(&list(b"strl", &[&chunk(b"strh", &strh)[..], &chunk(b"strf", &format)[..]].concat()));
    }

    let mut movie = Vec::new();
    for number in 0..frames {
        let color = if number % 2 == 0 { [220, 30, 10] } else { [10, 30, 220] };
        movie.extend_from_slice(&chunk(b"00dc", &jpeg(color)));
    }

    if audio {
        movie.extend_from_slice(&chunk(b"01wb", &[0; 16]));
    }
    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&list(b"hdrl", &header));
    body.extend_from_slice(&list(b"movi", &movie));

    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

/// Draws one frame of the player.
fn draw(view: &Entity<VideoView>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.0), px(0.0)), size(px(WINDOW.0), px(WINDOW.1)), |_, _| AnyView::from(view.clone()));
}

/// Repaints the window.
fn repaint(cx: &mut VisualTestContext) {
    cx.update(|_, _| {});
    cx.run_until_parked();
}

/// Moves the clock on and draws again.
fn advance(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
    repaint(cx);
}

/// Whether the player draws the element `key`.
fn drawn(cx: &mut VisualTestContext, key: &str) -> bool {
    cx.debug_bounds(selector(key)).is_some()
}

/// The bounds of the element `key`.
fn bounds(cx: &mut VisualTestContext, key: &str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(selector(key)).unwrap_or_else(|| panic!("no element called {key:?}"))
}

/// Clicks the element `key`.
fn click(cx: &mut VisualTestContext, key: &str) {
    let center = bounds(cx, key).center();
    cx.simulate_click(center, Modifiers::none());
    cx.run_until_parked();
    repaint(cx);
}

/// Opens the player on the given bytes and waits for the first frame.
fn open(cx: &mut TestAppContext, bytes: Vec<u8>) -> (Entity<VideoView>, &mut VisualTestContext) {
    cx.update(olivin_ui::init);
    let (view, cx) = cx.add_window_view(|_, cx| VideoView::new("clip.avi".to_owned(), bytes, cx));
    cx.simulate_resize(size(px(WINDOW.0), px(WINDOW.1)));
    for _ in 0..20 {
        advance(cx, 50);
        draw(&view, cx);
        if drawn(cx, "video-play") || drawn(cx, "video-error") {
            break;
        }
    }
    (view, cx)
}

/// The frame that is on screen.
fn current(cx: &mut VisualTestContext, view: &Entity<VideoView>) -> Option<usize> {
    view.read_with(cx, |view, _| view.current_frame())
}

#[derive(Clone, Default)]
struct Probe {
    playing: Rc<std::cell::Cell<bool>>,
    position: Rc<std::cell::Cell<Duration>>,
}

impl super::sound::Transport for Probe {
    fn play(&self) -> Result<(), String> {
        self.playing.set(true);
        Ok(())
    }
    fn pause(&self) {
        self.playing.set(false);
    }
    fn seek(&self, position: Duration) {
        self.position.set(position);
    }
    fn position(&self) -> Duration {
        self.position.get()
    }
    fn duration(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn playing(&self) -> bool {
        self.playing.get()
    }
}

#[gpui::test]
fn pcm_movie_uses_audio_clock_and_pauses_when_hidden(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi_with_audio(3, true));
    let probe = Probe::default();
    view.update(cx, |view, _| {
        let super::Status::Ready(ready) = &mut view.status else { panic!("a PCM movie") };
        assert!(ready.sound.is_some());
        ready.sound = Some(super::sound::Sound::with_transport(probe.clone()));
    });
    click(cx, "video-play");
    assert!(probe.playing.get());
    probe.position.set(Duration::from_millis(600));
    advance(cx, 50);
    assert_eq!(current(cx, &view), Some(1));
    view.update(cx, |view, cx| view.set_visible(false, cx));
    assert!(!probe.playing.get());
    view.update(cx, |view, cx| view.set_visible(true, cx));
    repaint(cx);
    assert!(!probe.playing.get(), "showing the movie never starts sound");
    click(cx, "video-play");
    assert!(probe.playing.get());
    click(cx, "video-pause");
    assert!(!probe.playing.get());
}

#[gpui::test]
fn short_audio_does_not_end_the_movie_and_replay_restarts_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi_with_audio(3, true));
    let probe = Probe::default();
    view.update(cx, |view, _| {
        let super::Status::Ready(ready) = &mut view.status else { panic!("a PCM movie") };
        ready.sound = Some(super::sound::Sound::with_transport(probe.clone()));
    });
    click(cx, "video-play");
    probe.position.set(Duration::from_secs(1));
    probe.playing.set(false);
    advance(cx, 50);
    assert!(!view.read_with(cx, |view, _| view.has_ended()));
    advance(cx, 600);
    assert!(view.read_with(cx, |view, _| view.has_ended()));
    repaint(cx);
    click(cx, "video-replay");
    assert_eq!(probe.position.get(), Duration::ZERO);
    assert!(!probe.playing.get());
    repaint(cx);
    click(cx, "video-play");
    assert!(probe.playing.get());
}

#[gpui::test]
fn rapid_audio_seeks_ignore_a_late_decode_and_replay_from_zero(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi_with_audio(3, true));
    let probe = Probe::default();
    view.update(cx, |view, _| {
        let super::Status::Ready(ready) = &mut view.status else { panic!("a PCM movie") };
        ready.sound = Some(super::sound::Sound::with_transport(probe.clone()));
        ready.decoding = Some((1, 77));
        ready.generation = 77;
    });
    click(cx, "video-play");
    let track = bounds(cx, "video-track");
    let left = f32::from(track.origin.x);
    let width = f32::from(track.size.width);
    let y = f32::from(track.center().y);
    cx.simulate_click(point(px(left + width - 1.0), px(y)), Modifiers::none());
    assert_eq!(probe.position.get(), Duration::from_secs(1));
    assert!(!probe.playing.get(), "seeking past the audio pauses it");
    cx.simulate_click(point(px(left + width / 2.0), px(y)), Modifiers::none());
    assert_eq!(probe.position.get(), Duration::from_millis(500));
    assert!(probe.playing.get(), "the final seek resumes at its audio timestamp");
    view.update(cx, |view, cx| {
        let super::Status::Ready(ready) = &mut view.status else { panic!("a PCM movie") };
        assert_eq!(ready.wanted, 1);
        assert!(matches!(ready.take_result(1, 77, Err("late failure".into())), Some(super::Outcome::Stale)));
        view.request_frame(cx);
    });
    advance(cx, 50);
    assert_eq!(current(cx, &view), Some(1));
    probe.position.set(Duration::from_secs(1));
    probe.playing.set(false);
    advance(cx, 50);
    advance(cx, 600);
    assert!(view.read_with(cx, |view, _| view.has_ended()));
    repaint(cx);
    click(cx, "video-replay");
    assert_eq!(probe.position.get(), Duration::ZERO);
    assert!(!probe.playing.get());
    click(cx, "video-play");
    assert!(probe.playing.get());
    assert_eq!(probe.position.get(), Duration::ZERO);
}

#[gpui::test]
fn hiding_while_loading_never_starts_playback_on_restore(cx: &mut TestAppContext) {
    cx.update(olivin_ui::init);
    let (view, cx) = cx.add_window_view(|_, cx| VideoView::new("clip.avi".into(), avi_with_audio(2, true), cx));
    view.update(cx, |view, cx| view.set_visible(false, cx));
    advance(cx, 50);
    view.update(cx, |view, cx| view.set_visible(true, cx));
    advance(cx, 50);
    assert!(!view.read_with(cx, |view, _| view.is_playing()));
}

#[gpui::test]
fn timer_is_only_armed_for_playback_and_is_not_duplicated(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi(3));
    assert!(!view.read_with(cx, |view, _| view.timer_running));
    advance(cx, 200);
    assert!(!view.read_with(cx, |view, _| view.timer_running));
    click(cx, "video-play");
    assert!(view.read_with(cx, |view, _| view.timer_running));
    click(cx, "video-pause");
    advance(cx, 100);
    assert!(!view.read_with(cx, |view, _| view.timer_running));
    click(cx, "video-play");
    view.update(cx, |view, cx| view.start_timer(cx));
    assert!(view.read_with(cx, |view, _| view.timer_running));
    click(cx, "video-pause");
    advance(cx, 100);
    assert!(!view.read_with(cx, |view, _| view.timer_running));
}

#[gpui::test]
fn delayed_timer_uses_monotonic_elapsed_and_excludes_paused_time(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi(4));
    click(cx, "video-play");
    advance(cx, 1_100);
    assert_eq!(current(cx, &view), Some(2));
    click(cx, "video-pause");
    advance(cx, 5_000);
    assert_eq!(current(cx, &view), Some(2));
    click(cx, "video-play");
    advance(cx, 500);
    assert_eq!(current(cx, &view), Some(3));
}

#[gpui::test]
fn plays_and_pauses_the_movie(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi(2));
    assert!(drawn(cx, "video-play"), "the player is ready");
    assert_eq!(current(cx, &view), Some(0));

    click(cx, "video-play");
    advance(cx, 600);
    assert_eq!(current(cx, &view), Some(1), "the second frame is on screen");
    assert!(drawn(cx, "video-pause"), "the button says pause while playing");

    click(cx, "video-pause");
    let paused = current(cx, &view);
    advance(cx, 600);
    assert_eq!(current(cx, &view), paused, "a paused movie stays where it is");
    assert!(drawn(cx, "video-play"), "the button says play while paused");
}

#[gpui::test]
fn seeks_to_the_frame_under_the_pointer(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi(3));
    let track = bounds(cx, "video-track");
    let x = f32::from(track.origin.x) + f32::from(track.size.width) - 1.0;
    let y = f32::from(track.center().y);
    cx.simulate_click(point(px(x), px(y)), Modifiers::none());
    cx.run_until_parked();
    repaint(cx);
    advance(cx, 50);
    assert_eq!(current(cx, &view), Some(2), "the last frame is on screen");
}

#[gpui::test]
fn replays_the_movie_after_it_ends(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi(2));
    click(cx, "video-play");
    advance(cx, 1_200);
    assert!(drawn(cx, "video-replay"), "the movie ended and offers a replay");

    click(cx, "video-replay");
    advance(cx, 50);
    assert_eq!(current(cx, &view), Some(0), "the replay starts at the beginning");
}

#[gpui::test]
fn shows_a_message_for_a_file_that_cannot_be_read(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, b"not an avi file".to_vec());
    assert!(drawn(cx, "video-error"), "the player says what is wrong");
    assert!(drawn(cx, "video-error-name"), "the player names the file");
    assert!(!drawn(cx, "video-play"), "there is nothing to play");
}

#[gpui::test]
fn a_seek_while_a_frame_is_decoding_still_reaches_the_wanted_frame(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi(3));
    let track = bounds(cx, "video-track");
    let y = f32::from(track.center().y);
    let left = f32::from(track.origin.x);
    let width = f32::from(track.size.width);

    // Two seeks in a row: the second one arrives while the first frame is still being decoded.
    cx.simulate_mouse_down(point(px(left + width / 3.0), px(y)), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(point(px(left + width / 3.0), px(y)), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_down(point(px(left + width - 1.0), px(y)), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(point(px(left + width - 1.0), px(y)), MouseButton::Left, Modifiers::default());

    advance(cx, 200);
    assert_eq!(current(cx, &view), Some(2), "the last frame is on screen");
}

#[gpui::test]
fn hiding_a_paused_movie_invalidates_pending_seek(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, avi(3));
    let track = bounds(cx, "video-track");
    cx.simulate_click(point(track.origin.x + track.size.width - px(1.), track.center().y), Modifiers::none());
    view.update(cx, |view, cx| {
        let super::Status::Ready(ready) = &mut view.status else { panic!("a ready movie") };
        ready.decoding = Some((2, 77));
        ready.generation = 77;
        view.set_visible(false, cx);
        let super::Status::Ready(ready) = &mut view.status else { panic!("a ready movie") };
        assert!(matches!(ready.take_result(2, 77, Err("late".to_owned())), Some(super::Outcome::Stale)));
        assert_eq!(ready.wanted, ready.current);
    });
}

#[test]
fn a_stale_frame_result_frees_the_decoder_for_the_wanted_frame() {
    let movie = super::avi::decode(avi(3)).expect("the AVI is read");
    let timeline = super::timeline::Timeline::from_movie(&movie).expect("a timeline");
    let mut ready = super::Ready {
        movie: Arc::new(movie),
        timeline,
        sound: None,
        image: None,
        current: 0,
        wanted: 2,
        decoding: Some((1, 7)),
        generation: 7,
        elapsed: Duration::ZERO,
        clock: None,
        ended: false,
        audio_exhausted: false,
        track: Rc::new(RefCell::new(None)),
    };

    let outcome = ready.take_result(1, 7, Err("the frame is stale".to_owned()));
    assert!(matches!(outcome, Some(super::Outcome::Stale)), "{outcome:?}");
    assert!(ready.decoding.is_none(), "the decoder is free for the wanted frame");
    assert_eq!(ready.current, 0, "the stale frame is not on screen");
}

#[test]
fn replacing_frames_returns_the_old_image_for_atlas_release() {
    let movie = super::avi::decode(avi(3)).expect("the AVI is read");
    let timeline = super::timeline::Timeline::from_movie(&movie).expect("a timeline");
    let first = super::frame::decode(&movie, 0).expect("first frame");
    let first_weak = Arc::downgrade(&first);
    let next = super::frame::decode(&movie, 1).expect("next frame");
    let mut ready = super::Ready {
        movie: Arc::new(movie),
        timeline,
        sound: None,
        image: Some(first),
        current: 0,
        wanted: 1,
        decoding: Some((1, 1)),
        generation: 1,
        elapsed: Duration::ZERO,
        clock: None,
        ended: false,
        audio_exhausted: false,
        track: Rc::new(RefCell::new(None)),
    };
    let outcome = ready.take_result(1, 1, Ok(next));
    let Some(super::Outcome::Shown(previous)) = outcome else { panic!("a new frame") };
    assert!(first_weak.upgrade().is_some());
    drop(previous);
    assert!(first_weak.upgrade().is_none());
}

#[test]
fn pausing_invalidates_a_pending_completion_even_for_the_displayed_frame() {
    let movie = super::avi::decode(avi(2)).expect("the AVI is read");
    let mut timeline = super::timeline::Timeline::from_movie(&movie).expect("a timeline");
    timeline.play();
    let mut ready = super::Ready {
        movie: Arc::new(movie),
        timeline,
        sound: None,
        image: None,
        current: 0,
        wanted: 0,
        decoding: Some((0, 7)),
        generation: 7,
        elapsed: Duration::ZERO,
        clock: None,
        ended: false,
        audio_exhausted: false,
        track: Rc::new(RefCell::new(None)),
    };
    ready.pause();
    let outcome = ready.take_result(0, 7, Err("late error".to_owned()));
    assert!(matches!(outcome, Some(super::Outcome::Stale)));
    assert!(ready.decoding.is_none());
    assert!(!ready.timeline.is_playing());
}
