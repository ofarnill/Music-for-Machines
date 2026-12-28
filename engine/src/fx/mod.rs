pub mod album;
mod analog;
pub mod modulation;
mod motion;
pub mod spectrogram;
mod vocoder;

pub use analog::{AnalogSettings, AnalogWarmth, ParallelSettings, ParallelWarmth};
pub use motion::{Comb, CombSettings, MotionFilter, MotionFilterSettings};
pub use vocoder::{Vocoder, VocoderSettings};

use std::f32::consts::TAU;
use std::ops::{Add, AddAssign, Mul, Sub};

use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default)]
pub struct Stereo {
    pub l: f32,
    pub r: f32,
}

impl Stereo {
    pub fn new(l: f32, r: f32) -> Self {
        Self { l, r }
    }
    pub fn mono(x: f32) -> Self {
        Self::new(x, x)
    }
    pub fn peak(self) -> f32 {
        self.l.abs().max(self.r.abs())
    }
}

impl Add for Stereo {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.l + rhs.l, self.r + rhs.r)
    }
}

impl AddAssign for Stereo {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Sub for Stereo {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.l - rhs.l, self.r - rhs.r)
    }
}

impl Mul<f32> for Stereo {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.l * rhs, self.r * rhs)
    }
}

pub fn db_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

pub(crate) struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
    }
}

#[derive(Clone, Copy)]
pub enum Filter {
    LowPass,
    HighPass,
    BandPass,
    LowShelf(f32),
    HighShelf(f32),
    Peaking(f32),
}

#[derive(Clone, Copy)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    pub fn new(kind: Filter, sr: f32, hz: f32, q: f32) -> Self {
        let (s, c) = (TAU * (hz / sr).clamp(0.00001, 0.475)).sin_cos();
        let alpha = s / (2.0 * q);
        let (mut b, a) = match kind {
            Filter::LowPass => (
                [(1.0 - c) * 0.5, 1.0 - c, (1.0 - c) * 0.5],
                [1.0 + alpha, -2.0 * c, 1.0 - alpha],
            ),
            Filter::HighPass => (
                [(1.0 + c) * 0.5, -(1.0 + c), (1.0 + c) * 0.5],
                [1.0 + alpha, -2.0 * c, 1.0 - alpha],
            ),
            Filter::BandPass => ([alpha, 0.0, -alpha], [1.0 + alpha, -2.0 * c, 1.0 - alpha]),
            Filter::Peaking(db) => {
                let g = db_gain(db * 0.5);
                (
                    [1.0 + alpha * g, -2.0 * c, 1.0 - alpha * g],
                    [1.0 + alpha / g, -2.0 * c, 1.0 - alpha / g],
                )
            }
            Filter::LowShelf(db) | Filter::HighShelf(db) => {
                let g = db_gain(db * 0.5);
                let (p, m, t) = (g + 1.0, g - 1.0, 2.0 * g.sqrt() * alpha);
                if matches!(kind, Filter::LowShelf(_)) {
                    (
                        [
                            g * (p - m * c + t),
                            2.0 * g * (m - p * c),
                            g * (p - m * c - t),
                        ],
                        [p + m * c + t, -2.0 * (m + p * c), p + m * c - t],
                    )
                } else {
                    (
                        [
                            g * (p + m * c + t),
                            -2.0 * g * (m + p * c),
                            g * (p + m * c - t),
                        ],
                        [p - m * c + t, 2.0 * (m - p * c), p - m * c - t],
                    )
                }
            }
        };
        for coefficient in &mut b {
            *coefficient /= a[0];
        }
        Self {
            b,
            a: [a[1] / a[0], a[2] / a[0]],
            z: [0.0; 2],
        }
    }

    pub fn from_coefficients(b: [f32; 3], a: [f32; 2]) -> Self {
        Self { b, a, z: [0.0; 2] }
    }

    pub fn tick(&mut self, input: f32) -> f32 {
        let output = self.b[0] * input + self.z[0];
        self.z[0] = self.b[1] * input - self.a[0] * output + self.z[1];
        self.z[1] = self.b[2] * input - self.a[1] * output;
        output
    }
}

pub struct StereoFilter([Biquad; 2]);

impl StereoFilter {
    pub fn new(kind: Filter, sr: f32, hz: f32, q: f32) -> Self {
        Self([Biquad::new(kind, sr, hz, q); 2])
    }

    pub fn tick(&mut self, input: Stereo) -> Stereo {
        Stereo::new(self.0[0].tick(input.l), self.0[1].tick(input.r))
    }
}

struct DelayLine {
    samples: Vec<f32>,
    head: usize,
}

impl DelayLine {
    fn new(capacity: usize) -> Self {
        Self {
            samples: vec![0.0; capacity.max(2)],
            head: 0,
        }
    }

