use std::f32::consts::TAU;

use serde::Deserialize;

use super::{db_gain, Biquad, DelayLine, Filter, Noise, Stereo, StereoFilter};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AnalogSettings {
    drive_db: f32,
    bias: f32,
    saturation_mix: f32,
    head_hz: f32,
    head_db: f32,
    body_db: f32,
    cutoff_hz: f32,
    soften: f32,
    hiss_db: Option<f32>,
    tolerance: f32,
    wow: f32,
    trim_db: f32,
    blend: f32,
}

impl Default for AnalogSettings {
    fn default() -> Self {
        Self {
            drive_db: 10.0,
            bias: 0.22,
            saturation_mix: 0.85,
            head_hz: 84.0,
            head_db: 1.1,
            body_db: 1.3,
            cutoff_hz: 12_500.0,
            soften: 0.3,
            hiss_db: None,
            tolerance: 0.0,
            wow: 0.0,
            trim_db: 0.0,
            blend: 1.0,
        }
    }
}

impl AnalogSettings {
    pub fn valid(self) -> bool {
        (0.0..=30.0).contains(&self.drive_db)
            && (-0.6..=0.6).contains(&self.bias)
            && (0.0..=1.0).contains(&self.saturation_mix)
            && (60.0..=110.0).contains(&self.head_hz)
            && (-3.0..=5.0).contains(&self.head_db)
            && (-3.0..=5.0).contains(&self.body_db)
            && (4_000.0..=20_000.0).contains(&self.cutoff_hz)
            && (0.0..=1.0).contains(&self.soften)
            && self.hiss_db.is_none_or(|db| (-90.0..=-48.0).contains(&db))
            && (0.0..=1.0).contains(&self.tolerance)
            && (0.0..=1.0).contains(&self.wow)
            && (-12.0..=12.0).contains(&self.trim_db)
            && (0.0..=1.0).contains(&self.blend)
    }
}

struct Transfer {
    drive: f32,
    bias: f32,
    zero: f32,
    scale: f32,
    wet: f32,
}

impl Transfer {
    fn new(settings: AnalogSettings) -> Self {
        let drive = db_gain(settings.drive_db);
        let bias = settings.bias;
        let root = (1.0 + bias * bias).sqrt();
        Self {
            drive,
            bias,
            zero: bias / root,
            scale: root * root * root / drive,
            wet: settings.saturation_mix,
        }
    }
}

struct Path {
    previous: f32,
    root: f32,
    previous_output: f32,
    skew: f32,
    gain: f32,
    dc: Biquad,
    head: Biquad,
    body: Biquad,
    split: Biquad,
    top: Biquad,
    hf_env: f32,
}

impl Path {
    fn new(sr: f32, settings: AnalogSettings, side: f32) -> Self {
        let tilt = side * settings.tolerance;
        Self {
            previous: settings.bias,
            root: (1.0 + settings.bias * settings.bias).sqrt(),
            previous_output: 0.0,
            skew: (0.5 + 0.5 * side) * settings.tolerance * 0.6,
            gain: db_gain(settings.trim_db + 0.35 * tilt),
            dc: Biquad::new(Filter::HighPass, sr, 15.0, 0.707),
            head: Biquad::new(
                Filter::Peaking(settings.head_db),
                sr,
                settings.head_hz * (1.0 + 0.035 * tilt),
                0.85,
            ),
            body: Biquad::new(
                Filter::Peaking(settings.body_db),
                sr,
                275.0 * (1.0 + 0.035 * tilt),
                0.72,
            ),
            split: Biquad::new(Filter::LowPass, sr, 3_800.0 * (1.0 + 0.03 * tilt), 0.55),
            top: Biquad::new(
                Filter::LowPass,
                sr,
                settings.cutoff_hz * (1.0 + 0.04 * tilt),
                0.707,
            ),
            hf_env: 0.0,
        }
    }

    fn tick(&mut self, input: f32, transfer: &Transfer, soften: f32, tail: f32) -> f32 {
        let x = input * transfer.drive + transfer.bias;
        let root = (1.0 + x * x).sqrt();
        // First-order ADAA: rationalized divided difference of sqrt(1 + x²).
        let shaped = ((x + self.previous) / (root + self.root) - transfer.zero) * transfer.scale;
        let dry = ((x + self.previous) * 0.5 - transfer.bias) / transfer.drive;
        self.previous = x;
        self.root = root;

        let signal = self.dc.tick(dry + (shaped - dry) * transfer.wet);
        let signal = self.head.tick(signal);
        let signal = self.body.tick(signal);
        let low = self.split.tick(signal);
        let high = signal - low;
        self.hf_env = high.abs().max(self.hf_env * tail);
        let reduced = high / (1.0 + soften * 5.0 * self.hf_env);
        let output = self.top.tick(low + reduced) * self.gain;
        let skewed = output + self.skew * (self.previous_output - output);
        self.previous_output = output;
        skewed
    }
}

