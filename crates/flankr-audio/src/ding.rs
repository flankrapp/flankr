//! The chime alone ([`Ding`]): a speaker with no voice session, for a
//! front end whose voice is turned off
//! (docs/design/20261207_02_VOICE_SETTING_AND_SHARED_MODELS_PLAN.md, 2.1.3:
//! "the ding still plays through the app's own output"). No model loads
//! and no microphone is opened.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use libvoicexn::playback::Producer;

use crate::{Format, Playback};

/// The ring's length, in seconds: nothing is queued on it, so a short
/// one is enough.
const RING_SECONDS: usize = 1;

/// Plays the session's built-in chime, and nothing else.
pub struct Ding {
    chimes: Arc<AtomicU32>,
    /// The ring's other end, kept so [`Playback`] reads an open ring.
    _ring: Producer,
    #[cfg(feature = "cpal")]
    _stream: Option<cpal::Stream>,
}

impl Ding {
    /// A ding for a speaker in `output`, and the output callback's end:
    /// fill the device's buffer with [`Playback::fill`].
    pub fn spawn(output: Format) -> (Self, Playback) {
        let capacity = output.rate as usize * RING_SECONDS;
        let (producer, consumer) =
            libvoicexn::playback::ring(capacity, output.channels, output.rate);
        let chimes = Arc::new(AtomicU32::new(0));
        let playback = Playback::new(
            consumer,
            capacity * usize::from(output.channels.max(1)),
            Arc::new(AtomicU32::new(0)),
        )
        .with_chime(output, chimes.clone());
        let ding = Self {
            chimes,
            _ring: producer,
            #[cfg(feature = "cpal")]
            _stream: None,
        };
        (ding, playback)
    }

    /// Opens the default output device with cpal and plays on it.
    #[cfg(feature = "cpal")]
    pub fn open_default() -> Result<Self, String> {
        let output = crate::devices::Device::output()?;
        let (mut ding, playback) = Self::spawn(output.format());
        ding._stream = Some(output.play(playback)?);
        Ok(ding)
    }

    /// A ding for libmorph's audio: a `Source` for a speaker in `output`.
    #[cfg(feature = "morph")]
    pub fn spawn_morph(output: Format) -> (Self, libmorph::Source) {
        let (ding, playback) = Self::spawn(output);
        (ding, crate::morph::source(playback))
    }

    /// Plays the chime once, from its start.
    pub fn ding(&self) {
        self.chimes.fetch_add(1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ding_plays_the_chime_and_silence_otherwise() {
        let (ding, mut playback) = Ding::spawn(Format {
            rate: 24_000,
            channels: 2,
        });
        let mut out = vec![1.0; 512];
        playback.fill(&mut out);
        assert!(out.iter().all(|&s| s == 0.0), "silent before a ding");
        ding.ding();
        playback.fill(&mut out);
        assert!(out.iter().any(|&s| s != 0.0), "the chime after a ding");
        // Both channels of a frame carry the same sample.
        assert!(out.chunks(2).all(|f| f[0] == f[1]));
    }
}
