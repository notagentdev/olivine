//! The recorder: the WAV file, the bounded buffer, the writer, and the two buttons of the status
//! entry. The microphone is never opened: a mock stands in for it and the test pushes the samples.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::capture::{Capture, SampleSink};
use super::spool::{self, SpoolEnd};
use super::wav::{self, RecordFormat};
use super::{Record, Recorder, RecorderError};
use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, click, opening, path, repaint, selector, start, status, text, workspace,
};
use crate::workspace::Workspace;

/// What the mock microphone records: a second of stereo at 48 kHz.
const FORMAT: RecordFormat = RecordFormat { sample_rate: 48_000, channels: 2 };

/// What a test keeps of its mock microphone.
#[derive(Default)]
struct Signals {
    sink: Mutex<Option<SampleSink>>,
    stops: AtomicUsize,
}

/// The microphone's stand-in: the test pushes the samples it wants recorded.
struct Mock(Arc<Signals>);

impl Mock {
    fn new() -> (Self, Arc<Signals>) {
        let signals = Arc::new(Signals::default());
        (Mock(signals.clone()), signals)
    }
}

impl Capture for Mock {
    fn start(&mut self, sink: SampleSink) -> Result<RecordFormat, RecorderError> {
        *self.0.sink.lock().expect("no other thread holds the sink") = Some(sink);
        Ok(FORMAT)
    }

    fn stop(&mut self) {
        self.0.stops.fetch_add(1, Ordering::Relaxed);
    }
}

/// The sink the recorder gave the mock microphone.
fn sink_of(signals: &Arc<Signals>) -> SampleSink {
    signals.sink.lock().expect("no other thread holds the sink").clone().expect("the microphone records")
}

/// Lets a thread of the writer catch up, and the window draw again.
fn settle(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
}

/// Waits for work no test clock moves: the writer's thread and the saving.
fn wait_until(cx: &mut VisualTestContext, done: impl Fn(&mut VisualTestContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        settle(cx);
        if done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("nothing happened in twenty seconds");
}

/// The recordings the vault holds.
fn wav_files(vault: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(vault) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".wav"))
        .collect();
    names.sort();
    names
}

/// The data size the header of a WAV file tells.
fn data_size(bytes: &[u8]) -> u32 {
    bytes.get(40..44).and_then(|size| size.try_into().ok()).map(u32::from_le_bytes).unwrap_or(0)
}

/// A window on a vault with its note open and the mock microphone in place.
fn window<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<Workspace>, Arc<Signals>, &'a mut VisualTestContext) {
    let launch = Launch { open: vec!["note.md".into()], ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    let view = workspace(cx, &root);
    let (mock, signals) = Mock::new();
    cx.update(|_, app| view.update(app, |workspace, _| workspace.recorder.use_capture(Box::new(mock))));
    repaint(cx);
    (view, signals, cx)
}

#[test]
fn the_header_says_what_the_wav_file_holds() {
    let header = wav::header(FORMAT, 1_600);
    assert_eq!(header.len(), wav::HEADER);
    assert_eq!(header.get(..4), Some(b"RIFF".as_slice()));
    assert_eq!(header.get(8..16), Some(b"WAVEfmt ".as_slice()));
    let word = |at: usize| u32::from_le_bytes(header.get(at..at + 4).unwrap().try_into().unwrap());
    let half = |at: usize| u16::from_le_bytes(header.get(at..at + 2).unwrap().try_into().unwrap());
    assert_eq!(word(4), 1_636, "the size of the file less the first eight bytes");
    assert_eq!(half(20), 1, "uncompressed samples");
    assert_eq!(half(22), 2, "two channels");
    assert_eq!(word(24), 48_000);
    assert_eq!(word(28), 192_000, "four bytes a sample frame, 48 000 frames a second");
    assert_eq!(half(32), 4, "the bytes of one sample frame");
    assert_eq!(half(34), 16);
    assert_eq!(word(40), 1_600, "the bytes of samples");
    assert_eq!(FORMAT.duration(576_000), Duration::from_secs(3));
    assert_eq!(FORMAT.duration(0), Duration::ZERO);
}

