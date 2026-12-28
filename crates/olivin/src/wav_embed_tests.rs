//! Headless tests of a WAV file inside a note: the note is a pretend sound, so no audio device is touched.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use olivin_core::VaultPath;

use super::WavEmbed;
use crate::ui_tests::{advance, bounds, click, repaint, selector};
use crate::wav_player::FLAC_IMPULSE;
use crate::workspace::wav_controls::{Gate, Sound};

/// What the pretend note of a test has been asked to do, and what it answers.
#[derive(Default)]
struct Note {
    duration: Duration,
    position: Duration,
    playing: bool,
    finished: bool,
    failure: Option<String>,
    played: usize,
    paused: usize,
    stopped: usize,
    sought: Vec<Duration>,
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

/// A gate that says the note is hidden while `hidden` is set.
fn gate(hidden: Rc<RefCell<bool>>) -> Gate {
    Rc::new(move |_| *hidden.borrow())
}

/// A note embedded in a note, in a window, and the window.
fn window(
    cx: &mut TestAppContext,
    duration: Duration,
) -> (Entity<WavEmbed>, Rc<RefCell<Note>>, Rc<RefCell<bool>>, &mut VisualTestContext) {
    let note = Rc::new(RefCell::new(Note { duration, ..Note::default() }));
    let sound = note.clone();
    let hidden = Rc::new(RefCell::new(false));
    let hidden_gate = gate(hidden.clone());
    cx.update(olivin_ui::init);
    let (embed, cx) = cx.add_window_view(move |_, cx| {
        WavEmbed::shown(
            "beep.wav",
            &[],
            hidden_gate,
            move |_| {
                let sound: Box<dyn Sound> = Box::new(Fake(sound.clone()));
                Ok(sound)
            },
            cx,
        )
    });
    cx.simulate_resize(size(px(500.), px(400.)));
    repaint(cx);
    (embed, note, hidden, cx)
}

#[gpui::test]
fn a_wave_file_in_a_note_shows_its_name_and_its_controls(cx: &mut TestAppContext) {
    let (_, note, _, cx) = window(cx, Duration::from_secs(4));
    bounds(cx, "wav-embed");
    bounds(cx, "wav-embed-name");
    bounds(cx, "wav-play");
    assert_eq!(note.borrow().played, 0, "nothing plays until it is asked to");
}

#[gpui::test]
fn a_note_plays_only_when_its_controls_are_pressed(cx: &mut TestAppContext) {
    let (_, note, _, cx) = window(cx, Duration::from_secs(4));
    click(cx, "wav-play");
    assert_eq!(note.borrow().played, 1, "the press went to the note");
    assert!(note.borrow().playing);
    click(cx, "wav-play");
    assert_eq!(note.borrow().paused, 1, "a second press pauses it");
    assert!(!note.borrow().playing);
    assert_eq!(note.borrow().stopped, 0, "a pause is not a stop");
}

#[gpui::test]
fn a_note_that_is_no_longer_shown_pauses_and_comes_back_paused(cx: &mut TestAppContext) {
    let (_, note, hidden, cx) = window(cx, Duration::from_secs(4));
    click(cx, "wav-play");
    note.borrow_mut().position = Duration::from_secs(1);

    // The tab of the note is no longer the one on screen: the next beat pauses it where it is.
    *hidden.borrow_mut() = true;
    advance(cx, 500);
    assert_eq!(note.borrow().paused, 1, "a hidden note is not heard");
    assert!(!note.borrow().playing);
    assert_eq!(note.borrow().position, Duration::from_secs(1), "it stays where it stopped");

    // Coming back does not start it again: it waits for the button, and starts where it stopped.
    *hidden.borrow_mut() = false;
    advance(cx, 500);
    assert_eq!(note.borrow().played, 1, "a shown note does not start itself");
    assert!(!note.borrow().playing);
    click(cx, "wav-play");
    assert!(note.borrow().playing);
    assert!(note.borrow().sought.is_empty(), "it goes on from where it stopped, it does not start over");
}

#[gpui::test]
fn a_flac_file_in_a_note_shows_its_controls_and_reports_a_broken_replacement(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temporary vault");
    let file = dir.path().join("tone.flac");
    fs::write(&file, FLAC_IMPULSE).expect("write the FLAC file");
    let Some(path) = VaultPath::new("tone.flac") else { panic!("a plain file name") };
    let quiet: Gate = Rc::new(|_| false);

    cx.update(olivin_ui::init);
    let (embed, cx) = cx.add_window_view(|_, _| WavEmbed::reading("tone.flac".to_owned()));
    cx.simulate_resize(size(px(500.), px(400.)));
    embed.update(cx, |embed, cx| embed.open(path.clone(), dir.path().to_path_buf(), quiet.clone(), cx));
    cx.run_until_parked();
    repaint(cx);
    repaint(cx);
    bounds(cx, "wav-embed-name");
    bounds(cx, "wav-play");

    let broken = &FLAC_IMPULSE[..FLAC_IMPULSE.len() / 2];
    fs::write(&file, broken).expect("truncate the FLAC file");
    embed.update(cx, |embed, cx| embed.open(path, dir.path().to_path_buf(), quiet, cx));
    cx.run_until_parked();
    repaint(cx);
    repaint(cx);
    let trouble = embed.read_with(cx, |embed, _| embed.trouble_for_test().map(str::to_owned));
    assert!(trouble.is_some(), "the broken replacement says why it cannot be played");
    bounds(cx, "wav-embed-error");
    assert!(cx.debug_bounds(selector("wav-play")).is_none(), "the old controls are gone");
}

#[gpui::test]
fn aiff_and_au_files_in_notes_show_controls(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temporary vault");
    cx.update(olivin_ui::init);
    for (name, bytes) in
        [("tone.aiff", crate::wav_player::aiff_fixture()), ("tone.au", crate::wav_player::au_fixture())]
    {
        fs::write(dir.path().join(name), bytes).expect("write the audio file");
        let path = VaultPath::new(name).expect("a plain file name");
        let quiet: Gate = Rc::new(|_| false);
        let (embed, cx) = cx.add_window_view(|_, _| WavEmbed::reading(name.to_owned()));
        cx.simulate_resize(size(px(500.), px(400.)));
        embed.update(cx, |embed, cx| embed.open(path, dir.path().to_path_buf(), quiet, cx));
        cx.run_until_parked();
        repaint(cx);
        repaint(cx);
        assert!(embed.read_with(cx, |embed, _| embed.trouble_for_test().is_none()), "{name}");
        bounds(cx, "wav-play");
    }
}

#[gpui::test]
fn a_file_that_cannot_be_read_is_a_sentence_in_its_place(cx: &mut TestAppContext) {
    cx.update(olivin_ui::init);
    let (embed, cx) = cx.add_window_view(|_, _| WavEmbed::reading("missing.wav".to_owned()));
    cx.simulate_resize(size(px(500.), px(400.)));
    let Some(missing) = VaultPath::new("missing.wav") else { panic!("a plain file name") };
    let quiet: Gate = Rc::new(|_| false);
    embed.update(cx, |embed, cx| embed.open(missing, std::env::temp_dir(), quiet, cx));
    repaint(cx);
    repaint(cx);
    let trouble = embed.read_with(cx, |embed, _| embed.trouble_for_test().map(str::to_owned));
    assert!(
        trouble.as_deref().is_some_and(|trouble| trouble.contains("cannot be read")),
        "the file says why it is not a note: {trouble:?}"
    );
    bounds(cx, "wav-embed-error");
    assert!(cx.debug_bounds(selector("wav-play")).is_none(), "there is nothing to play");
}
