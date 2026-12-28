use serde::Deserialize;

use super::{Biquad, Filter, Noise, Stereo, StereoFilter};

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Carrier {
    #[default]
    White,
    Pink,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VocoderSettings {
    bands: usize,
    low_hz: f32,
    high_hz: f32,
    attack_ms: f32,
    pub release_ms: f32,
    pub wet: f32,
    depth: f32,
    enhance: f32,
    carrier: Carrier,
}

impl Default for VocoderSettings {
    fn default() -> Self {
        Self {
            bands: 14,
            low_hz: 400.0,
            high_hz: 14_000.0,
            attack_ms: 0.7,
            release_ms: 75.0,
            wet: 0.4,
            depth: 1.0,
            enhance: 0.25,
            carrier: Carrier::White,
        }
    }
}

impl VocoderSettings {
    pub const MIN_RELEASE_MS: f32 = 5.0;
    pub const MAX_RELEASE_MS: f32 = 400.0;

    pub fn valid(self) -> bool {
        (4..=24).contains(&self.bands)
            && (80.0..=5_000.0).contains(&self.low_hz)
            && (self.low_hz * 2.0..=20_000.0).contains(&self.high_hz)
            && (0.1..=20.0).contains(&self.attack_ms)
            && (Self::MIN_RELEASE_MS..=Self::MAX_RELEASE_MS).contains(&self.release_ms)
            && (0.0..=1.0).contains(&self.wet)
            && (0.0..=2.0).contains(&self.depth)
            && (0.0..=1.0).contains(&self.enhance)
    }
}

struct Band {
    analysis: StereoFilter,
    carrier: Biquad,
    envelope: Stereo,
    level: f32,
}

pub struct Vocoder {
    bands: Vec<Band>,
    attack: f32,
    frames_per_ms: f32,
    noise: Noise,
    pink: Option<[f32; 3]>,
}

impl Vocoder {
    pub fn new(sr: f32, settings: VocoderSettings, seed: u64) -> Self {
        let frames_per_ms = sr * 0.001;
        let ratio = (settings.high_hz.min(sr * 0.45) / settings.low_hz)
            .powf(1.0 / (settings.bands - 1) as f32);
        let q = (ratio.sqrt() / (ratio - 1.0)).clamp(0.55, 12.0);
        let bands = (0..settings.bands)
            .map(|i| {
                let hz = settings.low_hz * ratio.powi(i as i32);
                let brightness = i as f32 / (settings.bands - 1) as f32;
                Band {
                    analysis: StereoFilter::new(Filter::BandPass, sr, hz, q),
                    carrier: Biquad::new(Filter::BandPass, sr, hz, q),
                    envelope: Stereo::default(),
                    level: 5.0 * settings.depth * (1.0 + settings.enhance * brightness),
                }
            })
            .collect();
        Self {
            bands,
            attack: 1.0 - (-1.0 / (settings.attack_ms * frames_per_ms)).exp(),
            frames_per_ms,
            noise: Noise::new((seed ^ (seed >> 32)) as u32),
            pink: matches!(settings.carrier, Carrier::Pink).then_some([0.0; 3]),
        }
    }

    pub fn tick(&mut self, input: Stereo, release_ms: f32, wet: f32) -> Stereo {
        let white = self.noise.next();
        let noise = if let Some(pink) = &mut self.pink {
            pink[0] = 0.99765 * pink[0] + white * 0.099046;
            pink[1] = 0.963 * pink[1] + white * 0.2965164;
            pink[2] = 0.57 * pink[2] + white * 1.0526913;
            (pink.iter().sum::<f32>() + white * 0.1848) * 0.32
        } else {
            white
        };
        let release = 1.0 - (-1.0 / (release_ms * self.frames_per_ms)).exp();
        let follow = |previous, input: f32| {
            let delta = input.abs() - previous;
            let rate = if delta > 0.0 { self.attack } else { release };
            let next = previous + rate * delta;
            if next < 1e-8 {
                0.0
            } else {
                next
            }
        };
        let mut processed = Stereo::default();
        for band in &mut self.bands {
            let signal = band.analysis.tick(input + Stereo::mono(1e-15));
            band.envelope = Stereo::new(
                follow(band.envelope.l, signal.l),
                follow(band.envelope.r, signal.r),
            );
            processed += band.envelope * (band.carrier.tick(noise) * band.level);
        }
        input * (1.0 - wet) + processed * wet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_shapes_a_deterministic_stereo_tail() {
        let settings = VocoderSettings::default();
        assert!(settings.valid());
        assert!(!VocoderSettings {
            release_ms: 0.0,
            ..settings
        }
        .valid());
        let mut short = Vocoder::new(24_000.0, settings, 42);
        let mut long = Vocoder::new(24_000.0, settings, 42);
        let mut repeat = Vocoder::new(24_000.0, settings, 42);
        let mut other = Vocoder::new(24_000.0, settings, 43);
        assert_eq!(short.tick(Stereo::default(), 15.0, 1.0).peak(), 0.0);
        for vocoder in [&mut long, &mut repeat, &mut other] {
            vocoder.tick(Stereo::default(), 15.0, 1.0);
        }
        let mut energy = [0.0; 2];
        let mut different_seed = false;
        for i in 0..8400 {
            let signal = if i < 1200 {
                (std::f32::consts::TAU * 3600.0 * i as f32 / 24_000.0).sin() * 0.5
            } else {
                0.0
            };
            let input = Stereo::new(signal, 0.0);
            let a = short.tick(input, 15.0, 1.0);
            let release = if i < 1200 { 15.0 } else { 180.0 };
            let b = long.tick(input, release, 1.0);
            assert_eq!(b.l, repeat.tick(input, release, 1.0).l);
            different_seed |= b.l != other.tick(input, release, 1.0).l;
            assert!(a.l.is_finite() && b.l.is_finite());
            assert_eq!(b.r, 0.0);
            if i >= 3600 {
                energy[0] += a.l * a.l;
                energy[1] += b.l * b.l;
            }
        }
        assert!(different_seed);
        assert!(
            energy[1] > 0.001 && energy[1] > 100.0 * energy[0],
            "{energy:?}"
        );
        assert_eq!(short.tick(Stereo::new(0.3, 0.7), 15.0, 0.0).r, 0.7);
    }
}