struct TapeMotion {
    lines: [DelayLine; 2],
    frames_per_ms: f32,
    phase: f32,
    step: f32,
    amount: f32,
}

impl TapeMotion {
    fn new(sr: f32, amount: f32) -> Self {
        let frames_per_ms = sr * 0.001;
        Self {
            lines: std::array::from_fn(|_| {
                DelayLine::new((frames_per_ms * 2.5).ceil() as usize + 2)
            }),
            frames_per_ms,
            phase: 0.0,
            step: TAU * 0.31 / sr,
            amount,
        }
    }

    fn tick(&mut self, input: Stereo) -> Stereo {
        let excursion = 0.78 * self.phase.sin() + 0.036 * (17.0 * self.phase).sin();
        let delay = self.frames_per_ms * (1.12 + self.amount * excursion);
        self.phase += self.step;
        if self.phase >= TAU {
            self.phase -= TAU;
        }
        let output = Stereo::new(self.lines[0].read(delay), self.lines[1].read(delay));
        self.lines[0].push(input.l);
        self.lines[1].push(input.r);
        output
    }
}

struct Hiss {
    rng: Noise,
    band: Biquad,
    gain: f32,
    envelope: f32,
    fall: f32,
}

impl Hiss {
    fn new(sr: f32, db: f32, seed: u64) -> Self {
        Self {
            rng: Noise::new((seed ^ (seed >> 32) ^ 0xa6a8_272b) as u32),
            band: Biquad::new(Filter::BandPass, sr, 2_800.0, 0.62),
            gain: db_gain(db) * 4.0,
            envelope: 0.0,
            fall: (-1.0 / (0.28 * sr)).exp(),
        }
    }

    fn tick(&mut self, peak: f32) -> f32 {
        self.envelope = peak.max(self.envelope * self.fall);
        let air = 0.18 + 0.82 * self.envelope / (self.envelope + 0.008);
        self.band.tick(self.rng.next()) * self.gain * air
    }
}

pub struct AnalogWarmth {
    left: Path,
    right: Path,
    transfer: Transfer,
    soften: f32,
    tail: f32,
    motion: Option<TapeMotion>,
    hiss: Option<Hiss>,
    blend: f32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParallelSettings {
    highpass_hz: f32,
    lowpass_hz: f32,
    gain_db: f32,
    warmth: AnalogSettings,
}

impl ParallelSettings {
    pub fn valid(self) -> bool {
        (300.0..=4_000.0).contains(&self.highpass_hz)
            && (self.highpass_hz..=12_000.0).contains(&self.lowpass_hz)
            && (-36.0..=24.0).contains(&self.gain_db)
            && self.warmth.valid()
    }
}

pub struct ParallelWarmth {
    input_filter: StereoFilter,
    highpass: [StereoFilter; 2],
    lowpass: StereoFilter,
    warmth: AnalogWarmth,
    gain: f32,
}

impl ParallelWarmth {
    pub fn new(sr: f32, settings: ParallelSettings, seed: u64) -> Self {
        Self {
            input_filter: StereoFilter::new(
                Filter::HighPass,
                sr,
                settings.highpass_hz * 0.52,
                0.707,
            ),
            highpass: std::array::from_fn(|_| {
                StereoFilter::new(Filter::HighPass, sr, settings.highpass_hz, 0.707)
            }),
            lowpass: StereoFilter::new(Filter::LowPass, sr, settings.lowpass_hz, 0.707),
            warmth: AnalogWarmth::new(sr, settings.warmth, seed),
            gain: db_gain(settings.gain_db),
        }
    }

    pub fn tick(&mut self, input: Stereo) -> Stereo {
        let colored = self.warmth.tick(self.input_filter.tick(input));
        let filtered = self.highpass[0].tick(colored);
        self.lowpass.tick(self.highpass[1].tick(filtered)) * self.gain
    }
}

impl AnalogWarmth {
    pub fn new(sr: f32, settings: AnalogSettings, seed: u64) -> Self {
        Self {
            left: Path::new(sr, settings, -1.0),
            right: Path::new(sr, settings, 1.0),
            transfer: Transfer::new(settings),
            soften: settings.soften,
            tail: (-1.0 / (0.022 * sr)).exp(),
            motion: (settings.wow > 0.0).then(|| TapeMotion::new(sr, settings.wow)),
            hiss: settings.hiss_db.map(|db| Hiss::new(sr, db, seed)),
            blend: settings.blend,
        }
    }

