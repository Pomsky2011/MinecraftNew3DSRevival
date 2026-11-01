//! DSPADPCM, the GameCube's format and the only compressed one the 3DS's DSP plays. Mono: a stereo
//! sound is two of these. Each 8-byte frame is a header byte (high nibble: which of the sound's 8
//! predictors, low nibble: the scale) then 14 signed nibbles, each the error of a second-order
//! prediction from the last two output samples.
//!
//! The encoder is the pure-Rust one the app also needs for packs added on the SD card. Predictors
//! are found by clustering the frames' own normal equations into 8 groups, then every frame is
//! tried against all 8 and every scale, closed-loop (against what the decoder will really have).

pub const FRAME_BYTES: usize = 8;
pub const FRAME_SAMPLES: usize = 14;
pub const PREDICTORS: usize = 8;

const SCALES: i32 = 13;

/// Coefficients: `c1, c2` for each predictor, 5.11 fixed point, in the order `ndsp` takes them.
pub type Coefficients = [i16; PREDICTORS * 2];

/// The bytes needed for `samples` samples.
pub fn bytes_for(samples: usize) -> usize {
    samples.div_ceil(FRAME_SAMPLES) * FRAME_BYTES
}

/// Autocorrelation of a frame against its two lags. Enough to say how well any predictor would do.
#[derive(Clone, Copy, Default)]
struct Correlation {
    r00: f64,
    r01: f64,
    r02: f64,
    r11: f64,
    r12: f64,
    r22: f64,
}

impl Correlation {
    fn of(block: &[i16], before: [i16; 2]) -> Self {
        let mut c = Self::default();
        let (mut h1, mut h2) = (before[0] as f64, before[1] as f64);
        for &sample in block {
            let s = sample as f64;
            c.r00 += s * s;
            c.r01 += s * h1;
            c.r02 += s * h2;
            c.r11 += h1 * h1;
            c.r12 += h1 * h2;
            c.r22 += h2 * h2;
            h2 = h1;
            h1 = s;
        }
        c
    }

    /// Scaled so that quiet frames count as much as loud ones.
    fn normalised(self) -> Self {
        let scale = 1.0 / self.r00.max(1.0);
        Self {
            r00: self.r00 * scale,
            r01: self.r01 * scale,
            r02: self.r02 * scale,
            r11: self.r11 * scale,
            r12: self.r12 * scale,
            r22: self.r22 * scale,
        }
    }

    fn add(&mut self, other: &Self) {
        self.r00 += other.r00;
        self.r01 += other.r01;
        self.r02 += other.r02;
        self.r11 += other.r11;
        self.r12 += other.r12;
        self.r22 += other.r22;
    }

    /// The residual's energy under a predictor.
    fn error(&self, [a, b]: [f64; 2]) -> f64 {
        self.r00 - 2.0 * (a * self.r01 + b * self.r02)
            + a * a * self.r11
            + 2.0 * a * b * self.r12
            + b * b * self.r22
    }

    /// The best stable predictor.
    fn solve(&self) -> [f64; 2] {
        let determinant = self.r11 * self.r22 - self.r12 * self.r12;
        if determinant.abs() < 1e-9 * (self.r11 * self.r22).max(1e-9) {
            return [(self.r01 / self.r11.max(1e-9)).clamp(-0.99, 0.99), 0.0];
        }
        let a = (self.r01 * self.r22 - self.r02 * self.r12) / determinant;
        let b = (self.r02 * self.r11 - self.r01 * self.r12) / determinant;
        // Inside the stability triangle; a little outside only rings until the clamp anyway.
        let b = b.clamp(-0.995, 0.995);
        let limit = (1.0 - b) * 0.999;
        [a.clamp(-limit, limit), b]
    }
}

