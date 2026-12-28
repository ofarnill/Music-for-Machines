use std::f32::consts::{LN_2, TAU};

use serde::Deserialize;

use super::{db_gain, DelayLine, Filter, Noise, Stereo, StereoFilter};

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WarbleSettings {
    wow_hz: f32,
    wow_cents: f32,
    flutter_hz: f32,
    flutter_cents: f32,
    drift_cents: f32,
}

impl Default for WarbleSettings {
    fn default() -> Self {
        Self {
            wow_hz: 0.35,
            wow_cents: 9.0,
            flutter_hz: 6.0,
            flutter_cents: 3.0,
            drift_cents: 4.0,
        }
    }
}

impl WarbleSettings {
    pub fn valid(self) -> bool {
        (0.15..=0.7).contains(&self.wow_hz)
            && (0.0..=60.0).contains(&self.wow_cents)
            && (3.0..=12.0).contains(&self.flutter_hz)
            && (0.0..=30.0).contains(&self.flutter_cents)
            && (0.0..=30.0).contains(&self.drift_cents)
    }
}

pub struct Warble {
    lines: [DelayLine; 2],
    phase: [f32; 2],
    rate: [f32; 2],
    depth: [f32; 2],
    center: f32,
    noise: Noise,
    drift: f32,
    drift_depth: f32,
    noise_step: f32,
    offset: f32,
}

impl Warble {
    pub fn new(sr: f32, settings: WarbleSettings, seed: u32) -> Self {
        let depth = |cents, hz| sr * LN_2 * cents / (1200.0 * TAU * hz);
        let depth = [
            depth(settings.wow_cents, settings.wow_hz),
            depth(settings.flutter_cents, settings.flutter_hz),
        ];
        let drift_depth = settings.drift_cents * sr * LN_2 / (1200.0 * TAU * 0.12);
        let center = 2.0 + depth[0] + depth[1] + drift_depth;
        let mut noise = Noise::new(seed);
        let phase = std::array::from_fn(|_| TAU * noise.next().abs());
        Self {
            lines: std::array::from_fn(|_| DelayLine::new((2.0 * center).ceil() as usize + 2)),
            phase,
            rate: [TAU * settings.wow_hz / sr, TAU * settings.flutter_hz / sr],
            depth,
            center,
            noise,
            drift: 0.0,
            drift_depth,
            noise_step: sr.sqrt().recip() * 0.45,
            offset: center,
        }
    }

