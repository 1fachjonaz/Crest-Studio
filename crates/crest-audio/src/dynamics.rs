use crate::{coeff, db_to_lin, lin_to_db, Filter};

#[inline]
fn frame_peak(frame: &[f32]) -> f32 {
    frame.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

// ---------------------------------------------------------------- noise gate

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseGateParams {
    /// Level that opens the gate.
    pub open_db: f32,
    /// Level below which the gate starts closing. Must be ≤ `open_db`;
    /// the gap stops the gate from chattering.
    pub close_db: f32,
    pub attack_ms: f32,
    pub hold_ms: f32,
    pub release_ms: f32,
}

impl Default for NoiseGateParams {
    fn default() -> Self {
        Self {
            open_db: -26.0,
            close_db: -32.0,
            attack_ms: 5.0,
            hold_ms: 200.0,
            release_ms: 150.0,
        }
    }
}

pub struct NoiseGate {
    sample_rate: u32,
    open_lin: f32,
    close_lin: f32,
    k_att: f32,
    k_rel: f32,
    k_env: f32,
    hold_frames: u32,
    hold_left: u32,
    open: bool,
    env: f32,
    gain: f32,
}

impl NoiseGate {
    pub fn new(p: NoiseGateParams, sample_rate: u32) -> Self {
        let mut g = Self {
            sample_rate,
            open_lin: 0.0,
            close_lin: 0.0,
            k_att: 0.0,
            k_rel: 0.0,
            k_env: coeff(10.0, sample_rate),
            hold_frames: 0,
            hold_left: 0,
            open: false,
            env: 0.0,
            gain: 0.0,
        };
        g.set_params(p);
        g
    }

    pub fn set_params(&mut self, p: NoiseGateParams) {
        let close = p.close_db.min(p.open_db);
        self.open_lin = db_to_lin(p.open_db);
        self.close_lin = db_to_lin(close);
        self.k_att = coeff(p.attack_ms, self.sample_rate);
        self.k_rel = coeff(p.release_ms, self.sample_rate);
        self.hold_frames = (p.hold_ms.max(0.0) * 0.001 * self.sample_rate as f32) as u32;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
}

impl Filter for NoiseGate {
    fn process(&mut self, buf: &mut [f32], channels: usize) {
        for frame in buf.chunks_exact_mut(channels.max(1)) {
            let p = frame_peak(frame);
            // Instant attack, ~10 ms release envelope.
            self.env = if p > self.env {
                p
            } else {
                p + (self.env - p) * self.k_env
            };

            if self.env >= self.open_lin {
                self.open = true;
                self.hold_left = self.hold_frames;
            } else if self.env < self.close_lin {
                if self.hold_left > 0 {
                    self.hold_left -= 1;
                } else {
                    self.open = false;
                }
            }

            let (target, k) = if self.open {
                (1.0, self.k_att)
            } else {
                (0.0, self.k_rel)
            };
            self.gain = target + (self.gain - target) * k;
            for s in frame {
                *s *= self.gain;
            }
        }
    }

    fn reset(&mut self) {
        self.env = 0.0;
        self.gain = 0.0;
        self.open = false;
        self.hold_left = 0;
    }
}

// ---------------------------------------------------------------- compressor

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressorParams {
    pub threshold_db: f32,
    /// e.g. 4.0 = 4:1. Values ≥ 30 act as a limiter.
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// Soft-knee width in dB (0 = hard knee).
    pub knee_db: f32,
    pub makeup_db: f32,
}

impl Default for CompressorParams {
    fn default() -> Self {
        Self {
            threshold_db: -18.0,
            ratio: 4.0,
            attack_ms: 6.0,
            release_ms: 60.0,
            knee_db: 6.0,
            makeup_db: 0.0,
        }
    }
}

pub struct Compressor {
    sample_rate: u32,
    p: CompressorParams,
    /// Below this linear level no reduction can happen — skips the log.
    quiet_lin: f32,
    k_att: f32,
    k_rel: f32,
    k_det: f32,
    det: f32,
    /// Smoothed gain reduction in dB (≤ 0).
    gr_db: f32,
    makeup_lin: f32,
}

impl Compressor {
    pub fn new(p: CompressorParams, sample_rate: u32) -> Self {
        let mut c = Self {
            sample_rate,
            p,
            quiet_lin: 0.0,
            k_att: 0.0,
            k_rel: 0.0,
            k_det: 0.0,
            det: 0.0,
            gr_db: 0.0,
            makeup_lin: 1.0,
        };
        c.set_params(p);
        c
    }

    pub fn set_params(&mut self, mut p: CompressorParams) {
        p.ratio = p.ratio.max(1.0);
        p.knee_db = p.knee_db.max(0.0);
        self.p = p;
        self.quiet_lin = db_to_lin(p.threshold_db - p.knee_db / 2.0);
        self.k_att = coeff(p.attack_ms, self.sample_rate);
        self.k_rel = coeff(p.release_ms, self.sample_rate);
        self.k_det = coeff(p.release_ms, self.sample_rate);
        self.makeup_lin = db_to_lin(p.makeup_db);
    }

    /// Current gain reduction in dB (≤ 0) — for the UI meter.
    pub fn gain_reduction_db(&self) -> f32 {
        self.gr_db
    }

    /// Static curve: desired gain change in dB for an input level in dB.
    pub fn curve(&self, x_db: f32) -> f32 {
        let CompressorParams {
            threshold_db: t,
            ratio: r,
            knee_db: w,
            ..
        } = self.p;
        let over = x_db - t;
        if 2.0 * over <= -w {
            0.0
        } else if w > 0.0 && 2.0 * over.abs() <= w {
            let d = over + w / 2.0;
            (1.0 / r - 1.0) * d * d / (2.0 * w)
        } else {
            over / r - over
        }
    }
}

impl Filter for Compressor {
    fn process(&mut self, buf: &mut [f32], channels: usize) {
        for frame in buf.chunks_exact_mut(channels.max(1)) {
            let p = frame_peak(frame);
            self.det = if p > self.det {
                p
            } else {
                p + (self.det - p) * self.k_det
            };
            let target = if self.det <= self.quiet_lin {
                0.0
            } else {
                self.curve(lin_to_db(self.det))
            };
            // More reduction = attack, less = release.
            let k = if target < self.gr_db {
                self.k_att
            } else {
                self.k_rel
            };
            self.gr_db = target + (self.gr_db - target) * k;
            let g = if self.gr_db > -1e-4 {
                self.makeup_lin
            } else {
                db_to_lin(self.gr_db) * self.makeup_lin
            };
            for s in frame {
                *s *= g;
            }
        }
    }

    fn reset(&mut self) {
        self.det = 0.0;
        self.gr_db = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lin_to_db;
    use crate::test_util::{peak, sine};

    #[test]
    fn gate_mutes_noise_and_passes_voice() {
        let mut g = NoiseGate::new(NoiseGateParams::default(), 48_000);
        let mut noise = sine(db_to_lin(-50.0), 200.0, 48_000);
        g.process(&mut noise, 2);
        assert!(!g.is_open());
        assert!(peak(&noise[noise.len() - 960..]) < 1e-5);

        let mut voice = sine(db_to_lin(-12.0), 300.0, 48_000);
        g.process(&mut voice, 2);
        assert!(g.is_open());
        let tail = lin_to_db(peak(&voice[voice.len() - 9600..]));
        assert!((tail + 12.0).abs() < 0.1, "{tail}");
    }

    #[test]
    fn gate_holds_then_releases() {
        let p = NoiseGateParams {
            hold_ms: 100.0,
            release_ms: 20.0,
            ..Default::default()
        };
        let mut g = NoiseGate::new(p, 48_000);
        let mut loud = sine(0.5, 300.0, 4_800);
        g.process(&mut loud, 2);
        let mut quiet = vec![0.0; 2 * 2_400]; // 50 ms < hold
        g.process(&mut quiet, 2);
        assert!(g.is_open(), "still in hold");
        let mut quiet = vec![0.0; 2 * 9_600]; // +200 ms
        g.process(&mut quiet, 2);
        assert!(!g.is_open());
    }

    #[test]
    fn compressor_static_curve() {
        let c = Compressor::new(
            CompressorParams {
                knee_db: 0.0,
                ..Default::default()
            },
            48_000,
        );
        assert_eq!(c.curve(-30.0), 0.0);
        assert!((c.curve(-6.0) - (-9.0)).abs() < 1e-4); // 12 dB over at 4:1 → −9 dB
        let soft = Compressor::new(CompressorParams::default(), 48_000);
        // At the threshold, a 6 dB soft knee gives −(3/4)·3²/12 = −0.5625 dB.
        assert!((soft.curve(-18.0) + 0.5625).abs() < 1e-4);
    }

    #[test]
    fn compressor_steady_state_level() {
        let p = CompressorParams {
            knee_db: 0.0,
            release_ms: 100.0,
            ..Default::default()
        };
        let mut c = Compressor::new(p, 48_000);
        let mut buf = sine(db_to_lin(-6.0), 1000.0, 48_000);
        c.process(&mut buf, 2);
        let out = lin_to_db(peak(&buf[buf.len() - 9_600..]));
        assert!((out + 15.0).abs() < 0.5, "expected ≈ −15 dBFS, got {out}");
    }

    #[test]
    fn compressor_leaves_quiet_signal_alone() {
        let mut c = Compressor::new(CompressorParams::default(), 48_000);
        let orig = sine(db_to_lin(-40.0), 500.0, 4_800);
        let mut buf = orig.clone();
        c.process(&mut buf, 2);
        assert_eq!(buf, orig);
    }
}
