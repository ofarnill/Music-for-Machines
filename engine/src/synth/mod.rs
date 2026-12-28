use std::f32::consts::TAU;

use serde::Deserialize;

use crate::fx::{Biquad, Filter, Noise, Stereo};
use crate::strudel::{Drum, Sound};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Instrument {
    Tr606,
    SoftSine,
    SubBass,
    AmbientPad,
    AcidMono,
    MicroClick,
}

impl Instrument {
    pub fn accepts(self, sound: Sound) -> bool {
        match (self, sound) {
            (Self::Tr606, Sound::Drum(_)) => true,
            (Self::MicroClick, Sound::Drum(drum)) => drum.is_click(),
            (Self::Tr606 | Self::MicroClick, _) => false,
            (_, Sound::Note(_)) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tone {
    pub attack_ms: f32,
    pub decay_ms: f32,
    pub sustain: f32,
    pub release_ms: f32,
    pub cutoff_hz: f32,
    pub drift: f32,
    pub glide_ms: f32,
    pub spread: f32,
    pub pm_attack_index: f32,
    pub pm_ratio: f32,
    pub pm_attack_ms: f32,
    pub velocity_color: f32,
    pub acid_square: f32,
    pub acid_resonance: f32,
    pub acid_env: f32,
    pub series: Option<Series>,
    pub partials: u8,
    pub tilt: f32,
}

/// Additive partial ratios replacing the fixed harmonics of the sine and pad voices.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Series {
    Harmonic,
    Primes,
    Fibonacci,
    Golden,
}

impl Series {
    fn ratio(self, n: usize) -> f32 {
        match self {
            Self::Harmonic => (n + 1) as f32,
            Self::Primes => [1.0, 2.0, 3.0, 5.0, 7.0, 11.0, 13.0, 17.0][n],
            Self::Fibonacci => [1.0, 2.0, 3.0, 5.0, 8.0, 13.0, 21.0, 34.0][n],
            Self::Golden => (1.0 + 0.618_034_f32).powi(n as i32),
        }
    }
}

impl Default for Tone {
    fn default() -> Self {
        Self {
            attack_ms: 8.0,
            decay_ms: 320.0,
            sustain: 0.62,
            release_ms: 360.0,
            cutoff_hz: 3600.0,
            drift: 0.18,
            glide_ms: 55.0,
            spread: 0.48,
            pm_attack_index: 0.0,
            pm_ratio: 2.01,
            pm_attack_ms: 60.0,
            velocity_color: 0.0,
            acid_square: 0.3,
            acid_resonance: 0.62,
            acid_env: 2.0,
            series: None,
            partials: 6,
            tilt: 1.4,
        }
    }
}

impl Tone {
    pub fn valid(self) -> bool {
        (1.0..=5000.0).contains(&self.attack_ms)
            && (1.0..=10_000.0).contains(&self.decay_ms)
            && (1.0..=10_000.0).contains(&self.release_ms)
            && (0.0..=1.0).contains(&self.sustain)
            && (20.0..=20_000.0).contains(&self.cutoff_hz)
            && (0.0..=1.0).contains(&self.drift)
            && (0.0..=1000.0).contains(&self.glide_ms)
            && (0.0..=1.0).contains(&self.spread)
            && (0.0..=2.0).contains(&self.pm_attack_index)
            && (0.25..=8.0).contains(&self.pm_ratio)
            && (1.0..=500.0).contains(&self.pm_attack_ms)
            && (0.0..=1.0).contains(&self.velocity_color)
            && (0.0..=1.0).contains(&self.acid_square)
            && (0.0..=1.0).contains(&self.acid_resonance)
            && (0.0..=6.0).contains(&self.acid_env)
            && (1..=8).contains(&self.partials)
            && (0.5..=4.0).contains(&self.tilt)
    }
}

fn hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((f32::from(note) - 69.0) / 12.0)
}

fn sine(phase: f32) -> f32 {
    (TAU * phase).sin()
}

fn phase(p: &mut f32, hz: f32, sr: f32) -> f32 {
    *p = (*p + hz / sr).fract();
    *p
}

fn envelope(t: f32, gate: f32, attack: f32, decay: f32, sustain: f32, release: f32) -> f32 {
    let down = t.min(gate);
    let held = if down < attack {
        down / attack
    } else {
        sustain + (1.0 - sustain) * (1.0 - (down - attack) / decay).max(0.0)
    };
    let fade = (1.0 - (t - gate).max(0.0) / release).max(0.0);
    held * fade * fade
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DrumSettings {
    pub snare_noise_ms: f32,
    pub closed_hat_pan: f32,
    pub open_hat_pan: f32,
}

impl Default for DrumSettings {
    fn default() -> Self {
        Self {
            snare_noise_ms: 100.0,
            closed_hat_pan: 0.0,
            open_hat_pan: 0.0,
        }
    }
}

impl DrumSettings {
    pub fn valid(self) -> bool {
        (20.0..=500.0).contains(&self.snare_noise_ms)
            && (-1.0..=1.0).contains(&self.closed_hat_pan)
            && (-1.0..=1.0).contains(&self.open_hat_pan)
    }
}

#[derive(Clone, Copy, Default)]
pub struct DrumContext {
    pub under_sub: bool,
    pub exposed_snare: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Articulation {
    pub reverse: bool,
    pub accent: bool,
    pub slide: bool,
    pub pitch_cents: f32,
}

#[derive(Clone, Copy, Default)]
pub struct Timbre {
    pub warmth: f32,
    pub pm_index: f32,
    pub detune: f32,
    pub drum_decay: f32,
    pub drum_tone: f32,
    pub pitch_offset: f32,
    pub note_envelope_ms: Option<[f32; 3]>,
}

struct DrumVoice {
    kind: Drum,
    age: u32,
    choke: Option<u32>,
    velocity: f32,
    phases: [f32; 6],
    noise: Noise,
    hp: Biquad,
    bp: Biquad,
    edge: Option<Biquad>,
    pan: Stereo,
    noise_decay: f32,
    noise_gain: f32,
    short_kick: bool,
    decay_scale: f32,
    color: f32,
    pitch: f32,
}

impl DrumVoice {
    fn new(
        kind: Drum,
        velocity: f32,
        sr: f32,
        seed: u32,
        settings: DrumSettings,
        context: DrumContext,
    ) -> Self {
        let (high, band, resonance) = match kind {
            Drum::Ch | Drum::Oh => (4200.0, 8100.0, 0.85),
            Drum::Cy => (2300.0, 3400.0, 1.35),
            Drum::Sd => (2400.0, 1400.0, 0.75),
            Drum::Cp => (620.0, 1600.0, 0.95),
            Drum::Lt | Drum::Ht => (900.0, 2500.0, 0.8),
            _ => (1200.0, 3600.0, 0.8),
        };
        let edge = match kind {
            Drum::Cy => Some(Biquad::new(Filter::BandPass, sr, 7100.0, 0.70)),
            Drum::Sd => Some(Biquad::new(Filter::LowPass, sr, 8500.0, 0.707)),
            _ => None,
        };
        let pan = match kind {
            Drum::Ch => settings.closed_hat_pan,
            Drum::Oh => settings.open_hat_pan,
            drum if drum.is_click() => ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.3,
            _ => 0.0,
        };
        let (s, c) = (pan * std::f32::consts::FRAC_PI_4).sin_cos();
        Self {
            kind,
            velocity,
            age: 0,
            choke: None,
            phases: [0.0; 6],
            noise: Noise::new(seed),
            hp: Biquad::new(Filter::HighPass, sr, high, 0.707),
            bp: Biquad::new(Filter::BandPass, sr, band, resonance),
            edge,
            pan: Stereo::new(c - s, c + s),
            noise_decay: 0.001 * settings.snare_noise_ms / std::f32::consts::LN_10,
            noise_gain: if context.exposed_snare { 0.708 } else { 1.0 },
            short_kick: context.under_sub,
            decay_scale: 1.0,
            color: 0.0,
            pitch: 1.0,
        }
    }

    fn with_timbre(mut self, timbre: Timbre, seed: u32) -> Self {
        let variation = (seed >> 8) as f32 / 8_388_608.0 - 1.0;
        self.decay_scale += timbre.drum_decay * (1.0 + 0.2 * variation);
        self.color = timbre.drum_tone * (1.0 - 0.18 * variation);
        self.pitch += timbre.pitch_offset;
        self
    }

    fn tick(&mut self, sr: f32) -> Option<Stereo> {
        let t = self.age as f32 / sr;
        let (decay, duration) = match self.kind {
            Drum::Bd if self.short_kick => (0.12 / std::f32::consts::LN_10, 0.72),
            Drum::Bd => (0.12, 0.72),
            Drum::Sd => (self.noise_decay, 0.46_f32.max(self.noise_decay * 10.0)),
            Drum::Ch => (0.032, 0.19),
            Drum::Oh => (0.14, 0.80),
            Drum::Cy => (0.70 / std::f32::consts::LN_10, 1.9),
            Drum::Lt => (0.126, 0.68),
            Drum::Ht => (0.092, 0.52),
            Drum::Cp => (0.078, 0.42),
            Drum::Rim => (0.037, 0.22),
            Drum::Click | Drum::Tick | Drum::Zap | Drum::Pop => (0.00013, 0.0009),
        };
        let scale = self.decay_scale;
        let pitch = self.pitch;
        let choke = self
            .choke
            .map_or(1.0, |at| 1.0 - (self.age - at) as f32 / (0.007 * sr));
        if t >= duration * scale || choke <= 0.0 {
            return None;
        }
        self.age += 1;
        let e = (-t / (decay * scale)).exp();
        let hit = match self.kind {
            Drum::Bd => {
                let p = phase(
                    &mut self.phases[0],
                    (53.0 + 107.0 * (-t / 0.019).exp()) * pitch,
                    sr,
                );
                let body = sine(p) + 0.16 * sine(p * 2.0);
                let click = self.hp.tick(self.noise.next()) * (-t / 0.0032).exp();
                (body * 1.4).tanh() * e + 0.095 * click
            }
            Drum::Sd => {
                let bend = 34.0 * (-t / 0.013).exp();
                let a = sine(phase(&mut self.phases[0], (175.0 + bend) * pitch, sr));
                let b = sine(phase(&mut self.phases[1], (330.0 + bend) * pitch, sr));
                let noise = self.noise.next();
                let snap = self.edge.as_mut().unwrap().tick(self.hp.tick(noise));
                (a * 0.28 + b * 0.16) * (-t / 0.044).exp()
                    + ((0.14 - 0.10 * self.color) * self.bp.tick(noise)
                        + (0.92 + 0.25 * self.color) * self.noise_gain * snap)
                        * e
            }
            Drum::Ch | Drum::Oh | Drum::Cy => {
                let metal: f32 = self
                    .phases
                    .iter_mut()
                    .zip([205.35, 304.41, 369.64, 522.71, 540.54, 812.21])
                    .map(|(p, frequency)| {
                        if phase(p, frequency * pitch, sr) < 0.5 {
                            1.0
                        } else {
                            -1.0
                        }
                    })
                    .sum();
                let noise = self.noise.next();
                if let Some(shimmer) = &mut self.edge {
                    let resonant_body = self.bp.tick(self.hp.tick(metal / 4.6 + 0.16 * noise));
                    let air = shimmer.tick(metal / 6.0 + 0.55 * noise);
                    resonant_body * 0.95 * (-t * std::f32::consts::LN_10 / 0.1).exp()
                        + air * e * 0.66
                } else {
                    let fizz = self.hp.tick(metal / 4.6 + 0.18 * noise);
                    let resonant = self.bp.tick(fizz);
                    ((0.40 + 0.19 * self.color) * fizz + (0.84 - 0.25 * self.color) * resonant) * e
                }
            }
            Drum::Lt | Drum::Ht => {
                let base = (if self.kind == Drum::Lt { 104.0 } else { 168.0 }) * pitch;
                let p = phase(
                    &mut self.phases[0],
                    base + base * 0.46 * (-t / 0.023).exp(),
                    sr,
                );
                let p2 = phase(&mut self.phases[1], base * 1.57, sr);
                (sine(p) * e * 0.67
                    + sine(p2) * (-t / 0.042).exp() * 0.20
                    + self.hp.tick(self.noise.next()) * (-t / 0.028).exp() * 0.13)
                    .tanh()
            }
            Drum::Cp => {
                let burst = [0.0, 0.010, 0.020, 0.030]
                    .into_iter()
                    .filter(|&delay| t >= delay)
                    .map(|delay| (-(t - delay) / 0.007).exp())
                    .sum::<f32>();
                self.bp.tick(self.hp.tick(self.noise.next())) * (0.75 * burst + 0.34 * e)
            }
            Drum::Rim => {
                let a = sine(phase(&mut self.phases[0], 810.0 * pitch, sr));
                let b = sine(phase(&mut self.phases[1], 1593.0 * pitch, sr));
                (a * 0.35 + b * 0.25 + 0.24 * self.hp.tick(self.noise.next())) * e
            }
            Drum::Click => self.noise.next() * e,
            Drum::Tick => sine(t * 7900.0 * pitch) * e,
            Drum::Zap => sine((t * 6600.0 - t * t * 2_800_000.0) * pitch) * e,
            Drum::Pop => sine(t * 2400.0 * pitch) * e,
        };
        let onset = if self.kind.is_click() {
            (t * 25_000.0).min(1.0)
        } else {
            (t * 2300.0).min(1.0)
        };
        Some(self.pan * (hit * onset * choke * self.velocity))
    }
}

fn blep(t: f32, step: f32) -> f32 {
    if t < step {
        let x = t / step;
        x * (2.0 - x) - 1.0
    } else if t > 1.0 - step {
        let x = (t - 1.0) / step;
        x * (x + 2.0) + 1.0
    } else {
        0.0
    }
}

fn pulse(p: f32, step: f32) -> f32 {
    (if p < 0.5 { 1.0 } else { -1.0 }) + blep(p, step) - blep((p + 0.5).fract(), step)
}

struct NoteVoice {
    age: u32,
    gate: f32,
    velocity: f32,
    target: f32,
    frequency: f32,
    phases: [f32; 3],
    pan: f32,
    lp: Stereo,
    onset: f32,
    envelope_ms: [f32; 3],
    acid: [f32; 4],
    accent: bool,
    partials: [f32; 8],
}

impl NoteVoice {
    fn additive(
        &mut self,
        series: Series,
        tone: Tone,
        frequency: f32,
        sr: f32,
        warmth: f32,
    ) -> f32 {
        let (mut sum, mut total) = (0.0, 0.0);
        let count = usize::from(tone.partials);
        for (n, state) in self.partials.iter_mut().enumerate().take(count) {
            let ratio = series.ratio(n);
            let level = ratio.powf(-tone.tilt) * (1.0 + 0.5 * warmth * n as f32).max(0.0);
            total += level;
            if frequency * ratio < sr * 0.45 {
                sum += level * sine(phase(state, frequency * ratio, sr));
            }
        }
        0.9 * sum / total.max(1e-6)
    }

    fn tick(
        &mut self,
        instrument: Instrument,
        tone: Tone,
        sr: f32,
        cutoff: f32,
        timbre: Timbre,
    ) -> Option<Stereo> {
        let t = self.age as f32 / sr;
        let [attack, decay, release] = self.envelope_ms;
        if t >= self.gate + release * 0.001 {
            return None;
        }
        self.age += 1;
        let env = envelope(
            t,
            self.gate,
            attack * 0.001,
            decay * 0.001,
            tone.sustain,
            release * 0.001,
        );
        let time = self.onset + t;
        let drift = tone.drift * (0.007 * sine(time * 0.38) + 0.002 * sine(time * 5.3 + self.pan));
        let bloom = (t / 0.65).min(1.0);
        let accent = tone.velocity_color * (self.velocity.clamp(0.0, 1.5) - 0.75);
        let warmth = (timbre.warmth + 0.85 * accent) * (0.45 + 0.55 * bloom);
        let pitch = self.frequency * (1.0 + timbre.pitch_offset);
        let output = match instrument {
            Instrument::SoftSine => {
                let frequency = pitch * (1.0 + drift + timbre.detune * self.pan * bloom);
                if let Some(series) = tone.series {
                    let y = self.additive(series, tone, frequency, sr, warmth);
                    return Some(self.finish(
                        instrument,
                        Stereo::new(
                            y * (0.5 * (1.0 - self.pan)).sqrt(),
                            y * (0.5 * (1.0 + self.pan)).sqrt(),
                        ),
                        sr,
                        cutoff,
                        accent,
                        time,
                        env,
                    ));
                }
                let p = phase(&mut self.phases[0], frequency, sr);
                let attack_index = tone.pm_attack_index
                    * (1.0 - t / (tone.pm_attack_ms * 0.001).max(0.001)).max(0.0);
                let index = attack_index * (1.0 + accent) + timbre.pm_index * bloom;
                let pm = if index != 0.0 {
                    let modulator = phase(&mut self.phases[1], frequency * tone.pm_ratio, sr);
                    index * sine(modulator)
                } else {
                    0.0
                };
                let y = 0.78 * (TAU * p + pm).sin()
                    + (0.13 + 0.10 * warmth) * sine(p * 2.0)
                    + (0.045 + 0.08 * warmth) * sine(p * 3.0);
                Stereo::new(
                    y * (0.5 * (1.0 - self.pan)).sqrt(),
                    y * (0.5 * (1.0 + self.pan)).sqrt(),
                )
            }
            Instrument::SubBass => {
                let coefficient = if tone.glide_ms == 0.0 {
                    1.0
                } else {
                    1.0 / (sr * tone.glide_ms * 0.001).max(1.0)
                };
                self.frequency += (self.target - self.frequency) * coefficient;
                let p = phase(
                    &mut self.phases[0],
                    self.frequency * (1.0 + timbre.pitch_offset),
                    sr,
                );
                Stereo::mono(
                    (sine(p) * 0.94
                        + sine(p * 2.0) * (0.18 + 0.08 * warmth)
                        + sine(p * 3.0) * (0.04 * warmth))
                        .tanh(),
                )
            }
            Instrument::AmbientPad => {
                let p = phase(&mut self.phases[0], pitch * (1.0 + drift), sr);
                let detune = 0.0045 + timbre.detune * bloom;
                let a = phase(&mut self.phases[1], pitch * (1.0 + detune + drift), sr);
                let b = phase(
                    &mut self.phases[2],
                    pitch * (1.0 - detune + drift * 1.2),
                    sr,
                );
                let tri = |p: f32| 1.0 - 4.0 * (p - 0.5).abs();
                let core = match tone.series {
                    Some(series) => {
                        0.45 * self.additive(series, tone, pitch * (1.0 + drift), sr, warmth)
                    }
                    None => {
                        sine(p) * 0.38 + warmth * (0.095 * sine(p * 2.0) + 0.065 * sine(p * 3.0))
                    }
                };
                let width = tone.spread * 0.23;
                Stereo::new(
                    core + (0.2 + width) * tri(a) + (0.2 - width) * tri(b),
                    core + (0.2 - width) * tri(a) + (0.2 + width) * tri(b),
                )
            }
            Instrument::AcidMono => {
                let glide = (sr * tone.glide_ms * 0.001).max(1.0).recip();
                self.frequency += (self.target - self.frequency) * glide;
                let step =
                    (self.frequency * (1.0 + timbre.pitch_offset) / sr).clamp(0.000001, 0.45);
                let p = phase(&mut self.phases[0], step * sr, sr);
                let sub = phase(&mut self.phases[1], step * sr * 0.5, sr);
                let source = (2.0 * p - 1.0 - blep(p, step)) * (1.0 - tone.acid_square)
                    + pulse(p, step) * tone.acid_square
                    + 0.26 * pulse(sub, step * 0.5);
                let accent = if self.accent { 1.0 } else { 0.0 };
                let sweep = (-t / (decay * 0.001)).exp();
                let hz = cutoff * (1.0 + (tone.acid_env + accent * 1.6) * sweep);
                let g = 1.0 - (-TAU * hz.clamp(20.0, sr * 0.18) / sr).exp();
                let feedback = (tone.acid_resonance + accent * 0.18).min(1.0) * 3.8;
                let mut x = (source - feedback * self.acid[3]).tanh();
                for pole in &mut self.acid {
                    *pole += g * (x - *pole);
                    x = *pole;
                }
                return Some(Stereo::mono(
                    x * env * self.velocity * (0.7 + 0.22 * accent),
                ));
            }
            Instrument::Tr606 | Instrument::MicroClick => return None,
        };
        Some(self.finish(instrument, output, sr, cutoff, accent, time, env))
    }

    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        instrument: Instrument,
        output: Stereo,
        sr: f32,
        cutoff: f32,
        accent: f32,
        time: f32,
        env: f32,
    ) -> Stereo {
        let cutoff = if instrument == Instrument::AmbientPad {
            cutoff * (0.77 + 0.23 * sine(time * 0.145))
        } else if instrument == Instrument::SoftSine {
            cutoff * (0.38 + 0.62 * self.velocity) * (1.0 + 0.7 * accent)
        } else {
            cutoff
        };
        let coefficient = (TAU * cutoff / sr).clamp(0.002, 0.93);
        self.lp += (output - self.lp) * coefficient;
        self.lp * (env * self.velocity * 0.58)
    }
}

pub struct Synth {
    instrument: Instrument,
    tone: Tone,
    timbre: Timbre,
    drum_settings: DrumSettings,
    sample_rate: f32,
    drums: Vec<DrumVoice>,
    notes: Vec<NoteVoice>,
    serial: u32,
    tuning: [f32; 128],
    reversed: Vec<ReverseVoice>,
}

struct ReverseVoice {
    samples: Vec<Stereo>,
    choke: Option<usize>,
    drum: Option<Drum>,
}

impl Synth {
    pub fn new(instrument: Instrument, tone: Tone, sample_rate: f32, seed: u32) -> Self {
        Self {
            instrument,
            tone,
            timbre: Timbre::default(),
            drum_settings: DrumSettings::default(),
            sample_rate,
            drums: Vec::with_capacity(32),
            notes: Vec::with_capacity(24),
            serial: seed,
            tuning: std::array::from_fn(|n| hz(n as u8)),
            reversed: Vec::new(),
        }
    }

    pub fn with_drums(mut self, settings: DrumSettings) -> Self {
        self.drum_settings = settings;
        self
    }

    pub fn with_tuning(mut self, tuning: [f32; 128]) -> Self {
        self.tuning = tuning;
        self
    }

    pub fn choke_hats(&mut self) {
        for voice in self
            .drums
            .iter_mut()
            .filter(|v| v.kind == Drum::Oh && v.choke.is_none())
        {
            voice.choke = Some(voice.age);
        }
        for voice in &mut self.reversed {
            if voice.drum == Some(Drum::Oh) {
                voice.choke.get_or_insert(0);
            }
        }
    }

    pub fn choke_drums(&mut self) {
        for voice in &mut self.drums {
            voice.choke.get_or_insert(voice.age);
        }
        for voice in &mut self.reversed {
            if voice.drum.is_some() {
                voice.choke.get_or_insert(0);
            }
        }
    }

    pub fn set_timbre(&mut self, timbre: Timbre) {
        self.timbre = timbre;
    }

    #[cfg(test)]
    pub fn trigger(
        &mut self,
        sound: Sound,
        duration: f32,
        velocity: f32,
        time: f32,
        context: DrumContext,
    ) {
        self.play(
            sound,
            duration,
            velocity,
            time,
            context,
            Articulation::default(),
            self.tone.cutoff_hz,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn play(
        &mut self,
        sound: Sound,
        duration: f32,
        velocity: f32,
        time: f32,
        context: DrumContext,
        articulation: Articulation,
        cutoff: f32,
    ) {
        self.serial = self
            .serial
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let ratio = (articulation.pitch_cents / 1200.0).exp2();
        match sound {
            Sound::Drum(kind) => {
                if kind == Drum::Ch {
                    self.choke_hats();
                }
                if self.drums.len() == 32 {
                    self.drums.remove(0);
                }
                let mut voice = DrumVoice::new(
                    kind,
                    velocity,
                    self.sample_rate,
                    self.serial,
                    self.drum_settings,
                    context,
                )
                .with_timbre(self.timbre, self.serial);
                voice.pitch *= ratio;
                if articulation.reverse {
                    let samples = std::iter::from_fn(|| voice.tick(self.sample_rate)).collect();
                    self.queue_reverse(samples, Some(kind));
                } else {
                    self.drums.push(voice);
                }
            }
            Sound::Note(note) => {
                let target = (self.tuning[usize::from(note)] * ratio).min(self.sample_rate * 0.45);
                let frequency = if self.instrument == Instrument::SubBass {
                    let from = self.notes.last().map_or(target, |v| v.frequency);
                    for note in &mut self.notes {
                        note.gate = note.gate.min(note.age as f32 / self.sample_rate);
                    }
                    from
                } else if self.instrument == Instrument::AcidMono && articulation.slide {
                    self.notes.last().map_or(target, |v| v.frequency)
                } else {
                    target
                };
                if self.notes.len() == 24 {
                    self.notes.remove(0);
                }
                let pan = ((self.serial >> 8) as f32 / 8_388_608.0 - 1.0) * self.tone.spread;
                let mut envelope_ms = self.timbre.note_envelope_ms.unwrap_or([
                    self.tone.attack_ms,
                    self.tone.decay_ms,
                    self.tone.release_ms,
                ]);
                if self.instrument == Instrument::AmbientPad {
                    envelope_ms[0] = envelope_ms[0].max(220.0);
                    envelope_ms[2] = envelope_ms[2].max(850.0);
                }
                let previous = (self.instrument == Instrument::AcidMono)
                    .then(|| self.notes.pop())
                    .flatten();
                let mut voice = NoteVoice {
                    age: 0,
                    gate: duration.max(0.002),
                    velocity,
                    target,
                    frequency,
                    pan,
                    lp: Stereo::default(),
                    phases: previous
                        .as_ref()
                        .filter(|_| articulation.slide)
                        .map_or([0.0; 3], |v| v.phases),
                    onset: time,
                    envelope_ms,
                    acid: previous
                        .filter(|_| articulation.slide)
                        .map_or([0.0; 4], |v| v.acid),
                    accent: articulation.accent,
                    partials: [0.0; 8],
                };
                if articulation.reverse {
                    voice.gate = voice.gate.min(2.0);
                    voice.envelope_ms[2] = voice.envelope_ms[2].min(2000.0);
                    let samples = std::iter::from_fn(|| {
                        voice.tick(
                            self.instrument,
                            self.tone,
                            self.sample_rate,
                            cutoff,
                            self.timbre,
                        )
                    })
                    .collect();
                    self.queue_reverse(samples, None);
                } else {
                    self.notes.push(voice);
                }
            }
        }
    }

    fn queue_reverse(&mut self, mut samples: Vec<Stereo>, drum: Option<Drum>) {
        let fade = (self.sample_rate * 0.003) as usize;
        let len = samples.len();
        for (i, sample) in samples.iter_mut().enumerate() {
            let gain = (len - 1 - i).min(fade) as f32 / fade as f32;
            *sample = *sample * gain;
        }
        if self.reversed.len() == 24 {
            self.reversed.remove(0);
        }
        self.reversed.push(ReverseVoice {
            samples,
            choke: None,
            drum,
        });
    }

    pub fn tick(&mut self, cutoff: f32) -> Stereo {
        let mut output = Stereo::default();
        self.reversed.retain_mut(|voice| {
            let Some(sample) = voice.samples.pop() else {
                return false;
            };
            let gain = voice.choke.as_mut().map_or(1.0, |age| {
                let gain = 1.0 - *age as f32 / (self.sample_rate * 0.007);
                *age += 1;
                gain
            });
            if gain <= 0.0 {
                return false;
            }
            output += sample * gain;
            true
        });
        let mut i = 0;
        while i < self.drums.len() {
            if let Some(sample) = self.drums[i].tick(self.sample_rate) {
                output += sample;
                i += 1;
            } else {
                self.drums.remove(i);
            }
        }
        i = 0;
        while i < self.notes.len() {
            if let Some(sample) = self.notes[i].tick(
                self.instrument,
                self.tone,
                self.sample_rate,
                cutoff,
                self.timbre,
            ) {
                output += sample;
                i += 1;
            } else {
                self.notes.remove(i);
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_series_place_energy_at_their_ratios() {
        let level = |series, hz: f32| {
            let tone = Tone {
                series: Some(series),
                cutoff_hz: 20_000.0,
                drift: 0.0,
                ..Tone::default()
            };
            let mut synth = Synth::new(Instrument::SoftSine, tone, 24_000.0, 7);
            synth.trigger(Sound::Note(57), 1.0, 1.0, 0.0, DrumContext::default());
            let (re, im) = (0..12_000).fold((0.0, 0.0), |(re, im), i| {
                let x = synth.tick(20_000.0).l;
                let angle = TAU * hz * i as f32 / 24_000.0;
                (re + x * angle.cos(), im + x * angle.sin())
            });
            f32::hypot(re, im)
        };
        let golden = 220.0 * Series::Golden.ratio(1);
        assert!(level(Series::Golden, golden) > 10.0 * level(Series::Harmonic, golden));
        assert!(level(Series::Primes, 1100.0) > 10.0 * level(Series::Primes, 880.0));
    }

    #[test]
    fn acid_accent_slides_one_voice_and_produces_signal() {
        let tone = Tone {
            cutoff_hz: 420.0,
            attack_ms: 1.0,
            ..Tone::default()
        };
        let mut acid = Synth::new(Instrument::AcidMono, tone, 24_000.0, 42);
        let note = |synth: &mut Synth, key, articulation| {
            synth.play(
                Sound::Note(key),
                0.3,
                1.0,
                0.0,
                DrumContext::default(),
                articulation,
                tone.cutoff_hz,
            );
        };
        assert_eq!(acid.tick(tone.cutoff_hz).peak(), 0.0);
        note(&mut acid, 36, Articulation::default());
        let mut peak = 0.0_f32;
        for _ in 0..200 {
            peak = peak.max(acid.tick(tone.cutoff_hz).peak());
        }
        assert!(peak > 0.04);
        note(
            &mut acid,
            48,
            Articulation {
                accent: true,
                slide: true,
                ..Articulation::default()
            },
        );
        assert_eq!(acid.notes.len(), 1);
        assert!(acid.notes[0].accent);
        assert_eq!(acid.notes[0].frequency, hz(36));
        acid.tick(tone.cutoff_hz);
        assert!(acid.notes[0].frequency > hz(36) && acid.notes[0].frequency < hz(48));
    }

    #[test]
    fn reversed_hits_swell_and_linear_choke_removes_old_hits() {
        let sr = 24_000.0;
        let mut rev = Synth::new(Instrument::Tr606, Tone::default(), sr, 7);
        let mut fwd = Synth::new(Instrument::Tr606, Tone::default(), sr, 7);
        let sound = Sound::Drum(Drum::Rim);
        fwd.trigger(sound, 0.1, 1.0, 0.0, DrumContext::default());
        rev.play(
            sound,
            0.1,
            1.0,
            0.0,
            DrumContext::default(),
            Articulation {
                reverse: true,
                ..Articulation::default()
            },
            3600.0,
        );
        let (raw, reversed): (Vec<_>, Vec<_>) = (0..5280)
            .map(|_| (fwd.tick(3600.0).l, rev.tick(3600.0).l))
            .unzip();
        assert!(raw[520] != 0.0);
        assert_eq!(raw[520], reversed[5279 - 520]);
        assert!(reversed[5000].abs() > reversed[200].abs() * 10.0);
        fwd.trigger(sound, 0.1, 1.0, 0.0, DrumContext::default());
        for _ in 0..30 {
            fwd.tick(3600.0);
        }
        fwd.choke_drums();
        fwd.trigger(Sound::Drum(Drum::Oh), 0.2, 1.0, 0.0, DrumContext::default());
        for _ in 0..180 {
            fwd.tick(3600.0);
        }
        assert_eq!(fwd.drums.len(), 1);
        assert_eq!(fwd.drums[0].kind, Drum::Oh);
    }

    #[test]
    fn click_tokens_are_short_and_micro_panned() {
        let mut synth = Synth::new(Instrument::MicroClick, Tone::default(), 48_000.0, 73);
        assert!(!Instrument::MicroClick.accepts(Sound::Drum(Drum::Bd)));
        for kind in [Drum::Click, Drum::Tick, Drum::Zap, Drum::Pop] {
            synth.trigger(Sound::Drum(kind), 0.2, 1.0, 0.0, DrumContext::default());
            assert!((0..35)
                .map(|_| synth.tick(3600.0))
                .any(|s| s.peak() > 0.002 && s.l != s.r));
            for _ in 0..50 {
                synth.tick(3600.0);
            }
            assert_eq!(synth.tick(3600.0).peak(), 0.0);
        }
    }

    #[test]
    fn hat_timbre_changes_oscillator_rate_and_envelope_length() {
        let sr = 24_000.0;
        let hat = || {
            DrumVoice::new(
                Drum::Ch,
                1.0,
                sr,
                42,
                DrumSettings::default(),
                DrumContext::default(),
            )
        };
        let mut plain = hat();
        let mut varied = hat().with_timbre(
            Timbre {
                pitch_offset: 0.25,
                drum_decay: 0.5,
                ..Timbre::default()
            },
            42,
        );
        plain.tick(sr);
        varied.tick(sr);
        assert!((varied.phases[0] / plain.phases[0] - 1.25).abs() < 1e-6);
        for _ in 1..4800 {
            plain.tick(sr);
            varied.tick(sr);
        }
        assert!(plain.tick(sr).is_none());
        assert!(varied.tick(sr).is_some());
    }

    #[test]
    fn kick_shortens_only_under_sub_and_hats_pan_apart() {
        let sr = 24_000.0;
        let settings = DrumSettings {
            closed_hat_pan: -0.15,
            open_hat_pan: 0.15,
            ..Default::default()
        };
        let mut solo = DrumVoice::new(Drum::Bd, 1.0, sr, 9, settings, DrumContext::default());
        let mut tight = DrumVoice::new(
            Drum::Bd,
            1.0,
            sr,
            9,
            settings,
            DrumContext {
                under_sub: true,
                ..Default::default()
            },
        );
        assert_eq!(
            solo.tick(sr).unwrap().peak(),
            tight.tick(sr).unwrap().peak()
        );
        let late = |voice: &mut DrumVoice| {
            (1..3600)
                .filter_map(|i| {
                    let sample = voice.tick(sr).unwrap();
                    (i >= 2880).then_some(sample.l * sample.l)
                })
                .sum::<f32>()
        };
        assert!(late(&mut tight) < late(&mut solo) * 0.07);
        for (kind, left) in [(Drum::Ch, true), (Drum::Oh, false)] {
            let mut voice = DrumVoice::new(kind, 1.0, sr, 9, settings, DrumContext::default());
            voice.tick(sr);
            let sample = voice.tick(sr).unwrap();
            assert_eq!(sample.l.abs() > sample.r.abs(), left);
        }
    }

    #[test]
    fn snare_changes_the_noise_and_sine_pm_only_changes_the_attack() {
        let sr = 24_000.0;
        let standard = DrumSettings::default();
        let mut raw = DrumVoice::new(Drum::Sd, 1.0, sr, 12, standard, DrumContext::default());
        let mut exposed = DrumVoice::new(
            Drum::Sd,
            1.0,
            sr,
            12,
            standard,
            DrumContext {
                exposed_snare: true,
                ..Default::default()
            },
        );
        let mut roll = DrumVoice::new(
            Drum::Sd,
            1.0,
            sr,
            12,
            DrumSettings {
                snare_noise_ms: 60.0,
                ..standard
            },
            DrumContext::default(),
        );
        let energy = |voice: &mut DrumVoice| {
            let mut high = Biquad::new(Filter::HighPass, sr, 2500.0, 0.7);
            (0..2400)
                .map(|_| high.tick(voice.tick(sr).unwrap().l).powi(2))
                .sum::<f32>()
        };
        let reference = energy(&mut raw);
        assert!((energy(&mut exposed) / reference - 0.5).abs() < 0.05);
        assert!(energy(&mut roll) < reference * 0.73);

        let mut pure = Synth::new(Instrument::SoftSine, Tone::default(), sr, 12);
        let mut glass = Synth::new(
            Instrument::SoftSine,
            Tone {
                pm_attack_index: 0.3,
                ..Tone::default()
            },
            sr,
            12,
        );
        for synth in [&mut pure, &mut glass] {
            synth.trigger(Sound::Note(74), 0.4, 1.0, 0.0, DrumContext::default());
        }
        let difference: Vec<_> = (0..3500)
            .map(|_| (pure.tick(3000.0) - glass.tick(3000.0)).peak())
            .collect();
        assert!(difference[..1440].iter().any(|&x| x > 0.01));
        assert!(difference[2400..].iter().all(|&x| x < 1e-5));
    }

    #[test]
    fn note_envelopes_are_latched_at_onset() {
        let sr = 24_000.0;
        let mut synth = Synth::new(Instrument::SoftSine, Tone::default(), sr, 12);
        let trigger = |synth: &mut Synth| {
            synth.trigger(Sound::Note(74), 0.03, 0.8, 0.0, DrumContext::default());
        };
        let envelope = |times| Timbre {
            note_envelope_ms: Some(times),
            ..Timbre::default()
        };
        assert_eq!(synth.tick(3000.0).peak(), 0.0);
        synth.set_timbre(envelope([4.0, 18.0, 35.0]));
        trigger(&mut synth);
        synth.set_timbre(envelope([20.0, 130.0, 450.0]));
        trigger(&mut synth);
        assert_eq!(synth.notes[0].envelope_ms, [4.0, 18.0, 35.0]);
        assert_eq!(synth.notes[1].envelope_ms, [20.0, 130.0, 450.0]);
        synth.set_timbre(Timbre::default());
        for _ in 0..2400 {
            assert!(synth.tick(3000.0).peak().is_finite());
        }
        assert_eq!(synth.notes.len(), 1);
        assert_eq!(synth.notes[0].envelope_ms, [20.0, 130.0, 450.0]);
    }

    #[test]
    fn every_voice_is_finite_audible_and_decays() {
        let drums = [
            Drum::Bd,
            Drum::Sd,
            Drum::Lt,
            Drum::Ht,
            Drum::Ch,
            Drum::Oh,
            Drum::Cy,
            Drum::Cp,
            Drum::Rim,
        ];
        let members = drums
            .into_iter()
            .map(|drum| (Instrument::Tr606, Sound::Drum(drum)))
            .chain(
                [
                    Instrument::SoftSine,
                    Instrument::SubBass,
                    Instrument::AmbientPad,
                ]
                .into_iter()
                .map(|instrument| (instrument, Sound::Note(45))),
            );
        for (instrument, sound) in members {
            let mut synth = Synth::new(instrument, Tone::default(), 24_000.0, 12);
            assert_eq!(synth.tick(3500.0).peak(), 0.0);
            synth.trigger(sound, 0.25, 0.9, 0.0, DrumContext::default());
            let peak = (0..48_000)
                .map(|_| {
                    let sample = synth.tick(3500.0);
                    assert!(sample.l.is_finite() && sample.r.is_finite());
                    if instrument == Instrument::SubBass {
                        assert_eq!(sample.l, sample.r);
                    }
                    sample.peak()
                })
                .fold(0.0_f32, f32::max);
            assert!(peak > 0.01, "{sound:?}: {peak}");
            assert_eq!(synth.tick(3500.0).peak(), 0.0);
        }
    }

    #[test]
    fn closed_hat_chokes_open_hat() {
        let mut synth = Synth::new(Instrument::Tr606, Tone::default(), 24_000.0, 12);
        synth.trigger(Sound::Drum(Drum::Oh), 0.1, 1.0, 0.0, DrumContext::default());
        for _ in 0..240 {
            synth.tick(3500.0);
        }
        synth.trigger(
            Sound::Drum(Drum::Ch),
            0.1,
            0.0,
            0.01,
            DrumContext::default(),
        );
        for _ in 0..180 {
            synth.tick(3500.0);
        }
        assert_eq!(synth.tick(3500.0).peak(), 0.0);
    }
}
