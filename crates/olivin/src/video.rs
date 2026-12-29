//! A small video player for Motion JPEG AVI files.
//!
//! The view owns the demuxed movie and the decoded frame. Demuxing and JPEG
//! decoding happen on the background executor, so the interface thread only
//! draws. At most one frame is decoded at a time: when the wanted frame
//! changes while a decode is running, the newest request replaces the old one
//! and a result that arrives late is discarded.

pub(crate) mod avi;
mod frame;
mod pcm;
pub(crate) mod read;
mod sound;
mod timeline;
mod transcode;

use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, Bounds, Context, MouseButton, MouseDownEvent, ObjectFit, Pixels, Point, Render, RenderImage,
    StatefulInteractiveElement, StyledImage, Window, div, img, prelude::*, px,
};
use olivin_ui::{FONT_UI_SMALL, RADIUS_M, Theme, theme};

use avi::Movie;
use timeline::Timeline;

use crate::named;

/// How often the player asks for the next frame.
const TICK: Duration = Duration::from_millis(33);

/// The state of a movie that could be opened.
struct Ready {
    movie: Arc<Movie>,
    timeline: Timeline,
    sound: Option<sound::Sound>,
    /// The picture that is on screen.
    image: Option<Arc<RenderImage>>,
    /// The frame that is on screen.
    current: usize,
    /// The frame the player wants on screen.
    wanted: usize,
    /// The frame being decoded, with the generation that asked for it.
    decoding: Option<(usize, u64)>,
    /// The generation of the most recent decode request.
    generation: u64,
    /// How long the movie has been playing.
    elapsed: Duration,
    /// Last monotonic clock sample used for silent playback.
    clock: Option<Instant>,
    /// Whether the movie reached its last frame.
    ended: bool,
    /// Whether the audio has finished before the movie.
    audio_exhausted: bool,
    /// The bounds of the seek track, filled in when it is drawn.
    track: Rc<RefCell<Option<Bounds<Pixels>>>>,
}

/// What happens to the result of a frame decode.
#[derive(Debug)]
enum Outcome {
    /// The frame is on screen.
    Shown(Option<Arc<RenderImage>>),
    /// The result is stale: the player moved on while the frame was decoded.
    Stale,
    /// The frame cannot be decoded.
    Failed(String),
}

impl Ready {
    /// The number of frames in the movie.
    fn frame_count(&self) -> usize {
        self.movie.frame_count()
    }

    /// Take the result of a decode, if it is the one the decoder slot waits for.
    ///
    /// The slot is free again as soon as the result arrives, even when the
    /// result is stale: a newer frame must still be able to be decoded.
    fn take_result(
        &mut self,
        wanted: usize,
        generation: u64,
        result: Result<Arc<RenderImage>, String>,
    ) -> Option<Outcome> {
        let (frame, request) = self.decoding?;
        if request != generation {
            // A newer decode owns the slot: its result is the one that counts.
            return None;
        }
        self.decoding = None;
        if request != self.generation || frame != wanted || self.wanted != wanted {
            return Some(Outcome::Stale);
        }
        match result {
            Ok(image) => {
                self.current = wanted;
                let previous = self.image.replace(image);
                Some(Outcome::Shown(previous))
            }
            Err(error) => Some(Outcome::Failed(format!("the video frame cannot be decoded: {error}"))),
        }
    }

    /// Stop at the displayed frame and invalidate any pending playback decode.
    fn pause(&mut self) {
        self.timeline.pause();
        if let Some(sound) = &self.sound {
            sound.pause();
        }
        // A pending seek may point at a frame that was never shown. Otherwise
        // keep the elapsed fraction of this frame so resume does not drift.
        if self.current != self.wanted {
            self.timeline.seek(self.current);
            self.elapsed = Duration::from_nanos(u64::try_from(self.frame_nanos(self.current)).unwrap_or(u64::MAX));
        }
        self.wanted = self.current;
        self.generation = self.generation.wrapping_add(1);
    }

    /// The length of the whole movie in nanoseconds.
    fn total_nanos(&self) -> u128 {
        let interval = self.movie.frame_interval();
        let frames = u128::try_from(self.frame_count()).unwrap_or(u128::MAX);
        u128::from(interval.numerator).saturating_mul(frames).saturating_mul(1_000_000_000)
            / u128::from(interval.denominator).max(1)
    }

    /// The time at which a frame starts, in nanoseconds.
    fn frame_nanos(&self, frame: usize) -> u128 {
        let interval = self.movie.frame_interval();
        let frame = u128::try_from(frame).unwrap_or(u128::MAX);
        frame.saturating_mul(u128::from(interval.numerator)).saturating_mul(1_000_000_000)
            / u128::from(interval.denominator).max(1)
    }
}

