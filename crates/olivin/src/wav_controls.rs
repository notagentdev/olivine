//! The controls of an audio file in its tab: a button that plays the note and pauses it again, the time it has
//! played of its length, and a track that a press seeks on. Contract: `docs/contracts.md`.
//!
//! The note is a [`Sound`], so the view never touches an audio device itself and a test hands it a pretend
//! one. Nothing plays until the button is pressed. A note that its view no longer shows pauses, and goes on
//! where it stopped when the view comes back.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, Div, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels,
    Render, Styled, Window, div, prelude::*, px,
};
use olivin_ui::{FONT_UI_SMALL, RADIUS_S, Theme, theme};

use crate::named;
use crate::wav_player::{Decoded, Player};

/// How often the time of a playing note is brought up to date.
const TICK: Duration = Duration::from_millis(250);
/// How wide the track is.
const TRACK_WIDTH: f32 = 340.0;
/// How thick the track is.
const TRACK_HEIGHT: f32 = 4.0;
/// The diameter of the thumb that sits on the track.
const THUMB: f32 = 12.0;
/// How tall the row of the track is, so the thin track has room for the pointer.
const ROW_HEIGHT: f32 = 20.0;

/// Whether the view of a note is hidden: asked on every beat while the note plays, and a hidden note pauses.
pub(crate) type Gate = Rc<dyn Fn(&App) -> bool>;

/// A note that can be played: the player of an audio file, or a stand-in in a test.
pub(crate) trait Sound {
    /// How long the note is.
    fn duration(&self) -> Duration;
    /// How much of it has played since the start.
    fn position(&self) -> Duration;
    fn playing(&self) -> bool;
    /// Whether the note played to its end and stands at the start of another play.
    fn finished(&self) -> bool;
    /// What the device said, when it gave up.
    fn failure(&self) -> Option<String>;
    fn play(&self) -> Result<(), String>;
    fn pause(&self);
    fn seek(&self, to: Duration);
    fn stop(&mut self);
}

impl Sound for Player {
    fn duration(&self) -> Duration {
        Player::duration(self)
    }

    fn position(&self) -> Duration {
        Player::position(self)
    }

    fn playing(&self) -> bool {
        Player::is_playing(self)
    }

    fn finished(&self) -> bool {
        Player::has_finished(self)
    }

    fn failure(&self) -> Option<String> {
        Player::failure(self)
    }

    fn play(&self) -> Result<(), String> {
        Player::play(self).map_err(|error| error.to_string())
    }

    fn pause(&self) {
        Player::pause(self);
    }

    fn seek(&self, to: Duration) {
        Player::seek(self, to);
    }

    fn stop(&mut self) {
        Player::stop(self);
    }
}

/// The controls of one audio file: the note, what a press did with it, and where its track was last drawn.
pub(crate) struct WavControls {
    /// The note, or what the file could not be turned into.
    sound: Result<Box<dyn Sound>, String>,
    /// What the device said when a press could not be obeyed.
    refusal: Option<String>,
    /// Where the track was last drawn, in window coordinates.
    track: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// Whether a timer is bringing the time up to date.
    ticking: bool,
    /// Where the note is shown, when that can go away under it.
    gate: Option<Gate>,
}

impl WavControls {
    pub(crate) fn new(audio: Result<Decoded, String>) -> Self {
        Self::with_sound(audio.map(|decoded| Box::new(Player::from_decoded(decoded)) as Box<dyn Sound>))
    }

    #[cfg(test)]
    pub(crate) fn open(bytes: &[u8], opener: impl FnOnce(&[u8]) -> Result<Box<dyn Sound>, String>) -> Self {
        Self::with_sound(opener(bytes))
    }

    #[cfg(test)]
    pub(crate) fn replace_sound_for_test(&mut self, sound: Box<dyn Sound>) {
        self.sound = Ok(sound);
    }

    fn with_sound(sound: Result<Box<dyn Sound>, String>) -> Self {
        Self { sound, refusal: None, track: Rc::new(RefCell::new(None)), ticking: false, gate: None }
    }

    /// Says where the note is shown, so it pauses while that is hidden.
    pub(crate) fn pause_when(&mut self, gate: Gate) {
        self.gate = Some(gate);
    }

