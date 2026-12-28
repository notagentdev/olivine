//! Pure playback timing for an AVI movie.
//!
//! The caller owns the timer: call [`Timeline::advance`] with the elapsed time
//! since the previous poll. The timeline derives the frame from its complete
//! accumulated duration, so repeated polls do not accumulate rounding error.
use super::avi::{FrameInterval, Movie};
use std::time::Duration;

const NANOS_PER_SECOND: u128 = 1_000_000_000;

/// Why a movie cannot be put on a timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Error {
    /// The movie has no frames.
    NoFrames,
    /// The movie has a zero or invalid frame interval.
    InvalidInterval,
}

/// The current playback position of a movie.
#[derive(Debug, Clone)]
pub(super) struct Timeline {
    frame_count: usize,
    interval: FrameInterval,
    position: usize,
    elapsed_nanos: u128,
    playing: bool,
}

impl Timeline {
    /// Make a timeline from a movie's frame count and rational frame interval.
    pub(super) fn new(frame_count: usize, interval: FrameInterval) -> Result<Self, Error> {
        if frame_count == 0 {
            return Err(Error::NoFrames);
        }
        if interval.numerator == 0 || interval.denominator == 0 {
            return Err(Error::InvalidInterval);
        }
        Ok(Self { frame_count, interval, position: 0, elapsed_nanos: 0, playing: false })
    }

    /// Make a timeline from the demuxed movie.
    pub(super) fn from_movie(movie: &Movie) -> Result<Self, Error> {
        Self::new(movie.frame_count(), movie.frame_interval())
    }

    /// The frame that should be shown now.
    pub(super) fn position(&self) -> usize {
        self.position
    }

    /// Whether time currently advances the timeline.
    pub(super) fn is_playing(&self) -> bool {
        self.playing
    }

    /// Start or resume playback.
    pub(super) fn play(&mut self) {
        self.playing = true;
    }

    /// Pause playback without changing the current frame.
    pub(super) fn pause(&mut self) {
        self.playing = false;
    }

    /// Seek to a frame, clamped to the movie's final frame.
    pub(super) fn seek(&mut self, frame: usize) {
        self.position = frame.min(self.frame_count.saturating_sub(1));
        self.elapsed_nanos = self.time_for_frame(self.position);
    }

    /// Return to the first frame and stop playing.
    pub(super) fn restart(&mut self) {
        self.position = 0;
        self.elapsed_nanos = 0;
        self.playing = false;
    }

    /// Advance playback by the time since the previous poll.
    ///
    /// Passing the same total elapsed time twice is harmless while paused.
    /// Once the final frame's interval has elapsed, playback restarts at the
    /// first frame so that a looping player needs no extra thread.
    pub(super) fn advance(&mut self, elapsed: Duration) {
        if !self.playing {
            return;
        }
        self.elapsed_nanos = self.elapsed_nanos.checked_add(elapsed.as_nanos()).unwrap_or(u128::MAX);
        let frame = self.frame_at(self.elapsed_nanos);
        if frame >= self.frame_count {
            self.position = 0;
            self.elapsed_nanos = 0;
        } else {
            self.position = frame;
        }
    }

    /// The frame at a rational time, using checked integer arithmetic.
    pub(super) fn frame_at(&self, elapsed_nanos: u128) -> usize {
        let numerator = u128::from(self.interval.numerator).saturating_mul(NANOS_PER_SECOND);
        let denominator = u128::from(self.interval.denominator);
        let scaled = elapsed_nanos.saturating_mul(denominator);
        let frame = scaled / numerator.max(1);
        usize::try_from(frame).unwrap_or(usize::MAX)
    }

    /// The time at the start of a frame, rounded down to a nanosecond.
    fn time_for_frame(&self, frame: usize) -> u128 {
        let frame = u128::try_from(frame).unwrap_or(u128::MAX);
        let numerator = frame.saturating_mul(u128::from(self.interval.numerator)).saturating_mul(NANOS_PER_SECOND);
        numerator / u128::from(self.interval.denominator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timeline() -> Timeline {
        Timeline::new(10, FrameInterval { numerator: 1, denominator: 30 }).expect("the timeline is valid")
    }

    #[test]
    fn advances_at_a_non_integer_rate_without_drift() {
        let mut timeline = timeline();
        timeline.play();
        timeline.advance(Duration::from_millis(33));
        assert_eq!(timeline.position(), 0);
        timeline.advance(Duration::from_millis(1));
        assert_eq!(timeline.position(), 1);
        timeline.advance(Duration::from_micros(1));
        assert_eq!(timeline.position(), 1);
    }

    #[test]
    fn pauses_and_resumes_without_moving_the_frame() {
        let mut timeline = timeline();
        timeline.play();
        timeline.advance(Duration::from_millis(100));
        let frame = timeline.position();
        timeline.pause();
        timeline.advance(Duration::from_secs(10));
        assert_eq!(timeline.position(), frame);
        timeline.play();
        timeline.advance(Duration::from_millis(1));
        assert_eq!(timeline.position(), frame);
    }

    #[test]
    fn seeks_are_clamped_and_restart_at_the_beginning() {
        let mut timeline = timeline();
        timeline.seek(100);
        assert_eq!(timeline.position(), 9);
        timeline.seek(3);
        assert_eq!(timeline.position(), 3);
        timeline.restart();
        assert_eq!(timeline.position(), 0);
        assert!(!timeline.is_playing());
    }

    #[test]
    fn restarts_when_the_end_is_reached() {
        let mut timeline = timeline();
        timeline.play();
        timeline.advance(Duration::from_secs(1));
        assert_eq!(timeline.position(), 0);
    }

    #[test]
    fn refuses_zero_frames_and_invalid_intervals() {
        assert!(matches!(Timeline::new(0, FrameInterval { numerator: 1, denominator: 30 }), Err(Error::NoFrames)));
        assert!(matches!(
            Timeline::new(1, FrameInterval { numerator: 0, denominator: 30 }),
            Err(Error::InvalidInterval)
        ));
        assert!(matches!(
            Timeline::new(1, FrameInterval { numerator: 1, denominator: 0 }),
            Err(Error::InvalidInterval)
        ));
    }

    #[test]
    fn handles_large_elapsed_times_without_overflow() {
        let mut timeline = Timeline::new(2, FrameInterval { numerator: 1, denominator: 1 }).expect("valid");
        timeline.play();
        timeline.advance(Duration::MAX);
        assert_eq!(timeline.position(), 0);
    }
}