    pub fn tick(&mut self, input: Stereo) -> Stereo {
        let target = (self.drift + self.noise.next() * self.noise_step).clamp(-1.0, 1.0);
        self.drift = target;
        let offset = self.center
            + self.depth[0] * self.phase[0].sin()
            + self.depth[1] * self.phase[1].sin()
            + self.drift * self.drift_depth;
        self.offset += (offset - self.offset) * 0.035;
        for (phase, rate) in self.phase.iter_mut().zip(self.rate) {
            *phase = (*phase + rate) % TAU;
        }
        let output = Stereo::new(
            self.lines[0].read(self.offset),
            self.lines[1].read(self.offset),
        );
        self.lines[0].push(input.l);
        self.lines[1].push(input.r);
        output
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NoiseSettings {
    level_db: f32,
    highpass_hz: f32,
    lowpass_hz: f32,
    crackle: f32,
    duck: f32,
}

impl Default for NoiseSettings {
    fn default() -> Self {
        Self {
            level_db: -42.0,
            highpass_hz: 850.0,
            lowpass_hz: 7500.0,
            crackle: 0.2,
            duck: 0.3,
        }
    }
}

impl NoiseSettings {
    pub fn valid(self) -> bool {
        (-90.0..=-24.0).contains(&self.level_db)
            && (20.0..=5000.0).contains(&self.highpass_hz)
            && (100.0..=20_000.0).contains(&self.lowpass_hz)
            && self.highpass_hz < self.lowpass_hz
            && (0.0..=1.0).contains(&self.crackle)
            && (0.0..=0.85).contains(&self.duck)
    }
}

pub struct NoiseBed {
    noise: Noise,
    hp: StereoFilter,
    lp: StereoFilter,
    level: f32,
    crackle: f32,
    probability: f32,
    duck: f32,
    follower: f32,
    release: f32,
}

impl NoiseBed {
    pub fn new(sr: f32, settings: NoiseSettings, seed: u32) -> Self {
        Self {
            noise: Noise::new(seed),
            hp: StereoFilter::new(Filter::HighPass, sr, settings.highpass_hz, 0.707),
            lp: StereoFilter::new(Filter::LowPass, sr, settings.lowpass_hz, 0.707),
            level: db_gain(settings.level_db),
            crackle: settings.crackle,
            probability: 19.0 / sr,
            duck: settings.duck,
            follower: 0.0,
            release: (-1.0 / (0.17 * sr)).exp(),
        }
    }

    pub fn tick(&mut self, signal: Stereo, kick: f32) -> Stereo {
        let trigger = self.noise.next();
        let crackle = if trigger.abs() < self.probability {
            self.noise.next() * self.crackle * 9.0
        } else {
            0.0
        };
        let noise = Stereo::new(
            self.noise.next() + crackle,
            self.noise.next() + crackle * 0.72,
        );
        self.follower =
            (self.follower * self.release).max((signal.peak() * 2.0).max(kick).min(1.0));
        self.lp.tick(self.hp.tick(noise)) * (self.level * (1.0 - self.follower * self.duck))
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LofiSettings {
    bit_depth: u8,
    sample_rate_hz: f32,
    lowpass_hz: f32,
}

impl Default for LofiSettings {
    fn default() -> Self {
        Self {
            bit_depth: 12,
            sample_rate_hz: 26_000.0,
            lowpass_hz: 9000.0,
        }
    }
}

impl LofiSettings {
    pub fn valid(self) -> bool {
        (2..=24).contains(&self.bit_depth)
            && (100.0..=192_000.0).contains(&self.sample_rate_hz)
            && (40.0..=20_000.0).contains(&self.lowpass_hz)
    }
}

pub struct Lofi {
    levels: f32,
    phase: f32,
    increment: f32,
    held: Stereo,
    lp: StereoFilter,
}

impl Lofi {
    pub fn new(sr: f32, settings: LofiSettings) -> Self {
        Self {
            levels: 2.0_f32.powi(i32::from(settings.bit_depth) - 1),
            phase: 1.0,
            increment: (settings.sample_rate_hz / sr).min(1.0),
            held: Stereo::default(),
            lp: StereoFilter::new(Filter::LowPass, sr, settings.lowpass_hz, 0.707),
        }
    }

    pub fn tick(&mut self, input: Stereo) -> Stereo {
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            let quantize = |x: f32| (x * self.levels).round() / self.levels;
            self.held = Stereo::new(quantize(input.l), quantize(input.r));
        }
        self.phase += self.increment;
        self.lp.tick(self.held)
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TunedSettings {
    combs: usize,
    allpasses: usize,
    crossfade_ms: f32,
    feedback: f32,
    damping_hz: f32,
    return_gain: f32,
}

impl Default for TunedSettings {
    fn default() -> Self {
        Self {
            combs: 6,
            allpasses: 3,
            crossfade_ms: 100.0,
            feedback: 0.85,
            damping_hz: 7200.0,
            return_gain: 0.45,
        }
    }
}

impl TunedSettings {
    pub fn valid(self) -> bool {
        (4..=8).contains(&self.combs)
            && (2..=4).contains(&self.allpasses)
            && (50.0..=200.0).contains(&self.crossfade_ms)
            && (0.0..=0.97).contains(&self.feedback)
            && (100.0..=16_000.0).contains(&self.damping_hz)
            && (0.0..=3.0).contains(&self.return_gain)
    }
}

struct TunedComb {
    lines: [DelayLine; 2],
    lp: StereoFilter,
    from: [f32; 2],
    to: [f32; 2],
}

pub struct TunedReverb {
    sr: f32,
    combs: Vec<TunedComb>,
    allpasses: Vec<[DelayLine; 2]>,
    progress: f32,
    increment: f32,
    feedback: f32,
    gain: f32,
    pending: Option<([f32; 8], usize)>,
    current: Option<([f32; 8], usize)>,
}

impl TunedReverb {
    pub fn new(sr: f32, settings: TunedSettings) -> Self {
        let combs = (0..settings.combs)
            .map(|_| TunedComb {
                lines: std::array::from_fn(|_| DelayLine::new((sr * 0.16).ceil() as usize + 2)),
                lp: StereoFilter::new(Filter::LowPass, sr, settings.damping_hz, 0.707),
                from: [0.031 * sr; 2],
                to: [0.031 * sr; 2],
            })
            .collect();
        let allpasses = (0..settings.allpasses)
            .map(|i| {
                std::array::from_fn(|channel| {
                    DelayLine::new(
                        (sr * (0.0037 + 0.00163 * i as f32 + 0.00031 * channel as f32)).round()
                            as usize,
                    )
                })
            })
            .collect();
        Self {
            sr,
            combs,
            allpasses,
            progress: 1.0,
            increment: 1000.0 / (sr * settings.crossfade_ms),
            feedback: settings.feedback,
            gain: settings.return_gain / settings.combs as f32,
            pending: None,
            current: None,
        }
    }

    pub fn chord(&mut self, pitches: &[f32]) {
        if pitches.is_empty() {
            return;
        }
        let mut notes = [0.0; 8];
        let len = pitches.len().min(notes.len());
        notes[..len].copy_from_slice(&pitches[..len]);
        self.pending = Some((notes, len));
    }

    fn retune(&mut self, notes: [f32; 8], len: usize) {
        let initial = self.current.is_none();
        self.current = Some((notes, len));
        for (i, comb) in self.combs.iter_mut().enumerate() {
            let mut hz = notes[i % len];
            while hz < 12.0 {
                hz *= 2.0;
            }
            let period = self.sr / hz.min(self.sr * 0.22);
            comb.from = comb.to;
            comb.to = std::array::from_fn(|channel| {
                let time = 0.025 + (i * 2 + channel) as f32 * 0.0028;
                period * (time * self.sr / period).round().max(1.0)
            });
            if initial {
                comb.from = comb.to;
            }
        }
        self.progress = if initial { 1.0 } else { 0.0 };
    }

    pub fn tick(&mut self, input: Stereo) -> Stereo {
        if self.progress >= 1.0 {
            if let Some((notes, len)) = self
                .pending
                .take()
                .filter(|chord| Some(*chord) != self.current)
            {
                self.retune(notes, len);
            }
        }
        let blend = self.progress * self.progress * (3.0 - 2.0 * self.progress);
        self.progress = (self.progress + self.increment).min(1.0);
        let mut output = Stereo::default();
        for comb in &mut self.combs {
            let read = |i: usize| {
                let from = comb.lines[i].read(comb.from[i]);
                from + (comb.lines[i].read(comb.to[i]) - from) * blend
            };
            let wet = Stereo::new(read(0), read(1));
            let feedback = comb.lp.tick(wet) * self.feedback;
            comb.lines[0].push(input.l + feedback.l);
            comb.lines[1].push(input.r + feedback.r);
            output += wet;
        }
        for [left, right] in &mut self.allpasses {
            let allpass = |delay: &mut DelayLine, x| {
                let z = delay.samples[delay.head];
                let y = z - 0.55 * x;
                delay.push(x + 0.55 * y);
                y
            };
            output = Stereo::new(allpass(left, output.l), allpass(right, output.r));
        }
        output * self.gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analog_motion_is_deterministic_and_noise_ducks() {
        let sr = 24_000.0;
        let mut a = Warble::new(sr, WarbleSettings::default(), 13);
        let mut b = Warble::new(sr, WarbleSettings::default(), 13);
        let mut quiet = NoiseBed::new(sr, NoiseSettings::default(), 15);
        let mut loud = NoiseBed::new(sr, NoiseSettings::default(), 15);
        let mut difference = 0.0;
        let mut quiet_energy = 0.0;
        let mut loud_energy = 0.0;
        for n in 0..24_000 {
            let input = Stereo::mono((n as f32 * 0.22).sin());
            let wet = a.tick(input);
            assert_eq!(wet.l, b.tick(input).l);
            difference += (wet.l - input.l).abs();
            quiet_energy += quiet.tick(Stereo::default(), 0.0).l.powi(2);
            loud_energy += loud.tick(input, 1.0).l.powi(2);
        }
        assert!(difference > 100.0);
        assert!((loud_energy / quiet_energy - 0.49).abs() < 1e-5);
    }

    #[test]
    fn tuned_feedback_uses_pitch_periods_and_finishes_crossfades() {
        let sr = 24_000.0;
        let mut verb = TunedReverb::new(sr, TunedSettings::default());
        assert_eq!(verb.tick(Stereo::default()).peak(), 0.0);
        verb.chord(&[220.0, 330.0]);
        verb.tick(Stereo::mono(1.0));
        let delay = verb.combs[0].to[0];
        let periods = delay * 220.0 / sr;
        assert!((periods - periods.round()).abs() < 1e-5);
        verb.chord(&[275.0, 440.0]);
        verb.tick(Stereo::default());
        assert_eq!(verb.combs[0].from[0], delay);
        assert_ne!(verb.combs[0].to[0], delay);
        let max = (0..2500)
            .map(|_| verb.tick(Stereo::default()).peak())
            .fold(0.0, f32::max);
        assert!(max > 0.005);
        assert_eq!(verb.progress, 1.0);
    }

    #[test]
    fn lofi_holds_and_quantizes_before_filtering() {
        let sr = 24_000.0;
        let mut grit = Lofi::new(
            sr,
            LofiSettings {
                bit_depth: 4,
                sample_rate_hz: sr / 2.0,
                lowpass_hz: 1000.0,
            },
        );
        assert_eq!(grit.tick(Stereo::default()).peak(), 0.0);
        assert_eq!(grit.tick(Stereo::mono(1.0)).peak(), 0.0);
        assert!(grit.tick(Stereo::mono(0.34)).peak() > 0.0);
        assert_eq!(grit.held.l, 0.375);
    }
}