    /// The note, unless the file could not be read as one.
    fn sound(&self) -> Option<&dyn Sound> {
        self.sound.as_ref().ok().map(Box::as_ref)
    }

    fn duration(&self) -> Duration {
        self.sound().map_or(Duration::ZERO, |sound| sound.duration())
    }

    fn position(&self) -> Duration {
        self.sound().map_or(Duration::ZERO, |sound| sound.position())
    }

    fn playing(&self) -> bool {
        self.sound().is_some_and(|sound| sound.playing())
    }

    fn finished(&self) -> bool {
        self.sound().is_some_and(|sound| sound.finished())
    }

    /// What the button says.
    fn label(&self) -> &'static str {
        if self.playing() {
            "Pause"
        } else if self.finished() {
            "Replay"
        } else {
            "Play"
        }
    }

    /// The time played of the length of the note: "0:03 / 0:12".
    fn clock(&self) -> String {
        format!("{} / {}", clock(self.position()), clock(self.duration()))
    }

    /// What went wrong, when something did: the file, or a press the device refused.
    fn trouble(&self) -> Option<String> {
        match &self.sound {
            Err(error) => Some(error.clone()),
            Ok(sound) => self.refusal.clone().or_else(|| sound.failure()),
        }
    }

    /// How far along the track the note has played, from 0 to 1.
    fn fraction(&self) -> f32 {
        let (position, duration) = (self.position().as_secs_f32(), self.duration().as_secs_f32());
        if duration > 0.0 { (position / duration).clamp(0.0, 1.0) } else { 0.0 }
    }

    /// Presses the button: the note starts, or pauses where it is. A finished note plays again from its start.
    pub(crate) fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.gate.as_ref().is_some_and(|gate| gate(cx)) {
            self.pause(cx);
            return;
        }
        self.refusal = None;
        let outcome = match self.sound() {
            None => return,
            Some(sound) if sound.playing() => {
                sound.pause();
                Ok(())
            }
            Some(sound) => {
                if sound.finished() {
                    sound.seek(Duration::ZERO);
                }
                sound.play()
            }
        };
        match outcome {
            Ok(()) => {
                if self.playing() {
                    self.begin(cx);
                } else {
                    self.ticking = false;
                }
            }
            Err(error) => {
                self.refusal = Some(error);
                self.ticking = false;
            }
        }
        cx.notify();
    }

    /// A press on the track: the note goes to that share of its length.
    fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let track = self.track.borrow();
        let Some(track) = *track else { return };
        let along = share(f32::from(track.origin.x), f32::from(track.size.width), f32::from(event.position.x));
        let to = self.duration().mul_f32(along);
        if let Some(sound) = self.sound() {
            sound.seek(to);
            self.refusal = None;
            cx.notify();
        }
    }

    /// Pauses the note where it is: its view is not shown, so it must not be heard.
    pub(crate) fn pause(&mut self, cx: &mut Context<Self>) {
        if self.playing() {
            if let Some(sound) = self.sound() {
                sound.pause();
            }
        }
        self.ticking = false;
        cx.notify();
    }

    /// Silences the note: the tab is closing, or shows another file.
    pub(crate) fn stop(&mut self, cx: &mut Context<Self>) {
        self.silence();
        cx.notify();
    }

    /// Silences the note without a frame: the view is going away.
    fn silence(&mut self) {
        if let Ok(sound) = &mut self.sound {
            sound.stop();
        }
        self.ticking = false;
    }

    /// Brings the time up to date while the note plays.
    fn begin(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if !this.update(cx, |controls, cx| controls.tick(cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// One beat of the time: it moves on while the note plays, and the beats end when it does not.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        // A note whose view went away stops being heard, and its beats end with it.
        if self.gate.as_ref().is_some_and(|gate| gate(cx)) {
            self.pause(cx);
            return false;
        }
        if self.playing() {
            cx.notify();
            true
        } else {
            self.ticking = false;
            cx.notify();
            false
        }
    }

    /// The row with the button, the time and the track.
    fn row(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let along = self.fraction();
        let button = named(div(), "wav-play")
            .px(px(12.))
            .py(px(4.))
            .rounded(RADIUS_S)
            .cursor_pointer()
            .whitespace_nowrap()
            .text_size(FONT_UI_SMALL)
            .text_color(theme.text)
            .hover(move |style| style.bg(theme.control_hover))
            .child(self.label())
            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)));
        let time = named(div(), "wav-time").text_size(FONT_UI_SMALL).text_color(theme.text_muted).child(self.clock());
        let track = self.track.clone();
        let drawn = named(div(), "wav-track")
            .relative()
            .w(px(TRACK_WIDTH))
            .h(px(ROW_HEIGHT))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| this.press(event, cx)))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px((ROW_HEIGHT - TRACK_HEIGHT) / 2.0))
                    .w(px(TRACK_WIDTH))
                    .h(px(TRACK_HEIGHT))
                    .rounded_full()
                    .bg(theme.control),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px((ROW_HEIGHT - TRACK_HEIGHT) / 2.0))
                    .w(px(TRACK_WIDTH * along))
                    .h(px(TRACK_HEIGHT))
                    .rounded_full()
                    .bg(theme.accent),
            )
            .child(
                div()
                    .absolute()
                    .left(px(TRACK_WIDTH * along - THUMB / 2.0))
                    .top(px((ROW_HEIGHT - THUMB) / 2.0))
                    .size(px(THUMB))
                    .rounded_full()
                    .bg(theme.accent),
            );
        // The track is the last child, so its bounds are the ones a press is measured against.
        let wrapper = div().on_children_prepainted(move |bounds, _, _| {
            *track.borrow_mut() = bounds.last().copied();
        });
        div().flex().flex_col().items_center().gap(px(6.)).child(button).child(time).child(wrapper.child(drawn))
    }
}

