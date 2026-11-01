//! Sample rate conversion: a Kaiser-windowed sinc, for bringing effects down to the DSP's own rate.
//! Quality matters more than speed here; it runs at build time.

use std::f64::consts::PI;

/// What the DSP mixes at (`NDSP_SAMPLE_RATE`, `SYSCLOCK_SOC / 512`): anything above half of this
/// never reaches the speakers.
pub const DSP_RATE: f64 = 16_756_991.0 / 512.0;

/// Zero crossings of the sinc on each side.
const ZEROS: usize = 16;
/// Table entries per zero crossing.
const STEPS: usize = 1024;
/// About 80 dB down in the stop band.
const BETA: f64 = 8.0;
/// The passband's share of the lower Nyquist, leaving the filter room to roll off.
const CUTOFF: f64 = 0.96;

/// I0, the zeroth modified Bessel function of the first kind.
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    for k in 1..64 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
        if term < sum * 1e-16 {
            break;
        }
    }
    sum
}

fn kernel() -> Vec<f32> {
    (0..=ZEROS * STEPS + 1)
        .map(|index| {
            let x = index as f64 / STEPS as f64;
            let sinc = if index == 0 {
                1.0
            } else {
                (PI * x).sin() / (PI * x)
            };
            let edge = (x / ZEROS as f64).min(1.0);
            let window = bessel_i0(BETA * (1.0 - edge * edge).sqrt()) / bessel_i0(BETA);
            (sinc * window) as f32
        })
        .collect()
}

/// `input`, taken at rate `from`, at rate `to`. As many samples as the same duration takes.
pub fn resample(input: &[f32], from: f64, to: f64) -> Vec<f32> {
    let length = (input.len() as f64 * to / from).round() as usize;
    let kernel = kernel();
    // Below 1 when going down: the sinc stretches to cut what the new rate can't hold.
    let cutoff = (to / from).min(1.0) * CUTOFF;
    let reach = ZEROS as f64 / cutoff;
    let scale = STEPS as f64 * cutoff;
    let mut output = Vec::with_capacity(length);
    for index in 0..length {
        let centre = index as f64 * from / to;
        let first = (centre - reach).ceil().max(0.0) as usize;
        let last = ((centre + reach).floor() as usize).min(input.len().saturating_sub(1));
        let mut sum = 0.0f32;
        for (at, &sample) in input.iter().enumerate().take(last + 1).skip(first) {
            let place = (at as f64 - centre).abs() * scale;
            let whole = place as usize;
            if whole < ZEROS * STEPS {
                let part = (place - whole as f64) as f32;
                let weight = kernel[whole] + (kernel[whole + 1] - kernel[whole]) * part;
                sum += sample * weight;
            }
        }
        output.push(sum * cutoff as f32);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f64, rate: f64, seconds: f64) -> Vec<f32> {
        (0..(rate * seconds) as usize)
            .map(|index| (2.0 * PI * frequency * index as f64 / rate).sin() as f32)
            .collect()
    }

    fn power(samples: &[f32]) -> f64 {
        // The edges have only half a filter's worth of signal.
        let middle = &samples[samples.len() / 4..samples.len() * 3 / 4];
        middle.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / middle.len() as f64
    }

    #[test]
    fn keeps_the_duration() {
        let out = resample(&vec![0.0; 48_000], 48_000.0, DSP_RATE);
        assert_eq!(out.len(), DSP_RATE.round() as usize);
    }

    #[test]
    fn a_tone_in_the_passband_passes_unchanged() {
        let out = resample(&tone(1000.0, 48_000.0, 0.5), 48_000.0, DSP_RATE);
        assert!((power(&out) - 0.5).abs() < 0.005, "power {}", power(&out));
        let expected = tone(1000.0, DSP_RATE, 0.5);
        let at = out.len() / 2;
        assert!((out[at] - expected[at]).abs() < 0.01);
    }

    #[test]
    fn what_the_new_rate_cannot_hold_is_removed_not_aliased() {
        // 20 kHz would fold to about 12.7 kHz at the DSP's rate.
        let out = resample(&tone(20_000.0, 48_000.0, 0.5), 48_000.0, DSP_RATE);
        assert!(power(&out) < 1e-6, "power {}", power(&out));
    }
}