fn predictors(samples: &[i16]) -> Coefficients {
    let mut blocks = Vec::with_capacity(samples.len() / FRAME_SAMPLES + 1);
    let mut before = [0i16; 2];
    for block in samples.chunks(FRAME_SAMPLES) {
        let correlation = Correlation::of(block, before);
        if correlation.r00 > 0.0 {
            blocks.push(correlation.normalised());
        }
        before = match *block {
            [.., second, last] => [last, second],
            [last] => [last, before[0]],
            [] => before,
        };
    }

    let mut pooled = Correlation::default();
    for block in &blocks {
        pooled.add(block);
    }
    let mut centres = vec![pooled.solve()];
    // Linde-Buzo-Gray: split every centre in two, settle, until there are enough.
    while centres.len() < PREDICTORS {
        let split: Vec<_> = centres
            .iter()
            .flat_map(|&[a, b]| [[a * 1.01, b * 1.01], [a * 0.99 - 0.001, b * 0.99 + 0.001]])
            .take(PREDICTORS)
            .collect();
        centres = split;
        for _ in 0..12 {
            let mut groups = vec![Correlation::default(); centres.len()];
            let mut used = vec![false; centres.len()];
            for block in &blocks {
                let best = (0..centres.len())
                    .min_by(|&x, &y| block.error(centres[x]).total_cmp(&block.error(centres[y])))
                    .unwrap_or(0);
                groups[best].add(block);
                used[best] = true;
            }
            for (centre, (group, used)) in centres.iter_mut().zip(groups.iter().zip(&used)) {
                if *used {
                    *centre = group.solve();
                }
            }
        }
    }

    let mut coefficients = [0; PREDICTORS * 2];
    for (index, [a, b]) in centres.into_iter().enumerate() {
        coefficients[index * 2] = (a * 2048.0).round() as i16;
        coefficients[index * 2 + 1] = (b * 2048.0).round() as i16;
    }
    coefficients
}

#[derive(Clone, Copy)]
struct Attempt {
    error: i64,
    nibbles: [u8; FRAME_SAMPLES],
    history: [i32; 2],
}

/// `block` encoded with one predictor and scale, or `None` once it's no better than `limit`.
fn attempt(
    block: &[i16],
    c: [i32; 2],
    scale: i32,
    history: [i32; 2],
    limit: i64,
) -> Option<Attempt> {
    let [mut h1, mut h2] = history;
    let mut out = Attempt {
        error: 0,
        nibbles: [0; FRAME_SAMPLES],
        history,
    };
    let half = (1 << scale) >> 1;
    for (index, &sample) in block.iter().enumerate() {
        let sample = sample as i32;
        let prediction = (c[0] * h1 + c[1] * h2 + 1024) >> 11;
        let nibble = ((sample - prediction + half) >> scale).clamp(-8, 7);
        let output = (prediction + (nibble << scale)).clamp(-32768, 32767);
        out.nibbles[index] = (nibble & 15) as u8;
        let miss = (sample - output) as i64;
        out.error += miss * miss;
        if out.error >= limit {
            return None;
        }
        h2 = h1;
        h1 = output;
    }
    out.history = [h1, h2];
    Some(out)
}

/// Encoded mono samples.
#[derive(Debug, Clone, PartialEq)]
pub struct Encoded {
    pub coefficients: Coefficients,
    pub bytes: Vec<u8>,
}

pub fn encode(samples: &[i16]) -> Encoded {
    let coefficients = predictors(samples);
    let mut bytes = Vec::with_capacity(bytes_for(samples.len()));
    let mut history = [0; 2];
    for block in samples.chunks(FRAME_SAMPLES) {
        let mut best = None;
        let mut limit = i64::MAX;
        let mut header = 0u8;
        for predictor in 0..PREDICTORS {
            let c = [
                coefficients[predictor * 2] as i32,
                coefficients[predictor * 2 + 1] as i32,
            ];
            for scale in 0..SCALES {
                if let Some(found) = attempt(block, c, scale, history, limit) {
                    limit = found.error;
                    best = Some(found);
                    header = (predictor as u8) << 4 | scale as u8;
                }
            }
        }
        let best = best.unwrap_or(Attempt {
            error: 0,
            nibbles: [0; FRAME_SAMPLES],
            history,
        });
        history = best.history;
        bytes.push(header);
        for pair in best.nibbles.chunks(2) {
            bytes.push(pair[0] << 4 | pair[1]);
        }
    }
    Encoded {
        coefficients,
        bytes,
    }
}

/// A decoder's place in one sound, for the software mixer: the DSP's arithmetic, one sample at a
/// time.
#[derive(Debug, Clone, Default)]
pub struct Decoder {
    /// Samples decoded so far.
    at: usize,
    predictor: [i32; 2],
    scale: u32,
    history: [i32; 2],
}

