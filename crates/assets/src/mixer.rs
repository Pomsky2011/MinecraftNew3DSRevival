//! Where a playing sound sits and how loud it is, by Java's rules, and the software voice: what
//! plays a sound once all the DSP's channels are taken (DESIGN.md §8.3). Pure, so it's tested on
//! the PC; `n3dsr-client` feeds the results to `ndsp`.

use crate::adpcm::{Coefficients, Decoder};

/// How many sounds Java can have playing, not counting streams (OpenAL's 255 mono sources, less
/// the 8 it gives to streaming).
pub const MAX_SOUNDS: usize = 247;

/// `Mth.clamp(pitch, 0.5, 2.0)`, as `SoundEngine` limits every sound.
pub fn final_pitch(pitch: f32) -> f32 {
    pitch.clamp(0.5, 2.0)
}

/// How far a sound of this volume carries: `max(volume, 1) × attenuation_distance`. Volume above
/// 1 doesn't get louder, only further.
pub fn reach(volume: f32, attenuation_distance: i32) -> f32 {
    volume.max(1.0) * attenuation_distance as f32
}

/// Where a sound plays from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    /// In the world, heard less with distance until `reach`.
    At { position: [f32; 3], reach: f32 },
    /// Everywhere equally: the interface, music.
    Everywhere,
}

/// The player's ears.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Listener {
    pub position: [f32; 3],
    /// A unit vector out of the right ear.
    pub right: [f32; 3],
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            right: [1.0, 0.0, 0.0],
        }
    }
}

/// Left and right gain. Distance as OpenAL's linear model with Java's settings (reference 0,
/// rolloff 1, nearest to `reach`). The pan is ours (OpenAL's depends on the device): constant
/// power, scaled so that straight ahead is full volume in both ears.
pub fn gains(volume: f32, placement: Placement, listener: &Listener) -> [f32; 2] {
    let volume = volume.clamp(0.0, 1.0);
    let Placement::At { position, reach } = placement else {
        return [volume; 2];
    };
    let offset = [
        position[0] - listener.position[0],
        position[1] - listener.position[1],
        position[2] - listener.position[2],
    ];
    let distance = (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2]).sqrt();
    let volume = volume * (1.0 - distance / reach).clamp(0.0, 1.0);
    let across = offset[0] * listener.right[0]
        + offset[1] * listener.right[1]
        + offset[2] * listener.right[2];
    let pan = if distance > 0.0 {
        (across / distance).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
    let louder = std::f32::consts::SQRT_2;
    [
        volume * (angle.cos() * louder).min(1.0),
        volume * (angle.sin() * louder).min(1.0),
    ]
}

/// A sound's data, wherever it's held. Each channel's frames, one channel after the other.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub bytes: &'a [u8],
    pub channel_bytes: usize,
    pub coefficients: &'a [Coefficients],
    /// Per channel.
    pub samples: u32,
}

/// One sound decoded on the CPU: the DSP's ADPCM, the pitch by linear interpolation.
#[derive(Debug, Clone, Default)]
pub struct Voice {
    decoders: [Decoder; 2],
    /// The two samples being interpolated between, per channel.
    last: [i32; 2],
    next: [i32; 2],
    /// Samples taken from the decoders.
    taken: u32,
    /// How far from `last` to `next`, 16.16.
    place: u32,
    /// Added to `place` per output sample, 16.16.
    step: u32,
    /// 1.15.
    gain: [i32; 2],
}

impl Voice {
    /// A sound at `rate`, played at `pitch`, into output at `output_rate`.
    pub fn new(rate: f32, pitch: f32, output_rate: f32) -> Self {
        Self {
            step: (f64::from(rate) * f64::from(pitch) / f64::from(output_rate) * 65536.0) as u32,
            ..Self::default()
        }
    }

    pub fn set_gains(&mut self, gains: [f32; 2]) {
        self.gain = gains.map(|gain| (gain * 32767.0) as i32);
    }

    /// One more sample from each channel. False if there are none.
    fn advance(&mut self, source: &Source) -> bool {
        if self.taken >= source.samples {
            return false;
        }
        self.last = self.next;
        for (channel, coefficients) in source.coefficients.iter().enumerate().take(2) {
            let start = channel * source.channel_bytes;
            let bytes = &source.bytes[start..start + source.channel_bytes];
            self.next[channel] = self.decoders[channel].next(bytes, coefficients) as i32;
        }
        self.taken += 1;
        true
    }

