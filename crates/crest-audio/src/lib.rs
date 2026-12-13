//! Audio processing for Crest Studios.
//!
//! Rules for everything in this crate:
//! - `process` never allocates, locks or does I/O — it runs on the audio thread.
//! - Buffers are interleaved `f32`, any channel count; filters keep one
//!   envelope for all channels (linked), so the stereo image stays stable.
//! - Times are in milliseconds, levels in dBFS.

pub mod dynamics;
pub mod gain;
pub mod meter;

pub use dynamics::{Compressor, CompressorParams, NoiseGate, NoiseGateParams};
pub use gain::Gain;
pub use meter::{Levels, PeakMeter};

/// Internal sample rate of the whole audio pipeline.
pub const SAMPLE_RATE: u32 = 48_000;

/// Something that processes audio in place.
pub trait Filter: Send {
    fn process(&mut self, buf: &mut [f32], channels: usize);
    /// Forget all internal state (e.g. after a device switch).
    fn reset(&mut self);
}

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Linear amplitude to dBFS; silence maps to -inf-like `-144.0`.
#[inline]
pub fn lin_to_db(x: f32) -> f32 {
    if x <= 1e-7 {
        -144.0
    } else {
        20.0 * x.log10()
    }
}

/// One-pole smoothing coefficient for a time constant in ms.
#[inline]
pub(crate) fn coeff(ms: f32, sample_rate: u32) -> f32 {
    if ms <= 0.0 {
        0.0
    } else {
        (-1.0 / (ms * 0.001 * sample_rate as f32)).exp()
    }
}

#[cfg(test)]
pub(crate) mod test_util {
    /// Stereo sine at `amp`, `frames` long.
    pub fn sine(amp: f32, freq: f32, frames: usize) -> Vec<f32> {
        let mut v = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = amp * (2.0 * std::f32::consts::PI * freq * i as f32 / 48_000.0).sin();
            v.push(s);
            v.push(s);
        }
        v
    }
    pub fn peak(buf: &[f32]) -> f32 {
        buf.iter().fold(0.0f32, |m, s| m.max(s.abs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn db_conversions() {
        assert!((db_to_lin(-6.0206) - 0.5).abs() < 1e-4);
        assert!((lin_to_db(0.5) + 6.0206).abs() < 1e-3);
        assert_eq!(lin_to_db(0.0), -144.0);
    }
}