    fn read(&self, delay: f32) -> f32 {
        let whole = delay as usize;
        let fraction = delay - whole as f32;
        let n = self.samples.len();
        let a = (self.head + n - whole) % n;
        let b = (a + n - 1) % n;
        self.samples[a] + fraction * (self.samples[b] - self.samples[a])
    }

    fn push(&mut self, sample: f32) {
        self.samples[self.head] = sample;
        self.head += 1;
        if self.head == self.samples.len() {
            self.head = 0;
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DelaySettings {
    pub beats: f32,
    pub feedback: f32,
    pub lowpass_hz: f32,
    pub highpass_hz: f32,
    pub wow: f32,
    pub return_gain: f32,
}

impl Default for DelaySettings {
    fn default() -> Self {
        Self {
            beats: 0.75,
            feedback: 0.38,
            lowpass_hz: 2900.0,
            highpass_hz: 180.0,
            wow: 0.16,
            return_gain: 0.65,
        }
    }
}

impl DelaySettings {
    pub fn valid(self) -> bool {
        (0.0625..=8.0).contains(&self.beats)
            && (0.0..=0.88).contains(&self.feedback)
            && (30.0..=20_000.0).contains(&self.lowpass_hz)
            && (10.0..self.lowpass_hz).contains(&self.highpass_hz)
            && (0.0..=1.0).contains(&self.wow)
            && (0.0..=2.0).contains(&self.return_gain)
    }
}

pub struct DubDelay {
    lines: [DelayLine; 2],
    feedback: [DelayLine; 2],
    hp: StereoFilter,
    lp: StereoFilter,
    feedback_hp: StereoFilter,
    feedback_lp: StereoFilter,
    delay: f32,
    phase: f32,
    rate: f32,
    depth: f32,
    settings: DelaySettings,
}

impl DubDelay {
    pub fn new(sr: f32, bpm: f32, settings: DelaySettings) -> Self {
        let delay = sr * 60.0 / bpm * settings.beats;
        let depth = (delay * 0.1).min(sr * 0.0025);
        let line = || DelayLine::new((delay + depth * 1.2).ceil() as usize + 2);
        Self {
            lines: std::array::from_fn(|_| line()),
            feedback: std::array::from_fn(|_| line()),
            hp: StereoFilter::new(Filter::HighPass, sr, settings.highpass_hz, 0.707),
            lp: StereoFilter::new(Filter::LowPass, sr, settings.lowpass_hz, 0.707),
            feedback_hp: StereoFilter::new(Filter::HighPass, sr, settings.highpass_hz, 0.707),
            feedback_lp: StereoFilter::new(Filter::LowPass, sr, settings.lowpass_hz, 0.707),
            delay,
            phase: 0.0,
            rate: TAU * 0.34 / sr,
            depth,
            settings,
        }
    }

    pub fn tick(&mut self, input: Stereo, feedback: f32, wow: f32) -> (Stereo, Stereo) {
        let modulated =
            self.delay + self.depth * wow * (self.phase.sin() + 0.20 * (13.0 * self.phase).sin());
        self.phase = (self.phase + self.rate) % TAU;
        let delayed = Stereo::new(self.lines[0].read(modulated), self.lines[1].read(modulated));
        let reflected = Stereo::new(
            self.feedback[0].read(modulated),
            self.feedback[1].read(modulated),
        );
        let repeats = self.feedback_lp.tick(self.feedback_hp.tick(reflected));
        let wet = self.lp.tick(self.hp.tick(delayed)) + repeats;
        self.lines[0].push(input.l * 0.82 + input.r * 0.34);
        self.lines[1].push(input.r * 0.28);
        self.feedback[0].push(wet.r * feedback);
        self.feedback[1].push(wet.l * feedback);
        (
            wet * self.settings.return_gain,
            repeats * self.settings.return_gain,
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReverbSettings {
    pub pre_delay_ms: f32,
    pub decay_seconds: f32,
    pub damping_hz: f32,
    pub return_gain: f32,
}

impl Default for ReverbSettings {
    fn default() -> Self {
        Self {
            pre_delay_ms: 24.0,
            decay_seconds: 3.5,
            damping_hz: 3600.0,
            return_gain: 0.64,
        }
    }
}

impl ReverbSettings {
    pub fn valid(self) -> bool {
        (0.0..=250.0).contains(&self.pre_delay_ms)
            && (0.15..=12.0).contains(&self.decay_seconds)
            && (200.0..=18_000.0).contains(&self.damping_hz)
            && (0.0..=2.0).contains(&self.return_gain)
    }
}

pub struct Reverb {
    pre: [DelayLine; 2],
    pre_delay: f32,
    lines: [DelayLine; 4],
    delays: [f32; 4],
    feedback: [f32; 4],
    damped: [f32; 4],
    damping: f32,
    sr: f32,
    phase: f32,
    settings: ReverbSettings,
}

impl Reverb {
    pub fn new(sr: f32, settings: ReverbSettings) -> Self {
        Self::with_times(sr, settings, [0.0431, 0.0533, 0.0677, 0.0797])
    }

    pub fn room(sr: f32, settings: ReverbSettings) -> Self {
        Self::with_times(sr, settings, [0.0113, 0.0179, 0.0233, 0.0311])
    }

    fn with_times(sr: f32, settings: ReverbSettings, times: [f32; 4]) -> Self {
        let pre_delay = sr * settings.pre_delay_ms * 0.001;
        let delays = times.map(|t| t * sr);
        Self {
            pre: std::array::from_fn(|_| DelayLine::new(pre_delay.ceil() as usize + 2)),
            pre_delay,
            lines: delays.map(|t| DelayLine::new((t + sr * 0.001).ceil() as usize + 2)),
            delays,
            feedback: times.map(|t| 10.0_f32.powf(-3.0 * t / settings.decay_seconds)),
            damped: [0.0; 4],
            damping: 1.0 - (-TAU * settings.damping_hz / sr).exp(),
            sr,
            phase: 0.0,
            settings,
        }
    }

    pub fn tick(&mut self, input: Stereo) -> Stereo {
        let pre = if self.pre_delay >= 1.0 {
            let out = Stereo::new(
                self.pre[0].read(self.pre_delay),
                self.pre[1].read(self.pre_delay),
            );
            self.pre[0].push(input.l);
            self.pre[1].push(input.r);
            out
        } else {
            input
        };
        let mut raw = [0.0; 4];
        for (i, value) in raw.iter_mut().enumerate() {
            let wobble = (self.phase + i as f32 * 1.7).sin() * self.sr * 0.00055;
            *value = self.lines[i].read(self.delays[i] + wobble);
            self.damped[i] += self.damping * (*value - self.damped[i]);
        }
        self.phase = (self.phase + TAU * 0.19 / self.sr) % TAU;
        let [a, b, c, d] = self.damped;
        let matrix = [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d];
        for (i, (scatter, inject)) in matrix
            .into_iter()
            .zip([pre.l, pre.r, pre.l, -pre.r])
            .enumerate()
        {
            self.lines[i].push(inject * 0.46 + scatter * 0.5 * self.feedback[i]);
        }
        let [a, b, c, d] = raw;
        Stereo::new(a + b - c + 0.5 * d, a - b + c - 0.5 * d) * (self.settings.return_gain * 0.47)
    }
}

pub fn tape(input: Stereo, amount: f32) -> Stereo {
    let drive = 1.0 + amount * 1.4;
    let shape = |x: f32| x + amount * ((x * drive).tanh() / drive - x);
    Stereo::new(shape(input.l), shape(input.r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highpass_rejects_dc_and_lowpass_preserves_it() {
        let mut lp = Biquad::new(Filter::LowPass, 48_000.0, 120.0, 0.707);
        let mut hp = Biquad::new(Filter::HighPass, 48_000.0, 120.0, 0.707);
        for _ in 0..48_000 {
            lp.tick(1.0);
            hp.tick(1.0);
        }
        assert!((lp.tick(1.0) - 1.0).abs() < 0.002);
        assert!(hp.tick(1.0).abs() < 0.002);
    }

    #[test]
    fn delay_and_reverb_respond_in_stereo_and_stay_stable() {
        let mut delay = DubDelay::new(
            8000.0,
            120.0,
            DelaySettings {
                beats: 0.5,
                wow: 0.0,
                ..Default::default()
            },
        );
        let mut reverb = Reverb::new(8000.0, ReverbSettings::default());
        let mut peaks = [0.0_f32; 3];
        for i in 0..24_000 {
            let input = if i == 0 {
                Stereo::new(1.0, 0.0)
            } else {
                Stereo::default()
            };
            let (d, repeats) = delay.tick(input, delay.settings.feedback, delay.settings.wow);
            let r = reverb.tick(input);
            assert!(d.l.is_finite() && d.r.is_finite() && r.l.is_finite() && r.r.is_finite());
            if i < 2000 {
                assert_eq!(d.peak(), 0.0);
            }
            if i < 4000 {
                assert_eq!(repeats.peak(), 0.0);
            }
            peaks[0] = peaks[0].max(d.l.abs());
            peaks[1] = peaks[1].max(d.r.abs());
            peaks[2] = peaks[2].max((r.l - r.r).abs());
        }
        assert!(peaks.into_iter().all(|v| (0.005..1.0).contains(&v)));
    }
}
