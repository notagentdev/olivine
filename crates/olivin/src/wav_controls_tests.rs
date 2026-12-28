//! Headless tests of the controls of a WAV file: the note is a pretend sound, so no audio device is touched.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

use crate::ui_tests::{advance, bounds, click, repaint, selector};
use crate::workspace::wav_controls::{Sound, WavControls};

/// What the pretend note of a test has been asked to do, and what it answers.
#[derive(Default)]
struct Note {
    duration: Duration,
    position: Duration,
    playing: bool,
    finished: bool,
    failure: Option<String>,
    /// What `play` answers instead of playing.
    refusal: Option<String>,
    played: usize,
    paused: usize,
    stopped: usize,
    sought: Vec<Duration>,
}

impl Note {
    fn of(duration: Duration) -> Self {
        Self { duration, ..Self::default() }
    }
}

/// The note of a test: every call is recorded, and nothing is played.
struct Fake(Rc<RefCell<Note>>);

impl Sound for Fake {
    fn duration(&self) -> Duration {
        self.0.borrow().duration
    }

    fn position(&self) -> Duration {
        self.0.borrow().position
    }

    fn playing(&self) -> bool {
        self.0.borrow().playing
    }

    fn finished(&self) -> bool {
        self.0.borrow().finished
    }

    fn failure(&self) -> Option<String> {
        self.0.borrow().failure.clone()
    }

    fn play(&self) -> Result<(), String> {
        let mut note = self.0.borrow_mut();
        note.played += 1;
        if let Some(refusal) = &note.refusal {
            return Err(refusal.clone());
        }
        note.playing = true;
        note.finished = false;
        Ok(())
    }

    fn pause(&self) {
        let mut note = self.0.borrow_mut();
        note.paused += 1;
        note.playing = false;
    }

    fn seek(&self, to: Duration) {
        let mut note = self.0.borrow_mut();
        note.sought.push(to);
        note.position = to;
        note.finished = false;
    }

    fn stop(&mut self) {
        let mut note = self.0.borrow_mut();
        note.stopped += 1;
        note.playing = false;
    }
}

/// The controls of a note of `duration`, in a window, and the window.
fn window(
    cx: &mut TestAppContext,
    duration: Duration,
) -> (Entity<WavControls>, Rc<RefCell<Note>>, &mut VisualTestContext) {
    let note = Rc::new(RefCell::new(Note::of(duration)));
    let sound = note.clone();
    cx.update(olivin_ui::init);
    let (controls, cx) = cx.add_window_view(move |_, _| {
        WavControls::open(&[], move |_| {
            let sound: Box<dyn Sound> = Box::new(Fake(sound.clone()));
            Ok(sound)
        })
    });
    cx.simulate_resize(size(px(500.), px(400.)));
    repaint(cx);
    (controls, note, cx)
}

/// The controls of a file that cannot be played, in a window, and the window.
fn broken(cx: &mut TestAppContext) -> (Entity<WavControls>, &mut VisualTestContext) {
    cx.update(olivin_ui::init);
    let (controls, cx) =
        cx.add_window_view(|_, _| WavControls::open(&[], |_| Err("these bytes are not a WAV file".to_owned())));
    cx.simulate_resize(size(px(500.), px(400.)));
    repaint(cx);
    (controls, cx)
}

#[gpui::test]
fn a_play_button_starts_the_note_and_then_pauses_it(cx: &mut TestAppContext) {
    let (controls, note, cx) = window(cx, Duration::from_secs(12));
    assert_eq!(controls.read_with(cx, |controls, _| controls.label_for_test()), "Play");

    click(cx, "wav-play");
    assert_eq!(note.borrow().played, 1);
    assert!(note.borrow().playing);
    assert_eq!(controls.read_with(cx, |controls, _| controls.label_for_test()), "Pause");

    click(cx, "wav-play");
    assert_eq!(note.borrow().paused, 1);
    assert!(!note.borrow().playing);
    assert_eq!(controls.read_with(cx, |controls, _| controls.label_for_test()), "Play");
}

#[gpui::test]
fn the_time_is_what_has_played_of_what_there_is(cx: &mut TestAppContext) {
    let (controls, note, cx) = window(cx, Duration::from_secs(12));
    note.borrow_mut().position = Duration::from_secs(3);
    repaint(cx);
    assert_eq!(controls.read_with(cx, |controls, _| controls.clock_for_test()), "0:03 / 0:12");
}