impl Decoder {
    /// The next sample; `bytes` and `coefficients` must stay the same for one sound.
    pub fn next(&mut self, bytes: &[u8], coefficients: &Coefficients) -> i16 {
        let in_frame = self.at % FRAME_SAMPLES;
        let frame = self.at / FRAME_SAMPLES * FRAME_BYTES;
        if in_frame == 0 {
            let header = bytes[frame] as usize;
            self.predictor = [
                coefficients[(header >> 4 & 7) * 2] as i32,
                coefficients[(header >> 4 & 7) * 2 + 1] as i32,
            ];
            self.scale = (header & 15) as u32;
        }
        let byte = bytes[frame + 1 + in_frame / 2];
        let nibble = if in_frame.is_multiple_of(2) {
            byte >> 4
        } else {
            byte & 15
        } as i32;
        let nibble = (nibble ^ 8) - 8;
        let prediction = self.predictor[0] * self.history[0] + self.predictor[1] * self.history[1];
        let sample = (((nibble << self.scale) << 11) + 1024 + prediction) >> 11;
        let sample = sample.clamp(-32768, 32767);
        self.history = [sample, self.history[0]];
        self.at += 1;
        sample as i16
    }
}

/// All of a sound's samples.
pub fn decode(encoded: &Encoded, samples: usize) -> Vec<i16> {
    let mut decoder = Decoder::default();
    (0..samples)
        .map(|_| decoder.next(&encoded.bytes, &encoded.coefficients))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Signal to noise, in decibels.
    fn snr(original: &[i16], decoded: &[i16]) -> f64 {
        let signal: f64 = original.iter().map(|&s| (s as f64).powi(2)).sum();
        let noise: f64 = original
            .iter()
            .zip(decoded)
            .map(|(&a, &b)| (a as f64 - b as f64).powi(2))
            .sum();
        10.0 * (signal / noise.max(1.0)).log10()
    }

    fn tones(length: usize) -> Vec<i16> {
        (0..length)
            .map(|i| {
                let t = i as f64 / 32728.0;
                let a = (t * 440.0 * std::f64::consts::TAU).sin();
                let b = (t * 3100.0 * std::f64::consts::TAU).sin();
                ((a * 0.6 + b * 0.3) * 30000.0) as i16
            })
            .collect()
    }

    /// A small LCG, so the noise is the same every run.
    fn noise(length: usize) -> Vec<i16> {
        let mut state = 12345u32;
        (0..length)
            .map(|_| {
                state = state.wrapping_mul(1103515245).wrapping_add(12345);
                (state >> 16) as i16 / 4
            })
            .collect()
    }

    #[test]
    fn frames_are_eight_bytes_for_fourteen_samples() {
        assert_eq!(bytes_for(0), 0);
        assert_eq!(bytes_for(1), 8);
        assert_eq!(bytes_for(14), 8);
        assert_eq!(bytes_for(15), 16);
        assert_eq!(encode(&tones(1000)).bytes.len(), bytes_for(1000));
    }

    #[test]
    fn tones_survive_well() {
        let samples = tones(32728);
        let out = decode(&encode(&samples), samples.len());
        let quality = snr(&samples, &out);
        assert!(quality > 30.0, "{quality} dB");
    }

    #[test]
    fn noise_survives_as_well_as_four_bits_can() {
        let samples = noise(32728);
        let out = decode(&encode(&samples), samples.len());
        let quality = snr(&samples, &out);
        assert!(quality > 12.0, "{quality} dB");
    }

    #[test]
    fn silence_stays_silent() {
        let out = decode(&encode(&[0; 1000]), 1000);
        assert!(out.iter().all(|&s| s == 0));
    }

    #[test]
    fn a_partial_last_frame_decodes() {
        let samples = tones(20);
        let out = decode(&encode(&samples), samples.len());
        assert_eq!(out.len(), 20);
    }

    #[test]
    fn empty_is_empty() {
        assert!(encode(&[]).bytes.is_empty());
    }

    /// The encoder's arithmetic and the decoder's must agree exactly, or error builds up.
    #[test]
    fn the_encoders_idea_of_the_output_is_the_decoders() {
        let samples = tones(2800);
        let encoded = encode(&samples);
        let out = decode(&encoded, samples.len());
        let last = out.len() - 1;
        // A drifting decoder would be far off by the end; a matched one stays within a step.
        assert!((out[last] as i32 - samples[last] as i32).abs() < 2000);
    }
}