#[test]
fn samples_are_clamped_into_sixteen_bits() {
    let bytes = wav::pcm16(&[0.0, 0.5, -0.5, 1.5, -1.5]);
    assert_eq!(bytes.len(), 10);
    let value = |index: usize| i16::from_le_bytes(bytes.get(index * 2..index * 2 + 2).unwrap().try_into().unwrap());
    assert_eq!(value(0), 0);
    assert_eq!(value(1), 16_384);
    assert_eq!(value(2), -16_384);
    assert_eq!(value(3), i16::MAX, "louder than a sample can be is the loudest sample");
    assert_eq!(value(4), -i16::MAX);
}

#[test]
fn a_full_buffer_drops_the_newest_samples_and_counts_them() {
    let sink = SampleSink::open();
    let more_than_fits = vec![0.25; 600_000];
    sink.push(&more_than_fits);
    assert_eq!(sink.dropped(), 120_000, "ten seconds of stereo at 48 kHz wait, and no more");
    assert_eq!(sink.drain(Duration::ZERO).len(), 480_000);
    sink.close();
    assert!(!sink.running());
    sink.push(&[0.5; 4]);
    assert!(sink.drain(Duration::ZERO).is_empty(), "nothing comes in after the end");
}

#[test]
fn the_writer_puts_the_real_sizes_in_the_header() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("take.wav");
    let sink = SampleSink::open();
    let end = spool::start(file.clone(), FORMAT, sink.clone()).unwrap();
    sink.push(&[0.25; 800]);
    std::thread::sleep(Duration::from_millis(200));
    sink.close();
    let finished: SpoolEnd = wait_for_end(&end);
    assert_eq!(finished.failure, None);
    assert_eq!(finished.bytes, 1_600);
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(bytes.len(), wav::HEADER + 1_600);
    assert_eq!(data_size(&bytes), 1_600);
    assert_eq!(bytes.get(..4), Some(b"RIFF".as_slice()));
}

fn wait_for_end(end: &async_channel::Receiver<SpoolEnd>) -> SpoolEnd {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if let Ok(finished) = end.try_recv() {
            return finished;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the writer never finished");
}

#[test]
fn closing_the_window_stops_the_microphone() {
    let (mock, signals) = Mock::new();
    let mut recorder = Recorder::default();
    recorder.use_capture(Box::new(mock));
    recorder.start(&path("note.md")).unwrap();
    assert!(recorder.running());
    assert!(recorder.elapsed().is_some(), "the status entry counts from the start");
    drop(recorder);
    assert_eq!(signals.stops.load(Ordering::Relaxed), 1, "the device is closed");
    assert!(!sink_of(&signals).running(), "and so is the writer");
}

#[gpui::test]
fn recording_writes_into_the_vault_and_links_the_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let (view, signals, cx) = window(cx, &fixture);

    cx.dispatch_action(Record);
    repaint(cx);
    assert_eq!(status(cx, &view), None, "a recording that starts says nothing");
    assert_recording_entry(cx);
    assert!(text(cx, &view).as_deref().is_some_and(str::is_empty), "the note is still empty");

    sink_of(&signals).push(&[0.25; 800]);
    std::thread::sleep(Duration::from_millis(200));
    click(cx, "recorder-stop");
    wait_until(cx, |cx| {
        !wav_files(&fixture.root).is_empty() && text(cx, &view).is_some_and(|text| text.contains(".wav"))
    });

    let saved = wav_files(&fixture.root);
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert!(saved[0].starts_with("Recording "), "named after its date: {:?}", saved[0]);
    let bytes = std::fs::read(fixture.root.join(&saved[0])).unwrap();
    assert_eq!(bytes.get(..4), Some(b"RIFF".as_slice()));
    assert!(data_size(&bytes) > 0, "the samples reached the file");
    assert_eq!(bytes.len(), wav::HEADER + data_size(&bytes) as usize);
    let linked = text(cx, &view).unwrap();
    assert!(linked.contains(&saved[0]), "the note links it: {linked:?}");
    assert_eq!(signals.stops.load(Ordering::Relaxed), 1);
    assert!(view.update(cx, |ws, cx| ws.recorder_status(cx).is_none()), "the entry goes with the recording");
}

/// The status entry of a running recording is there, with its time and its two buttons.
fn assert_recording_entry(cx: &mut VisualTestContext) {
    for key in ["recorder", "recorder-time", "recorder-stop", "recorder-discard"] {
        let bounds = cx.debug_bounds(selector(key)).unwrap_or_else(|| panic!("no {key:?} while recording"));
        assert!(bounds.size.width > gpui::px(0.), "{key:?} is drawn");
    }
}

