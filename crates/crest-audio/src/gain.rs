use crate::{coeff, Filter, SAMPLE_RATE};

/// Volume control with smoothing, so moving a fader never clicks.
pub struct Gain {
    target: f32,
    current: f32,
    k: f32,
}

impl Gain {
    pub fn new(linear: f32) -> Self {
        let g = sanitize(linear);
        Self {
            target: g,
            current: g,
            k: coeff(10.0, SAMPLE_RATE),
        }
    }

    /// New target volume (linear). Takes ~30 ms to settle.
    pub fn set(&mut self, linear: f32) {
        self.target = sanitize(linear);
    }

    pub fn current(&self) -> f32 {
        self.current
    }
}

fn sanitize(g: f32) -> f32 {
    if g.is_finite() {
        g.clamp(0.0, 4.0)
    } else {
        0.0
    }
}

impl Filter for Gain {
    fn process(&mut self, buf: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        if (self.current - self.target).abs() < 1e-6 {
            self.current = self.target;
            if self.current == 1.0 {
                return;
            }
            let g = self.current;
            buf.iter_mut().for_each(|s| *s *= g);
            return;
        }
        for frame in buf.chunks_exact_mut(channels) {
            self.current = self.target + (self.current - self.target) * self.k;
            for s in frame {
                *s *= self.current;
            }
        }
    }

    fn reset(&mut self) {
        self.current = self.target;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramps_without_jumping() {
        let mut g = Gain::new(1.0);
        g.set(0.0);
        let mut buf = vec![1.0f32; 2 * 4800]; // 100 ms stereo
        g.process(&mut buf, 2);
        // No sample-to-sample jump bigger than a small step.
        let max_step = buf
            .windows(2)
            .map(|w| (w[0] - w[1]).abs())
            .fold(0.0, f32::max);
        assert!(max_step < 0.01, "step {max_step}");
        assert!(buf[buf.len() - 1] < 1e-3);
    }

    #[test]
    fn nan_becomes_silence() {
        let mut g = Gain::new(f32::NAN);
        let mut buf = vec![0.5f32; 8];
        g.process(&mut buf, 2);
        assert!(buf.iter().all(|s| *s == 0.0));
    }
}