/// The states of the player.
enum Status {
    /// The file is being read and its first frame is being decoded.
    Loading,
    /// The movie is ready to play.
    Ready(Box<Ready>),
    /// The file cannot be played.
    Failed(String),
}

impl Status {
    /// The number of frames in the movie, if it is ready.
    fn frame_count(&self) -> usize {
        match self {
            Status::Ready(ready) => ready.frame_count(),
            Status::Loading | Status::Failed(_) => 0,
        }
    }

    /// The bounds holder of the seek track, if the movie is ready.
    fn track(&self) -> Rc<RefCell<Option<Bounds<Pixels>>>> {
        match self {
            Status::Ready(ready) => ready.track.clone(),
            Status::Loading | Status::Failed(_) => Rc::new(RefCell::new(None)),
        }
    }
}

/// A view that plays a Motion JPEG AVI file.
pub(crate) struct VideoView {
    /// The name of the file, shown above the picture.
    name: String,
    /// The state of the player.
    status: Status,
    /// Whether the host can see this view.
    visible: bool,
    /// A note host can check visibility while playback is active.
    hidden_gate: Option<Rc<dyn Fn(&gpui::App) -> bool>>,
    /// At most one timer loop may be pending.
    timer_running: bool,
}

impl VideoView {
    /// Make a player for the bytes of an AVI file.
    pub(crate) fn new(name: String, bytes: Vec<u8>, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| this.drop_image(cx)).detach();
        let view = Self { name, status: Status::Loading, visible: true, hidden_gate: None, timer_running: false };
        view.start(bytes, cx);
        view
    }

    /// Release the current frame from every window's sprite atlas.
    fn drop_image(&mut self, cx: &mut gpui::App) {
        if let Status::Ready(ready) = &mut self.status
            && let Some(image) = ready.image.take()
        {
            cx.drop_image(image, None);
        }
    }

    /// Read the file and decode its first frame away from the interface thread.
    fn start(&self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            let (movie, pcm) = avi::decode_with_audio(bytes).map_err(|error| error.to_string())?;
            let audio = pcm.as_ref().map(sound::decode_pcm).transpose()?;
            let image = frame::decode(&movie, 0).map_err(|error| error.to_string())?;
            Ok::<_, String>((Arc::new(movie), image, audio))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok((movie, image, audio)) => {
                    let timeline = match Timeline::from_movie(&movie) {
                        Ok(timeline) => timeline,
                        Err(error) => {
                            this.status = Status::Failed(format!("the video cannot be played: {error:?}"));
                            cx.notify();
                            return;
                        }
                    };
                    this.status = Status::Ready(Box::new(Ready {
                        movie,
                        timeline,
                        sound: audio.map(sound::Sound::new),
                        image: Some(image),
                        current: 0,
                        wanted: 0,
                        decoding: None,
                        generation: 0,
                        elapsed: Duration::ZERO,
                        clock: None,
                        ended: false,
                        audio_exhausted: false,
                        track: Rc::new(RefCell::new(None)),
                    }));
                    cx.notify();
                }
                Err(error) => {
                    this.status = Status::Failed(error);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Start one timer loop, only when playback is active.
    fn start_timer(&mut self, cx: &mut Context<Self>) {
        if self.timer_running {
            return;
        }
        self.timer_running = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let active = this.update(cx, |this, cx| {
                    if this.hidden_gate.as_ref().is_some_and(|gate| gate(cx)) {
                        this.set_visible(false, cx);
                    }
                    this.tick(cx);
                    let active = this.visible && matches!(&this.status, Status::Ready(ready) if ready.timeline.is_playing() && !ready.ended);
                    if !active {
                        this.timer_running = false;
                    }
                    active
                }).unwrap_or(false);
                if !active { break; }
            }
        }).detach();
    }

    /// Check a note host's visibility during playback without an idle polling loop.
    pub(crate) fn set_hidden_gate(&mut self, gate: Rc<dyn Fn(&gpui::App) -> bool>) {
        self.hidden_gate = Some(gate);
    }

    /// Move the clock on and ask for the frame that is now due.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let Status::Ready(ready) = &mut self.status else { return };
        if !self.visible || ready.ended || !ready.timeline.is_playing() {
            return;
        }
        let now = cx.background_executor().now();
        let delta = ready.clock.replace(now).map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        if let Some(sound) = &ready.sound {
            if !ready.audio_exhausted && sound.is_playing() {
                ready.elapsed = sound.position();
            } else {
                ready.elapsed = ready.elapsed.saturating_add(delta);
                if !ready.audio_exhausted {
                    ready.elapsed = ready.elapsed.max(sound.position());
                    ready.audio_exhausted = true;
                }
            }
        } else {
            ready.elapsed = ready.elapsed.saturating_add(delta);
            ready.timeline.advance(delta);
        }
        if ready.elapsed.as_nanos() >= ready.total_nanos() {
            ready.ended = true;
            cx.notify();
            ready.timeline.pause();
            if let Some(sound) = &ready.sound {
                sound.pause();
            }
            ready.wanted = ready.frame_count().saturating_sub(1);
        } else if ready.sound.is_some() {
            ready.wanted = ready.timeline.frame_at(ready.elapsed.as_nanos()).min(ready.frame_count().saturating_sub(1));
        } else {
            ready.wanted = ready.timeline.position();
        }
        self.request_frame(cx);
    }

    /// Ask for the wanted frame, if it is not on screen and nothing is decoding.
    fn request_frame(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let Status::Ready(ready) = &mut self.status else { return };
        if ready.current == ready.wanted || ready.decoding.is_some() {
            return;
        }
        let wanted = ready.wanted;
        let movie = ready.movie.clone();
        ready.generation = ready.generation.wrapping_add(1);
        let generation = ready.generation;
        ready.decoding = Some((wanted, generation));

        let task = cx
            .background_executor()
            .spawn(async move { frame::decode(&movie, wanted).map_err(|error| error.to_string()) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let outcome = {
                    let Status::Ready(ready) = &mut this.status else { return };
                    ready.take_result(wanted, generation, result)
                };
                match outcome {
                    Some(Outcome::Stale) => {
                        // Ask for the frame the player wants now that the slot is free.
                        this.request_frame(cx);
                    }
                    Some(Outcome::Failed(message)) => {
                        this.drop_image(cx);
                        this.status = Status::Failed(message);
                    }
                    Some(Outcome::Shown(previous)) => {
                        if let Some(image) = previous {
                            cx.drop_image(image, None);
                        }
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Play, or pause when the movie is playing.
    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if matches!(&self.status, Status::Ready(ready) if ready.timeline.is_playing()) {
            self.tick(cx);
            if matches!(&self.status, Status::Ready(ready) if ready.ended) {
                return;
            }
        }
        let Status::Ready(ready) = &mut self.status else { return };
        if ready.timeline.is_playing() {
            ready.pause();
            ready.clock = None;
        } else {
            ready.clock = Some(cx.background_executor().now());
            if ready.ended {
                ready.ended = false;
                ready.elapsed = Duration::ZERO;
                ready.timeline.restart();
                ready.wanted = 0;
                ready.generation = ready.generation.wrapping_add(1);
            }
            if let Some(sound) = &ready.sound {
                ready.audio_exhausted = ready.elapsed >= sound.duration();
                if !ready.audio_exhausted
                    && let Err(error) = sound.play_at(ready.elapsed, self.visible)
                {
                    self.drop_image(cx);
                    self.status = Status::Failed(format!("the audio cannot be played: {error}"));
                    cx.notify();
                    return;
                }
            }
            ready.timeline.play();
            self.start_timer(cx);
        }
        self.request_frame(cx);
        cx.notify();
    }

    /// Return to the first frame and stop.
    fn replay(&mut self, cx: &mut Context<Self>) {
        let Status::Ready(ready) = &mut self.status else { return };
        ready.ended = false;
        ready.elapsed = Duration::ZERO;
        ready.clock = None;
        ready.timeline.restart();
        ready.audio_exhausted = false;
        ready.generation = ready.generation.wrapping_add(1);
        if let Some(sound) = &ready.sound {
            sound.pause();
            sound.seek(Duration::ZERO);
        }
        ready.wanted = 0;
        self.request_frame(cx);
        cx.notify();
    }

    /// Move to the frame under the pointer.
    fn seek(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Status::Ready(ready) = &mut self.status else { return };
        let count = ready.frame_count();
        if count == 0 {
            return;
        }
        let Some(bounds) = *ready.track.borrow() else { return };
        let width = f64::from(f32::from(bounds.size.width));
        if width <= 0.0 {
            return;
        }
        let offset = f64::from(f32::from(position.x)) - f64::from(f32::from(bounds.origin.x));
        let fraction = (offset / width).clamp(0.0, 1.0);
        let frame = (fraction * (count.saturating_sub(1)) as f64).round() as usize;
        let frame = frame.min(count.saturating_sub(1));
        ready.ended = false;
        ready.elapsed = Duration::from_nanos(u64::try_from(ready.frame_nanos(frame)).unwrap_or(u64::MAX));
        ready.clock = ready.timeline.is_playing().then(|| cx.background_executor().now());
        ready.timeline.seek(frame);
        ready.generation = ready.generation.wrapping_add(1);
        if let Some(sound) = &ready.sound {
            sound.seek(ready.elapsed);
            ready.audio_exhausted = ready.elapsed >= sound.duration();
            if ready.audio_exhausted {
                sound.pause();
            } else if ready.timeline.is_playing()
                && let Err(error) = sound.play_at(ready.elapsed, self.visible)
            {
                self.drop_image(cx);
                self.status = Status::Failed(format!("the audio cannot be played: {error}"));
                cx.notify();
                return;
            }
        }
        ready.wanted = frame;
        self.request_frame(cx);
        cx.notify();
    }

    /// Tell the player whether its host is on screen.
    ///
    /// A hidden player stops advancing; showing it again does not restart playback.
    pub(crate) fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        if !visible {
            self.tick(cx);
        }
        self.visible = visible;
        if let Status::Ready(ready) = &mut self.status {
            if !visible {
                // A paused seek can still have a decode in flight.
                ready.pause();
                ready.clock = None;
            }
        }
        cx.notify();
    }

    /// Whether the movie is playing now.
    pub(crate) fn is_playing(&self) -> bool {
        match &self.status {
            Status::Ready(ready) => ready.timeline.is_playing(),
            Status::Loading | Status::Failed(_) => false,
        }
    }

    /// The frame that is on screen.
    pub(crate) fn current_frame(&self) -> Option<usize> {
        match &self.status {
            Status::Ready(ready) => Some(ready.current),
            Status::Loading | Status::Failed(_) => None,
        }
    }

    /// Whether the movie has reached its last frame.
    pub(crate) fn has_ended(&self) -> bool {
        match &self.status {
            Status::Ready(ready) => ready.ended,
            Status::Loading | Status::Failed(_) => false,
        }
    }
}

impl Render for VideoView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let content: AnyElement = match &self.status {
            Status::Loading => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.text_muted)
                .child("Loading the video…")
                .into_any_element(),
            Status::Failed(error) => div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(named(div().text_color(theme.error).child(error.clone()), "video-error").into_any_element())
                .child(
                    named(div().text_color(theme.text_muted).child(self.name.clone()), "video-error-name")
                        .into_any_element(),
                )
                .into_any_element(),
            Status::Ready(ready) => match &ready.image {
                Some(image) => img(image.clone()).object_fit(ObjectFit::Contain).into_any_element(),
                None => div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.text_muted)
                    .child("Decoding the frame…")
                    .into_any_element(),
            },
        };

        let controls: AnyElement = match &self.status {
            Status::Ready(_) => self.controls(&theme, cx),
            Status::Loading | Status::Failed(_) => div().into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .p(px(12.))
            .child(
                named(div().text_size(FONT_UI_SMALL).text_color(theme.text).child(self.name.clone()), "video-name")
                    .into_any_element(),
            )
            .child(div().flex_1().child(content))
            .child(controls)
            .into_any_element()
    }
}