#[gpui::test]
fn a_discarded_recording_leaves_the_vault_alone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let (view, signals, cx) = window(cx, &fixture);

    cx.dispatch_action(Record);
    repaint(cx);
    sink_of(&signals).push(&[0.25; 800]);
    std::thread::sleep(Duration::from_millis(200));
    click(cx, "recorder-discard");
    repaint(cx);

    assert_eq!(status(cx, &view).as_deref(), Some("Recording discarded"));
    assert!(wav_files(&fixture.root).is_empty(), "nothing reaches the vault");
    assert_eq!(text(cx, &view).as_deref(), Some(""), "and the note says nothing about it");
    assert!(cx.debug_bounds(selector("recorder")).is_none());
    assert_eq!(signals.stops.load(Ordering::Relaxed), 1);
}

#[gpui::test]
fn a_microphone_that_fails_stops_the_recording_and_says_so(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let (view, signals, cx) = window(cx, &fixture);

    cx.dispatch_action(Record);
    repaint(cx);
    sink_of(&signals).push(&[0.25; 800]);
    std::thread::sleep(Duration::from_millis(200));
    sink_of(&signals).fail("the device went away".to_string());
    advance(cx, 1_500);
    wait_until(cx, |cx| status(cx, &view).is_some_and(|status| status.contains("the device went away")));

    assert_eq!(status(cx, &view).as_deref(), Some("Recording stopped: the device went away"));
    assert_eq!(wav_files(&fixture.root).len(), 1, "what was recorded is kept");
    assert!(cx.debug_bounds(selector("recorder")).is_none());
}

#[gpui::test]
fn recording_needs_a_note_on_screen(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let view = workspace(cx, &root);
    let (mock, signals) = Mock::new();
    cx.update(|_, app| view.update(app, |workspace, _| workspace.recorder.use_capture(Box::new(mock))));
    repaint(cx);

    cx.dispatch_action(Record);
    repaint(cx);

    assert_eq!(status(cx, &view).as_deref(), Some("Open a note to record into it"));
    assert!(signals.sink.lock().expect("no other thread holds the sink").is_none(), "the device stays shut");
}

#[test]
fn a_size_limit_cuts_the_file_on_whole_frames() {
    let folder = tempfile::tempdir().unwrap();
    let sink = SampleSink::open();
    let end = spool::start_bounded(folder.path().join("cut.wav"), FORMAT, sink.clone(), 7).unwrap();
    sink.push(&[0.25; 800]);

    let finished = wait_for_end(&end);
    assert_eq!(finished.bytes, 4, "a frame of two channels is four bytes, and part of a frame is none");
}

#[test]
fn a_writer_that_stops_at_its_size_limit_stops_the_microphone() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("short.wav");
    let sink = SampleSink::open();
    let end = spool::start_bounded(file.clone(), FORMAT, sink.clone(), 8).unwrap();
    sink.push(&[0.25; 800]);

    let finished = wait_for_end(&end);
    assert_eq!(finished.bytes, 8, "the file stops at its limit");
    assert_eq!(finished.failure.as_deref(), Some(spool::LIMIT));
    assert!(!sink.running(), "the writer ends the capture with the file");
    assert_eq!(sink.failure().as_deref(), Some(spool::LIMIT), "and the app hears about it");
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(bytes.len(), wav::HEADER + 8);
    assert_eq!(data_size(&bytes), 8);
}

#[test]
fn a_writer_that_cannot_write_says_so_and_stops_the_microphone() {
    let folder = tempfile::tempdir().unwrap();
    let sink = SampleSink::open();
    let end = spool::start(folder.path().join("no such folder").join("take.wav"), FORMAT, sink.clone()).unwrap();

    let finished = wait_for_end(&end);
    assert_eq!(finished.bytes, 0, "nothing reached a file");
    let failure = finished.failure.unwrap_or_default();
    assert!(failure.starts_with("the recording could not be written"), "{failure:?}");
    assert!(!sink.running(), "the microphone stops rather than record into nothing");
    assert_eq!(sink.failure(), Some(failure));
}