impl Drop for WavControls {
    fn drop(&mut self) {
        self.silence();
    }
}

impl Render for WavControls {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let trouble = self.trouble();
        let row = if self.sound().is_some() { Some(self.row(&theme, cx)) } else { None };
        named(div(), "wav-controls")
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .children(trouble.map(|message| {
                named(div(), "wav-error")
                    .max_w(px(TRACK_WIDTH))
                    .text_size(FONT_UI_SMALL)
                    .text_color(theme.error)
                    .child(message)
            }))
            .children(row)
    }
}

/// A time as "0:03": minutes, and seconds under a minute with a leading zero.
fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Where a pointer at `x` is along a track that starts at `left` and is `width` wide, from 0 to 1.
fn share(left: f32, width: f32, x: f32) -> f32 {
    if width <= 0.0 { 0.0 } else { ((x - left) / width).clamp(0.0, 1.0) }
}

#[cfg(test)]
impl WavControls {
    /// Whether a timer brings the time up to date.
    pub(crate) fn ticking(&self) -> bool {
        self.ticking
    }

    pub(crate) fn label_for_test(&self) -> &'static str {
        self.label()
    }

    pub(crate) fn clock_for_test(&self) -> String {
        self.clock()
    }

    pub(crate) fn trouble_for_test(&self) -> Option<String> {
        self.trouble()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_in_minutes_and_seconds() {
        assert_eq!(clock(Duration::ZERO), "0:00");
        assert_eq!(clock(Duration::from_millis(3_500)), "0:03");
        assert_eq!(clock(Duration::from_secs(12)), "0:12");
        assert_eq!(clock(Duration::from_secs(61)), "1:01");
        assert_eq!(clock(Duration::from_secs(600)), "10:00");
    }

    #[test]
    fn a_pointer_before_or_after_the_track_is_at_its_end() {
        assert_eq!(share(100.0, 200.0, 50.0), 0.0, "before the track is its start");
        assert_eq!(share(100.0, 200.0, 150.0), 0.25, "a quarter along is a quarter");
        assert_eq!(share(100.0, 200.0, 300.0), 1.0, "the right end is its end");
        assert_eq!(share(100.0, 200.0, 900.0), 1.0, "after it stays at the end");
        assert_eq!(share(100.0, 0.0, 150.0), 0.0, "a track with no width has no place");
    }
}