#[gpui::test]
fn a_click_on_the_track_goes_to_that_share_of_the_note(cx: &mut TestAppContext) {
    let (controls, note, cx) = window(cx, Duration::from_secs(4));
    let track = bounds(cx, "wav-track");
    let quarter = point(track.origin.x + track.size.width * 0.25, track.center().y);
    cx.simulate_click(quarter, Modifiers::default());
    cx.run_until_parked();
    let sought = note.borrow().sought.clone();
    assert_eq!(sought.len(), 1, "the press went to the note once");
    let to = sought.first().copied().unwrap_or_default();
    assert!((to.as_secs_f32() - 1.0).abs() < 0.05, "{to:?} is a quarter of four seconds");
    assert_eq!(controls.read_with(cx, |controls, _| controls.clock_for_test()), "0:01 / 0:04");
}

#[gpui::test]
fn a_device_that_will_not_play_says_why(cx: &mut TestAppContext) {
    let (controls, note, cx) = window(cx, Duration::from_secs(12));
    note.borrow_mut().refusal = Some("the audio device failed: no output device".to_owned());
    click(cx, "wav-play");
    repaint(cx);
    assert_eq!(
        controls.read_with(cx, |controls, _| controls.trouble_for_test()).as_deref(),
        Some("the audio device failed: no output device")
    );
    assert_eq!(controls.read_with(cx, |controls, _| controls.label_for_test()), "Play", "it did not start");
    // The sentence is on the tab, and no timer keeps running for a note that never played.
    bounds(cx, "wav-error");
    assert!(!controls.read_with(cx, |controls, _| controls.ticking()));
}

#[gpui::test]
fn a_note_that_reached_its_end_offers_a_replay(cx: &mut TestAppContext) {
    let (controls, note, cx) = window(cx, Duration::from_secs(4));
    {
        let mut note = note.borrow_mut();
        note.finished = true;
        note.position = note.duration;
    }
    repaint(cx);
    assert_eq!(controls.read_with(cx, |controls, _| controls.label_for_test()), "Replay");

    click(cx, "wav-play");
    assert_eq!(note.borrow().sought, vec![Duration::ZERO], "it plays from its start again");
    assert_eq!(note.borrow().played, 1);
    assert!(note.borrow().playing);
}

#[gpui::test]
fn the_time_is_counted_up_only_while_the_note_plays(cx: &mut TestAppContext) {
    let (controls, note, cx) = window(cx, Duration::from_secs(12));
    assert!(!controls.read_with(cx, |controls, _| controls.ticking()), "nothing plays, no timer");
    click(cx, "wav-play");
    assert!(controls.read_with(cx, |controls, _| controls.ticking()), "a playing note counts its time up");
    advance(cx, 1_000);
    assert!(controls.read_with(cx, |controls, _| controls.ticking()), "and keeps counting");
    assert_eq!(note.borrow().played, 1, "the timer only reads the note");

    click(cx, "wav-play");
    assert!(!controls.read_with(cx, |controls, _| controls.ticking()), "a paused note has no time to count");
}

#[gpui::test]
fn a_note_is_silenced_when_the_tab_lets_it_go(cx: &mut TestAppContext) {
    let (controls, note, cx) = window(cx, Duration::from_secs(12));
    click(cx, "wav-play");
    assert!(note.borrow().playing);

    controls.update(cx, |controls, cx| controls.stop(cx));
    assert_eq!(note.borrow().stopped, 1, "the device was told to stop");
    assert!(!note.borrow().playing);
    assert!(!controls.read_with(cx, |controls, _| controls.ticking()));
    assert_eq!(controls.read_with(cx, |controls, _| controls.label_for_test()), "Play");
}

#[gpui::test]
fn a_file_that_cannot_be_read_is_a_sentence_instead_of_a_sound(cx: &mut TestAppContext) {
    let (controls, cx) = broken(cx);
    assert_eq!(
        controls.read_with(cx, |controls, _| controls.trouble_for_test()).as_deref(),
        Some("these bytes are not a WAV file")
    );
    bounds(cx, "wav-error");
    assert!(cx.debug_bounds(selector("wav-play")).is_none(), "there is nothing to play");
}