impl VideoView {
    /// The buttons and the seek track under the picture.
    fn controls(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let playing = self.is_playing();
        let count = self.status.frame_count();
        let position = self.current_frame().unwrap_or(0);
        let fraction = if count > 1 { position as f32 / (count.saturating_sub(1)) as f32 } else { 0.0 };
        let track = self.status.track();

        let toggle: AnyElement = if playing {
            named(
                div()
                    .cursor_pointer()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(RADIUS_M)
                    .bg(theme.control)
                    .text_color(theme.text)
                    .child("Pause"),
                "video-pause",
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)))
            .into_any_element()
        } else {
            named(
                div()
                    .cursor_pointer()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(RADIUS_M)
                    .bg(theme.control)
                    .text_color(theme.text)
                    .child("Play"),
                "video-play",
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)))
            .into_any_element()
        };

        let replay: AnyElement = if self.has_ended() {
            named(
                div()
                    .cursor_pointer()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(RADIUS_M)
                    .bg(theme.control)
                    .text_color(theme.text)
                    .child("Replay"),
                "video-replay",
            )
            .on_click(cx.listener(|this, _, _, cx| this.replay(cx)))
            .into_any_element()
        } else {
            div().into_any_element()
        };

        let track = track;
        let seek = named(
            div().relative().h(px(6.)).flex_1().rounded_full().bg(theme.control).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.seek(event.position, cx)),
            ),
            "video-track",
        )
        .child(
            div()
                .absolute()
                .left_0()
                .w(gpui::relative(fraction.clamp(0.0, 1.0)))
                .top_0()
                .h(px(6.))
                .rounded_full()
                .bg(theme.accent),
        );

        div()
            .flex()
            .items_center()
            .gap_2()
            .child(toggle)
            .child(replay)
            .child(
                div()
                    .flex_1()
                    .on_children_prepainted(move |bounds, _, _| *track.borrow_mut() = bounds.first().copied())
                    .child(seek),
            )
            .child(
                named(
                    div().flex_shrink_0().text_size(FONT_UI_SMALL).text_color(theme.text_muted).child(format!(
                        "{} / {}",
                        position + 1,
                        count
                    )),
                    "video-position",
                )
                .into_any_element(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "video/view_tests.rs"]
mod view_tests;
