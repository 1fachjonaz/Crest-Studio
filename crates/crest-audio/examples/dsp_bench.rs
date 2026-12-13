//! Measures what the DSP chain costs on *this* machine.
//!
//!     cargo run --release -p crest-audio --example dsp_bench
//!
//! Processes 60 s of stereo 48 kHz audio through gain → gate → compressor →
//! meter and prints the time and the share of one CPU core it would take in
//! real time. Run it on the target PC; numbers from other machines don't
//! transfer.

use crest_audio::*;
use std::time::Instant;

fn main() {
    const SECONDS: usize = 60;
    const BLOCK: usize = 480; // 10 ms
    let ch = 2;
    let mut block = vec![0.0f32; BLOCK * ch];
    // Speech-like: a tone that switches between loud and quiet every 0.5 s.
    let total_blocks = SECONDS * 100;

    let mut gain = Gain::new(0.8);
    let mut gate = NoiseGate::new(NoiseGateParams::default(), SAMPLE_RATE);
    let mut comp = Compressor::new(CompressorParams::default(), SAMPLE_RATE);
    let mut meter = PeakMeter::new(SAMPLE_RATE);

    let mut runs = Vec::new();
    for _ in 0..5 {
        let mut phase = 0.0f32;
        let start = Instant::now();
        for b in 0..total_blocks {
            let amp = if (b / 50) % 2 == 0 { 0.5 } else { 0.003 };
            for f in block.chunks_exact_mut(ch) {
                phase += 2.0 * std::f32::consts::PI * 220.0 / SAMPLE_RATE as f32;
                if phase > std::f32::consts::TAU {
                    phase -= std::f32::consts::TAU;
                }
                let s = amp * phase.sin();
                f[0] = s;
                f[1] = s;
            }
            gain.process(&mut block, ch);
            gate.process(&mut block, ch);
            comp.process(&mut block, ch);
            meter.measure(&block, ch);
        }
        runs.push(start.elapsed().as_secs_f64());
        std::hint::black_box(meter.levels());
    }
    runs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = runs[runs.len() / 2];
    println!(
        "audio processed : {SECONDS} s stereo @ {SAMPLE_RATE} Hz (incl. test-signal generation)"
    );
    println!("median of 5 runs: {:.1} ms", median * 1000.0);
    println!(
        "real-time load  : {:.3} % of one core",
        median / SECONDS as f64 * 100.0
    );
}