#[gpui::test]
fn dropped_audio_is_shown_in_the_status_entry(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let (_view, signals, cx) = window(cx, &fixture);

    cx.dispatch_action(Record);
    repaint(cx);
    assert!(cx.debug_bounds(selector("recorder-dropped")).is_none(), "nothing is lost yet");

    let more_than_fits = vec![0.25; 600_000];
    sink_of(&signals).push(&more_than_fits);
    repaint(cx);

    let bounds = cx.debug_bounds(selector("recorder-dropped")).expect("the entry says audio was lost");
    assert!(bounds.size.width > gpui::px(0.));
    click(cx, "recorder-discard");
    repaint(cx);
    assert!(wav_files(&fixture.root).is_empty());
}

#[gpui::test]
fn the_controls_stay_while_another_note_tab_is_open(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", ""), ("other.md", "")]);
    let launch = Launch { open: vec!["note.md".into(), "other.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let view = workspace(cx, &root);
    let (mock, signals) = Mock::new();
    cx.update(|_, app| view.update(app, |workspace, _| workspace.recorder.use_capture(Box::new(mock))));
    repaint(cx);

    click(cx, "tab-0-label");
    repaint(cx);
    assert_eq!(active_path(cx, &view).as_deref(), Some("note.md"));
    cx.dispatch_action(Record);
    repaint(cx);

    click(cx, "tab-1-label");
    repaint(cx);
    assert_eq!(active_path(cx, &view).as_deref(), Some("other.md"));
    assert_recording_entry(cx);

    sink_of(&signals).push(&[0.25; 800]);
    std::thread::sleep(Duration::from_millis(200));
    click(cx, "recorder-stop");
    wait_until(cx, |cx| status(cx, &view).is_some_and(|said| said.contains(".wav")));

    let saved = wav_files(&fixture.root);
    assert_eq!(saved.len(), 1, "{saved:?}");
    let said = status(cx, &view).unwrap_or_default();
    assert!(said.contains(&saved[0]), "the status names the file: {said:?}");

    click(cx, "tab-0-label");
    repaint(cx);
    let linked = text(cx, &view).unwrap_or_default();
    assert!(linked.contains(&saved[0]), "the note that recorded gets the link: {linked:?}");
    click(cx, "tab-1-label");
    repaint(cx);
    assert_eq!(text(cx, &view).as_deref(), Some(""), "the note that came on screen is untouched");
}

#[gpui::test]
fn a_note_that_changed_keeps_the_link_out(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "one line")]);
    let (view, _signals, cx) = window(cx, &fixture);
    std::fs::write(fixture.root.join("take.wav"), b"RIFF").unwrap();

    // The stop binds the link to the caret and the text of that moment.
    let insertion = cx.update(|_, app| view.update(app, |workspace, cx| workspace.insertion_for(&path("note.md"), cx)));
    assert!(insertion.is_some(), "the note is open");
    // The user types on while the file is on its way into the vault.
    let editor = cx
        .update(|_, app| view.update(app, |workspace, _| workspace.note_editor(&path("note.md"))))
        .expect("the note is open");
    cx.update(|_, app| editor.update(app, |editor, cx| editor.set_text("typed instead".to_string(), cx)));
    cx.update(|_, app| {
        view.update(app, |workspace, cx| {
            workspace.recorded(Ok((path("take.wav"), Duration::from_secs(1))), insertion, None, cx)
        })
    });
    repaint(cx);

    assert_eq!(text(cx, &view).as_deref(), Some("typed instead"), "the note keeps what the user typed");
    let said = status(cx, &view).unwrap_or_default();
    assert!(said.contains("take.wav"), "the file is reported: {said:?}");
    assert!(said.contains("the note changed"), "and why it has no link: {said:?}");
}

#[test]
fn failed_import_keeps_the_recording_and_reports_its_path() {
    let vault = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Recording.wav");
    let mut bytes = wav::header(FORMAT, 4);
    bytes.extend([1, 2, 3, 4]);
    std::fs::write(&file, &bytes).unwrap();
    std::fs::write(vault.path().join("blocked"), "existing data").unwrap();
    let error = super::save_recording(
        folder,
        file.clone(),
        Some(SpoolEnd { bytes: 4, failure: None }),
        FORMAT,
        vault.path(),
        &path("note.md"),
        &olivin_vault::AttachmentPlace::Subfolder("blocked".into()),
    )
    .unwrap_err();
    assert!(error.ends_with(&file.display().to_string()), "{error}");
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(std::fs::read_to_string(vault.path().join("blocked")).unwrap(), "existing data");
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}
