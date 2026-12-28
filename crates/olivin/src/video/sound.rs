//! Optional AVI PCM sound, driven by the same transport as the video.
//!
//! Decode off the UI thread, then create one player for the lifetime of the
//! movie. While sound is playing its sample position is the video clock; the
//! caller must use `position`, not advance a second independent clock.

use std::time::Duration;

use super::pcm::Pcm;
use crate::wav_player::{self, Decoded, Player};

/// Decode an already demuxed PCM track without re-reading the AVI container.
pub(super) fn decode_pcm(pcm: &Pcm) -> Result<Decoded, String> {
    wav_player::decode_audio(&wave(pcm)?)
}

/// Wrap already-validated PCM in a bounded WAV container for the existing decoder.
fn wave(pcm: &Pcm) -> Result<Vec<u8>, String> {
    let align = pcm.channels.checked_mul(pcm.bits / 8).filter(|align| *align != 0).ok_or("invalid PCM alignment")?;
    let byte_rate = pcm.rate.checked_mul(u32::from(align)).ok_or("invalid PCM rate")?;
    let data_len = u32::try_from(pcm.samples.len()).map_err(|_| "audio too large")?;
    let pad = data_len % 2;
    let riff_len = 36_u32.checked_add(data_len).and_then(|len| len.checked_add(pad)).ok_or("audio too large")?;
    let capacity = usize::try_from(riff_len).map_err(|_| "audio too large")?.checked_add(8).ok_or("audio too large")?;
    let mut bytes = Vec::with_capacity(capacity);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&riff_len.to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&pcm.channels.to_le_bytes());
    bytes.extend_from_slice(&pcm.rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&align.to_le_bytes());
    bytes.extend_from_slice(&pcm.bits.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.extend_from_slice(&pcm.samples);
    if pad != 0 {
        bytes.push(0);
    }
    Ok(bytes)
}

pub(super) trait Transport {
    fn play(&self) -> Result<(), String>;
    fn pause(&self);
    fn seek(&self, position: Duration);
    fn position(&self) -> Duration;
    fn duration(&self) -> Duration;
    fn playing(&self) -> bool;
}

impl Transport for Player {
    fn play(&self) -> Result<(), String> {
        Player::play(self).map_err(|error| error.to_string())
    }
    fn pause(&self) {
        Player::pause(self);
    }
    fn seek(&self, position: Duration) {
        Player::seek(self, position);
    }
    fn position(&self) -> Duration {
        Player::position(self)
    }
    fn duration(&self) -> Duration {
        Player::duration(self)
    }
    fn playing(&self) -> bool {
        Player::is_playing(self)
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn play(&self) -> Result<(), String> {
        (**self).play()
    }
    fn pause(&self) {
        (**self).pause();
    }
    fn seek(&self, position: Duration) {
        (**self).seek(position);
    }
    fn position(&self) -> Duration {
        (**self).position()
    }
    fn duration(&self) -> Duration {
        (**self).duration()
    }
    fn playing(&self) -> bool {
        (**self).playing()
    }
}

pub(super) struct Sound<T = Box<dyn Transport>> {
    player: T,
}

impl Sound<Box<dyn Transport>> {
    pub(super) fn new(decoded: Decoded) -> Self {
        Self { player: Box::new(Player::from_decoded(decoded)) }
    }

    #[cfg(test)]
    pub(super) fn with_transport(player: impl Transport + 'static) -> Self {
        Self { player: Box::new(player) }
    }
}

impl<T: Transport> Sound<T> {
    /// Start at the video's exact time. A hidden video never starts a stream.
    /// Passing zero after the video ends restarts both transports together.
    pub(super) fn play_at(&self, position: Duration, visible: bool) -> Result<(), String> {
        if !visible {
            self.player.pause();
            return Ok(());
        }
        if !self.player.playing() {
            self.player.seek(position);
            self.player.play()?;
        }
        Ok(())
    }

    pub(super) fn pause(&self) {
        self.player.pause();
    }
    pub(super) fn seek(&self, position: Duration) {
        self.player.seek(position);
    }
    /// While playing, use this device sample clock as the video time.
    pub(super) fn position(&self) -> Duration {
        self.player.position()
    }
    pub(super) fn duration(&self) -> Duration {
        self.player.duration()
    }
    pub(super) fn is_playing(&self) -> bool {
        self.player.playing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Fake {
        playing: Cell<bool>,
        position: Cell<Duration>,
        events: RefCell<Vec<&'static str>>,
    }
    impl Transport for Fake {
        fn play(&self) -> Result<(), String> {
            self.events.borrow_mut().push("play");
            self.playing.set(true);
            Ok(())
        }
        fn pause(&self) {
            self.events.borrow_mut().push("pause");
            self.playing.set(false);
        }
        fn seek(&self, at: Duration) {
            self.events.borrow_mut().push("seek");
            self.position.set(at);
        }
        fn position(&self) -> Duration {
            self.position.get()
        }
        fn duration(&self) -> Duration {
            Duration::from_secs(10)
        }
        fn playing(&self) -> bool {
            self.playing.get()
        }
    }

    #[test]
    fn transport_uses_one_clock_across_pause_seek_hidden_and_restart() {
        let sound = Sound { player: Fake::default() };
        let second = Duration::from_secs(1);
        sound.play_at(second, true).unwrap();
        assert_eq!(sound.position(), second);
        sound.play_at(second, true).unwrap();
        assert_eq!(*sound.player.events.borrow(), ["seek", "play"]);
        sound.seek(Duration::from_secs(3));
        assert_eq!(sound.position(), Duration::from_secs(3));
        sound.play_at(Duration::from_secs(3), false).unwrap();
        assert!(!sound.is_playing());
        sound.play_at(Duration::ZERO, true).unwrap();
        assert_eq!(sound.position(), Duration::ZERO);
        assert!(sound.is_playing());
        sound.pause();
        assert!(!sound.is_playing());
    }

    #[test]
    fn wraps_pcm_for_existing_decoder_without_device_access() {
        let pcm = Pcm { channels: 1, rate: 8000, bits: 8, samples: vec![128, 129, 127] };
        let bytes = wave(&pcm).unwrap();
        let decoded = wav_player::decode_audio(&bytes).unwrap();
        let sound = Sound::new(decoded);
        assert!(!sound.is_playing());
        assert_eq!(sound.position(), Duration::ZERO);
        assert_eq!(bytes.last(), Some(&0));
    }
}