    /// Adds this voice into `output`, interleaved stereo. False once the sound has ended.
    pub fn mix(&mut self, source: &Source, output: &mut [[i32; 2]]) -> bool {
        // The first sample of each channel is `next` from the start.
        if self.taken == 0 && !self.advance(source) {
            return false;
        }
        let right = usize::from(source.coefficients.len() > 1);
        for frame in output {
            while self.place >= 1 << 16 {
                self.place -= 1 << 16;
                if !self.advance(source) {
                    return false;
                }
            }
            let part = (self.place >> 1) as i32;
            for (ear, channel) in [0, right].into_iter().enumerate() {
                let (from, to) = (self.last[channel], self.next[channel]);
                let sample = from + (((to - from) * part) >> 15);
                frame[ear] += (sample * self.gain[ear]) >> 15;
            }
            self.place += self.step;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adpcm;

    const AHEAD: Listener = Listener {
        position: [0.0; 3],
        right: [1.0, 0.0, 0.0],
    };

    fn at(position: [f32; 3], reach: f32) -> Placement {
        Placement::At { position, reach }
    }

    #[test]
    fn pitch_stays_within_javas_limits() {
        assert_eq!(final_pitch(0.1), 0.5);
        assert_eq!(final_pitch(3.0), 2.0);
        assert_eq!(final_pitch(1.25), 1.25);
    }

    #[test]
    fn loud_sounds_carry_further_quiet_ones_do_not_carry_less() {
        assert_eq!(reach(4.0, 16), 64.0);
        assert_eq!(reach(0.25, 16), 16.0);
    }

    #[test]
    fn everywhere_ignores_the_listener_and_clamps_volume() {
        assert_eq!(gains(3.0, Placement::Everywhere, &AHEAD), [1.0, 1.0]);
    }

    #[test]
    fn distance_fades_linearly_to_nothing_at_reach() {
        let half = gains(1.0, at([0.0, 0.0, -8.0], 16.0), &AHEAD);
        assert!((half[0] - 0.5).abs() < 1e-5 && (half[1] - 0.5).abs() < 1e-5);
        assert_eq!(gains(1.0, at([0.0, 0.0, -16.0], 16.0), &AHEAD), [0.0, 0.0]);
        assert_eq!(gains(1.0, at([0.0, 0.0, -99.0], 16.0), &AHEAD), [0.0, 0.0]);
    }

    #[test]
    fn a_sound_on_the_listener_is_centred() {
        let [left, right] = gains(1.0, at([0.0; 3], 16.0), &AHEAD);
        assert!((left - 1.0).abs() < 1e-6 && left == right);
    }

    #[test]
    fn a_sound_to_the_right_is_in_the_right_ear() {
        let [left, right] = gains(1.0, at([8.0, 0.0, 0.0], 16.0), &AHEAD);
        assert!(left < 0.001, "left {left}");
        assert!((right - 0.5).abs() < 1e-5, "right {right}");
    }

    #[test]
    fn turning_round_swaps_the_ears() {
        let behind = Listener {
            right: [-1.0, 0.0, 0.0],
            ..AHEAD
        };
        let [left, right] = gains(1.0, at([8.0, 0.0, 0.0], 16.0), &behind);
        assert!(left > right);
    }

    fn ramp(length: usize) -> Vec<i16> {
        (0..length).map(|i| (i as i32 * 40 - 8000) as i16).collect()
    }

    fn mono<'a>(encoded: &'a adpcm::Encoded, samples: usize) -> Source<'a> {
        Source {
            bytes: &encoded.bytes,
            channel_bytes: encoded.bytes.len(),
            coefficients: std::slice::from_ref(&encoded.coefficients),
            samples: samples as u32,
        }
    }

    #[test]
    fn at_unit_pitch_a_voice_is_the_decoder() {
        let samples = ramp(280);
        let encoded = adpcm::encode(&samples);
        let expected = adpcm::decode(&encoded, 280);
        let mut voice = Voice::new(32000.0, 1.0, 32000.0);
        voice.set_gains([1.0, 1.0]);
        let mut out = vec![[0; 2]; 200];
        assert!(voice.mix(&mono(&encoded, 280), &mut out));
        // One sample behind: it interpolates from silence up to the first sample.
        for index in 1..200 {
            let want = (expected[index - 1] as i32 * 32767) >> 15;
            assert_eq!(out[index][0], want, "at {index}");
        }
    }

    #[test]
    fn double_pitch_ends_in_half_the_time() {
        let encoded = adpcm::encode(&ramp(280));
        let source = mono(&encoded, 280);
        let mut voice = Voice::new(32000.0, 2.0, 32000.0);
        let mut out = vec![[0; 2]; 139];
        assert!(voice.mix(&source, &mut out));
        let mut more = vec![[0; 2]; 10];
        assert!(!voice.mix(&source, &mut more));
    }

    #[test]
    fn a_voice_ends_and_stays_ended() {
        let encoded = adpcm::encode(&ramp(28));
        let source = mono(&encoded, 28);
        let mut voice = Voice::new(32000.0, 1.0, 32000.0);
        let mut out = vec![[0; 2]; 100];
        assert!(!voice.mix(&source, &mut out));
        assert!(!voice.mix(&source, &mut out));
    }

    #[test]
    fn voices_add_together() {
        let encoded = adpcm::encode(&ramp(140));
        let source = mono(&encoded, 140);
        let mut out = vec![[0; 2]; 50];
        for _ in 0..2 {
            let mut voice = Voice::new(32000.0, 1.0, 32000.0);
            voice.set_gains([1.0, 0.0]);
            voice.mix(&source, &mut out);
        }
        let mut one = vec![[0; 2]; 50];
        let mut voice = Voice::new(32000.0, 1.0, 32000.0);
        voice.set_gains([1.0, 0.0]);
        voice.mix(&source, &mut one);
        assert_eq!(out[40][0], one[40][0] * 2);
        assert_eq!(out[40][1], 0);
    }

    #[test]
    fn stereo_channels_go_to_their_own_ears() {
        let quiet = adpcm::encode(&[0; 140]);
        let loud = adpcm::encode(&ramp(140));
        let mut bytes = quiet.bytes.clone();
        bytes.extend(&loud.bytes);
        let coefficients = [quiet.coefficients, loud.coefficients];
        let source = Source {
            bytes: &bytes,
            channel_bytes: quiet.bytes.len(),
            coefficients: &coefficients,
            samples: 140,
        };
        let mut voice = Voice::new(32000.0, 1.0, 32000.0);
        voice.set_gains([1.0, 1.0]);
        let mut out = vec![[0; 2]; 50];
        voice.mix(&source, &mut out);
        assert_eq!(out[40][0], 0);
        assert_ne!(out[40][1], 0);
    }
}
