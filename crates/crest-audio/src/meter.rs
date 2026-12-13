use crate::lin_to_db;

/// Levels of the most recent block, in dBFS.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    pub peak_db: f32,
    pub rms_db: f32,
    /// Peak with a slow fall-off — what the mixer bar displays.
    pub display_db: f32,
    /// A sample reached ≥ 0 dBFS since the last `clear_clip`.
    pub clipped: bool,
}

/// Measures a buffer without changing it. Feed every processed block; the
/// UI reads [`PeakMeter::levels`] ~30 times per second.
pub struct PeakMeter {
    display: f32,
    /// dB per second the display bar falls.
    fall_db_per_sec: f32,
    sample_rate: u32,
    last: Levels,
}

impl PeakMeter {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            display: -144.0,
            fall_db_per_sec: 24.0,
            sample_rate,
            last: Levels {
                peak_db: -144.0,
                rms_db: -144.0,
                display_db: -144.0,
                clipped: false,
            },
        }
    }

    pub fn measure(&mut self, buf: &[f32], channels: usize) {
        let mut peak = 0.0f32;
        let mut sum = 0.0f64;
        for &s in buf {
            peak = peak.max(s.abs());
            sum += (s as f64) * (s as f64);
        }
        let rms = if buf.is_empty() {
            0.0
        } else {
            (sum / buf.len() as f64).sqrt() as f32
        };
        let peak_db = lin_to_db(peak);
        let frames = buf.len() / channels.max(1);
        let fall = self.fall_db_per_sec * frames as f32 / self.sample_rate as f32;
        self.display = peak_db.max(self.display - fall).max(-144.0);
        self.last = Levels {
            peak_db,
            rms_db: lin_to_db(rms),
            display_db: self.display,
            clipped: self.last.clipped || peak >= 1.0,
        };
    }

    pub fn levels(&self) -> Levels {
        self.last
    }

    pub fn clear_clip(&mut self) {
        self.last.clipped = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::sine;

    #[test]
    fn sine_levels() {
        let mut m = PeakMeter::new(48_000);
        m.measure(&sine(0.5, 1000.0, 4800), 2);
        let l = m.levels();
        assert!((l.peak_db + 6.02).abs() < 0.05);
        assert!((l.rms_db + 9.03).abs() < 0.05); // sine RMS = peak − 3.01 dB
        assert!(!l.clipped);
    }

    #[test]
    fn display_falls_slowly_and_clip_latches() {
        let mut m = PeakMeter::new(48_000);
        m.measure(&[1.0, 1.0], 2);
        m.measure(&vec![0.0; 2 * 48_000], 2); // one second of silence
        let l = m.levels();
        assert!((l.display_db + 24.0).abs() < 0.1);
        assert!(l.clipped);
        m.clear_clip();
        assert!(!m.levels().clipped);
    }
}