    pub fn tick(&mut self, input: Stereo) -> Stereo {
        let dry = input;
        let input = self
            .motion
            .as_mut()
            .map_or(input, |motion| motion.tick(input));
        let out = Stereo::new(
            self.left
                .tick(input.l, &self.transfer, self.soften, self.tail),
            self.right
                .tick(input.r, &self.transfer, self.soften, self.tail),
        );
        dry + (out - dry) * self.blend
            + Stereo::mono(
                self.hiss
                    .as_mut()
                    .map_or(0.0, |hiss| hiss.tick(input.peak())),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, i: u32) -> f32 {
        (TAU * hz * i as f32 / 48_000.0).sin()
    }

    #[test]
    fn biased_transfer_adds_even_and_odd_harmonics_and_rejects_dc() {
        let settings = AnalogSettings {
            drive_db: 16.0,
            bias: 0.38,
            ..Default::default()
        };
        let mut warm = AnalogWarmth::new(48_000.0, settings, 12);
        let mut partials = [[0.0; 2]; 3];
        let mut dc = 0.0;
        for i in 0..9600 {
            let sample = warm.tick(Stereo::mono(sine(600.0, i) * 0.35));
            assert!(sample.l.is_finite());
            assert_eq!(sample.l, sample.r);
            if i >= 4800 {
                dc += sample.l;
                for (j, partial) in partials.iter_mut().enumerate() {
                    let hz = (j + 1) as f32 * 600.0;
                    let (s, c) = (TAU * hz * i as f32 / 48_000.0).sin_cos();
                    partial[0] += sample.l * s;
                    partial[1] += sample.l * c;
                }
            }
        }
        assert!(dc.abs() < 0.5, "{dc}");
        let partials = partials.map(|[s, c]| s.hypot(c));
        assert!(
            partials[0] > 200.0 && partials[1] > 4.0 && partials[2] > 12.0,
            "{partials:?}"
        );
    }

    #[test]
    fn tape_rolls_off_highs_without_removing_lows() {
        let settings = AnalogSettings {
            cutoff_hz: 10_000.0,
            soften: 0.0,
            ..Default::default()
        };
        let gain = |hz| {
            let mut warm = AnalogWarmth::new(48_000.0, settings, 9);
            (4800..14_400)
                .map(|i| warm.tick(Stereo::mono(sine(hz, i) * 0.02)).l.powi(2))
                .sum::<f32>()
        };
        assert!(gain(650.0) > 1.5);
        assert!(gain(18_000.0) < gain(650.0) * 0.09);
    }

    #[test]
    fn parallel_warmth_fills_presence_without_adding_low_end() {
        let settings = ParallelSettings {
            highpass_hz: 750.0,
            lowpass_hz: 3200.0,
            gain_db: 12.0,
            warmth: AnalogSettings {
                drive_db: 26.0,
                bias: 0.4,
                saturation_mix: 1.0,
                ..Default::default()
            },
        };
        assert!(settings.valid());
        assert!(!ParallelSettings {
            lowpass_hz: 400.0,
            ..settings
        }
        .valid());
        let power = |hz| {
            let mut branch = ParallelWarmth::new(48_000.0, settings, 9);
            assert_eq!(branch.tick(Stereo::default()).peak(), 0.0);
            (0..9600)
                .map(|i| branch.tick(Stereo::mono(sine(hz, i) * 0.12)).l)
                .skip(4800)
                .map(|sample| sample * sample)
                .sum::<f32>()
        };
        assert!(power(1400.0) > 10.0);
        assert!(power(200.0) < power(1400.0) * 0.02);
        assert!(power(8500.0) < power(1400.0) * 0.04);
    }

    #[test]
    fn haze_is_seeded_and_hardware_tolerance_is_optional() {
        let settings = AnalogSettings {
            hiss_db: Some(-60.0),
            tolerance: 0.45,
            wow: 0.5,
            ..Default::default()
        };
        assert!(settings.valid());
        assert!(!AnalogSettings {
            cutoff_hz: 100.0,
            ..settings
        }
        .valid());
        let mut a = AnalogWarmth::new(48_000.0, settings, 44);
        let mut b = AnalogWarmth::new(48_000.0, settings, 44);
        let mut c = AnalogWarmth::new(48_000.0, settings, 45);
        let mut noise_diff = false;
        let mut stereo_diff = false;
        for i in 0..3000 {
            let input = Stereo::mono(sine(250.0, i) * 0.3);
            let sample = a.tick(input);
            assert_eq!((sample - b.tick(input)).peak(), 0.0);
            noise_diff |= (sample - c.tick(input)).peak() > 1e-5;
            stereo_diff |= (sample.l - sample.r).abs() > 1e-4;
        }
        assert!(noise_diff && stereo_diff);
        assert_eq!(
            AnalogWarmth::new(48_000.0, AnalogSettings::default(), 4)
                .tick(Stereo::default())
                .peak(),
            0.0
        );
    }
}
