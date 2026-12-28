pub mod analysis;

use std::collections::VecDeque;

use serde::Deserialize;

use crate::fx::{
    db_gain, tape, AnalogSettings, AnalogWarmth, Biquad, Comb, CombSettings, Filter, MotionFilter,
    MotionFilterSettings, ParallelSettings, ParallelWarmth, Stereo, StereoFilter, Vocoder,
    VocoderSettings,
};
use analysis::{loudness, Analysis, TruePeak};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ChannelSettings {
    pub gain_db: f32,
    pub pan: f32,
    pub hpf_hz: f32,
    pub eq_hz: f32,
    pub eq_db: f32,
    pub low_shelf_db: f32,
    pub high_shelf_db: f32,
    pub reverb_send: f32,
    pub delay_send: f32,
    pub duck: f32,
    pub room_send: f32,
    pub sidechain: Option<SidechainSettings>,
    pub bass_harmonics_db: Option<f32>,
    pub filter: Option<MotionFilterSettings>,
    pub comb: Option<CombSettings>,
    pub vocoder: Option<VocoderSettings>,
    pub analog: Option<AnalogSettings>,
    pub analog_parallel: Option<ParallelSettings>,
    pub analog_send: f32,
}

impl Default for ChannelSettings {
    fn default() -> Self {
        Self {
            gain_db: -9.0,
            pan: 0.0,
            hpf_hz: 20.0,
            eq_hz: 1000.0,
            eq_db: 0.0,
            low_shelf_db: 0.0,
            high_shelf_db: 0.0,
            reverb_send: 0.0,
            delay_send: 0.0,
            duck: 0.0,
            room_send: 0.0,
            sidechain: None,
            bass_harmonics_db: None,
            filter: None,
            comb: None,
            vocoder: None,
            analog: None,
            analog_parallel: None,
            analog_send: 0.0,
        }
    }
}

impl ChannelSettings {
    pub fn valid(self) -> bool {
        (-60.0..=12.0).contains(&self.gain_db)
            && (-1.0..=1.0).contains(&self.pan)
            && (15.0..=2000.0).contains(&self.hpf_hz)
            && (40.0..=18_000.0).contains(&self.eq_hz)
            && [self.eq_db, self.low_shelf_db, self.high_shelf_db]
                .into_iter()
                .all(|v| (-18.0..=12.0).contains(&v))
            && [
                self.reverb_send,
                self.delay_send,
                self.room_send,
                self.duck,
                self.analog_send,
            ]
            .into_iter()
            .all(|v| (0.0..=1.0).contains(&v))
            && self.sidechain.is_none_or(SidechainSettings::valid)
            && self
                .bass_harmonics_db
                .is_none_or(|db| (-36.0..=-6.0).contains(&db))
            && self.filter.is_none_or(MotionFilterSettings::valid)
            && self.comb.is_none_or(CombSettings::valid)
            && self.vocoder.is_none_or(VocoderSettings::valid)
            && self.analog.is_none_or(AnalogSettings::valid)
            && self.analog_parallel.is_none_or(ParallelSettings::valid)
    }
}

pub struct Channel {
    hpf: StereoFilter,
    eq: Vec<StereoFilter>,
    pan: Stereo,
    duck: f32,
    sidechain: Option<KickDucker>,
    bass_harmonics: Option<BassHarmonics>,
    filter: Option<MotionFilter>,
    comb: Option<Comb>,
    vocoder: Option<Vocoder>,
    analog: Option<AnalogWarmth>,
    analog_parallel: Option<ParallelWarmth>,
}

pub struct ChannelMotion {
    pub filter_hz: f32,
    pub resonance: f32,
    pub comb_delay_ms: f32,
    pub comb_wet: f32,
    pub vocoder_release_ms: f32,
    pub vocoder_wet: f32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SidechainSettings {
    pub depth_db: f32,
    pub attack_ms: f32,
    pub hold_ms: f32,
    pub recovery_ms: f32,
}

impl Default for SidechainSettings {
    fn default() -> Self {
        Self {
            depth_db: 3.0,
            attack_ms: 2.0,
            hold_ms: 40.0,
            recovery_ms: 100.0,
        }
    }
}

impl SidechainSettings {
    pub fn valid(self) -> bool {
        (0.0..=18.0).contains(&self.depth_db)
            && (0.1..=100.0).contains(&self.attack_ms)
            && (0.0..=500.0).contains(&self.hold_ms)
            && (1.0..=1000.0).contains(&self.recovery_ms)
    }
}

pub struct KickDucker {
    depth: f32,
    attack: usize,
    hold: usize,
    recovery: usize,
    age: usize,
    from: f32,
    amount: f32,
}

impl KickDucker {
    pub fn new(sr: f32, settings: SidechainSettings) -> Self {
        let frames = |ms: f32| (ms * 0.001 * sr).round() as usize;
        let attack = frames(settings.attack_ms).max(1);
        let hold = frames(settings.hold_ms);
        let recovery = frames(settings.recovery_ms).max(1);
        Self {
            depth: settings.depth_db,
            attack,
            hold,
            recovery,
            age: attack + hold + recovery,
            from: 0.0,
            amount: 0.0,
        }
    }

    pub fn tick(&mut self, kick: bool) -> f32 {
        if kick {
            self.age = 0;
            self.from = self.amount;
        }
        let end_hold = self.attack + self.hold;
        self.amount = if self.age < self.attack {
            self.from + (1.0 - self.from) * self.age as f32 / self.attack as f32
        } else if self.age < end_hold {
            1.0
        } else if self.age < end_hold + self.recovery {
            let left = 1.0 - (self.age - end_hold) as f32 / self.recovery as f32;
            left * left
        } else {
            self.amount = 0.0;
            return 1.0;
        };
        self.age += 1;
        db_gain(-self.amount * self.depth)
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompressorSettings {
    threshold_db: f32,
    ratio: f32,
    attack_ms: f32,
    release_ms: f32,
}

impl CompressorSettings {
    pub fn valid(self) -> bool {
        (-60.0..=0.0).contains(&self.threshold_db)
            && (1.0..=20.0).contains(&self.ratio)
            && (0.1..=100.0).contains(&self.attack_ms)
            && (1.0..=1000.0).contains(&self.release_ms)
    }
}

pub struct StereoCompressor {
    threshold: f32,
    exponent: f32,
    attack: f32,
    release: f32,
    detector: f32,
    gain: f32,
}

impl StereoCompressor {
    pub fn new(sr: f32, settings: CompressorSettings) -> Self {
        Self::with_response(
            sr,
            settings.threshold_db,
            1.0 - 1.0 / settings.ratio,
            settings.attack_ms,
            settings.release_ms,
        )
    }

    fn with_response(
        sr: f32,
        threshold_db: f32,
        exponent: f32,
        attack_ms: f32,
        release_ms: f32,
    ) -> Self {
        let coefficient = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * sr)).exp();
        Self {
            threshold: db_gain(threshold_db),
            exponent,
            attack: coefficient(attack_ms),
            release: coefficient(release_ms),
            detector: 0.0,
            gain: 1.0,
        }
    }

    pub fn tick(&mut self, input: Stereo) -> Stereo {
        let peak = input.peak();
        self.detector += (peak - self.detector)
            * if peak > self.detector {
                self.attack
            } else {
                self.release
            };
        let target = if self.detector > self.threshold {
            (self.threshold / self.detector).powf(self.exponent)
        } else {
            1.0
        };
        self.gain += (target - self.gain)
            * if target < self.gain {
                self.attack
            } else {
                self.release
            };
        input * self.gain
    }
}

struct BassHarmonics {
    hp: [Biquad; 2],
    lp: Biquad,
    dry_power: f32,
    wet_power: f32,
    smoothing: f32,
    blend: f32,
}

impl BassHarmonics {
    fn new(sr: f32, db: f32) -> Self {
        Self {
            hp: [Biquad::new(Filter::HighPass, sr, 180.0, 0.707); 2],
            lp: Biquad::new(Filter::LowPass, sr, 700.0, 0.707),
            dry_power: 0.0,
            wet_power: 0.0,
            smoothing: 1.0 - (-1.0 / (0.13 * sr)).exp(),
            blend: db_gain(db),
        }
    }

    fn tick(&mut self, input: f32) -> f32 {
        let biased = (input * 7.0 + 0.48).tanh() - 0.48_f32.tanh();
        let wet = self.hp[0].tick(biased);
        let wet = self.lp.tick(self.hp[1].tick(wet));
        self.dry_power += (input * input - self.dry_power) * self.smoothing;
        self.wet_power += (wet * wet - self.wet_power) * self.smoothing;
        wet * self.blend * (self.dry_power / self.wet_power.max(1e-9)).sqrt().min(5.0)
    }
}

impl Channel {
    pub fn new(sr: f32, settings: ChannelSettings, seed: u64) -> Self {
        let hpf = StereoFilter::new(Filter::HighPass, sr, settings.hpf_hz, 0.707);
        let eq = [
            (
                Filter::Peaking(settings.eq_db),
                settings.eq_hz,
                settings.eq_db,
            ),
            (
                Filter::LowShelf(settings.low_shelf_db),
                180.0,
                settings.low_shelf_db,
            ),
            (
                Filter::HighShelf(settings.high_shelf_db),
                4600.0,
                settings.high_shelf_db,
            ),
        ]
        .into_iter()
        .filter(|&(_, _, gain)| gain != 0.0)
        .map(|(kind, hz, _)| StereoFilter::new(kind, sr, hz, 0.707))
        .collect();
        let angle = settings.pan * std::f32::consts::FRAC_PI_4;
        let pan = Stereo::new(angle.cos() - angle.sin(), angle.cos() + angle.sin());
        Self {
            hpf,
            eq,
            pan,
            duck: settings.duck,
            sidechain: settings.sidechain.map(|x| KickDucker::new(sr, x)),
            bass_harmonics: settings
                .bass_harmonics_db
                .map(|db| BassHarmonics::new(sr, db)),
            filter: settings.filter.map(|filter| MotionFilter::new(sr, filter)),
            comb: settings.comb.map(|comb| Comb::new(sr, comb)),
            vocoder: settings
                .vocoder
                .map(|vocoder| Vocoder::new(sr, vocoder, seed)),
            analog: settings
                .analog
                .map(|analog| AnalogWarmth::new(sr, analog, seed)),
            analog_parallel: settings
                .analog_parallel
                .map(|parallel| ParallelWarmth::new(sr, parallel, seed ^ 1)),
        }
    }

    pub fn tick(
        &mut self,
        input: Stereo,
        gain: f32,
        kick: f32,
        kick_onset: bool,
        motion: ChannelMotion,
    ) -> Stereo {
        let mut input = self.hpf.tick(input);
        for filter in &mut self.eq {
            input = filter.tick(input);
        }
        if let Some(harmonics) = &mut self.bass_harmonics {
            input += Stereo::mono(harmonics.tick((input.l + input.r) * 0.5));
        }
        if let Some(filter) = &mut self.filter {
            input = filter.tick(input, motion.filter_hz, motion.resonance);
        }
        if let Some(comb) = &mut self.comb {
            input = comb.tick(input, motion.comb_delay_ms, motion.comb_wet);
        }
        if let Some(vocoder) = &mut self.vocoder {
            input = vocoder.tick(input, motion.vocoder_release_ms, motion.vocoder_wet);
        }
        let parallel = self
            .analog_parallel
            .as_mut()
            .map(|branch| branch.tick(input));
        if let Some(analog) = &mut self.analog {
            input = analog.tick(input);
        }
        if let Some(parallel) = parallel {
            input += parallel;
        }
        let gain = gain
            * self
                .sidechain
                .as_mut()
                .map_or(1.0 - self.duck * kick, |duck| duck.tick(kick_onset));
        Stereo::new(input.l * self.pan.l, input.r * self.pan.r) * gain
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MasterSettings {
    pub target_lufs: f32,
    pub ceiling_dbtp: f32,
    pub glue: f32,
    pub tape: f32,
    pub analog: Option<AnalogSettings>,
}

impl Default for MasterSettings {
    fn default() -> Self {
        Self {
            target_lufs: -14.0,
            ceiling_dbtp: -1.5,
            glue: 0.45,
            tape: 0.17,
            analog: None,
        }
    }
}

impl MasterSettings {
    pub fn valid(self) -> bool {
        (-30.0..=-6.0).contains(&self.target_lufs)
            && (-8.0..=-1.0).contains(&self.ceiling_dbtp)
            && (0.0..=1.0).contains(&self.glue)
            && (0.0..=1.0).contains(&self.tape)
            && self.analog.is_none_or(AnalogSettings::valid)
    }
}

fn bus(audio: &mut [Stereo], sr: u32, settings: MasterSettings, seed: u64) {
    let sr = sr as f32;
    let mut analog = settings
        .analog
        .map(|settings| AnalogWarmth::new(sr, settings, seed));
    let mut side_high = [Biquad::new(Filter::HighPass, sr, 120.0, 0.707); 2];
    let mut compressor =
        StereoCompressor::with_response(sr, -19.0, 0.55 * settings.glue, 12.0, 120.0);
    let last = audio.len().saturating_sub(1);
    for (i, sample) in audio.iter_mut().enumerate() {
        let warmed = analog.as_mut().map_or(*sample, |stage| stage.tick(*sample));
        let mid = (warmed.l + warmed.r) * 0.5;
        let side = side_high[0].tick((warmed.l - warmed.r) * 0.5);
        let side = side_high[1].tick(side);
        let signal = compressor.tick(Stereo::new(mid + side, mid - side));
        *sample = if analog.is_some() {
            signal * ((last - i) as f32 / (sr * 0.045)).min(1.0)
        } else {
            tape(signal, settings.tape)
        };
    }
}

pub fn limit(audio: &mut [Stereo], sr: u32, ceiling_db: f32, input_gain: f32) {
    let ceiling = db_gain(ceiling_db - 0.08);
    let ahead = (sr as usize / 200).max(1);
    let release = 1.0 - (-1.0 / (0.092 * sr as f32)).exp();
    let mut gain = 1.0_f32;
    let interpolator = TruePeak::new();
    let mut maxes = VecDeque::<(usize, f32)>::new();
    let mut gains = Vec::with_capacity(audio.len());
    let mut next = 0;
    for i in 0..audio.len() {
        while maxes.front().is_some_and(|&(index, _)| index < i) {
            maxes.pop_front();
        }
        while next < audio.len() && next <= i + ahead {
            let peak = interpolator.at(audio, next) * input_gain;
            while maxes.back().is_some_and(|&(_, x)| x <= peak) {
                maxes.pop_back();
            }
            maxes.push_back((next, peak));
            next += 1;
        }
        let peak = maxes.front().map_or(0.0, |&(_, x)| x);
        let target = (ceiling / peak.max(ceiling)).min(1.0);
        gain = if target < gain {
            target
        } else {
            gain + (target - gain) * release
        };
        gains.push(gain * input_gain);
    }
    for (sample, gain) in audio.iter_mut().zip(gains) {
        *sample = *sample * gain;
    }
    let peak = (0..audio.len())
        .map(|i| interpolator.at(audio, i))
        .fold(0.0, f32::max);
    if peak > ceiling {
        let correction = ceiling / peak;
        for sample in audio {
            *sample = *sample * correction;
        }
    }
}

pub fn master(audio: &mut [Stereo], sr: u32, settings: MasterSettings, seed: u64) -> Analysis {
    bus(audio, sr, settings, seed);
    let initial = loudness(audio, sr);
    let gain = if initial.is_finite() {
        db_gain((settings.target_lufs - initial as f32).clamp(-40.0, 36.0))
    } else {
        1.0
    };
    limit(audio, sr, settings.ceiling_dbtp, gain);
    Analysis::measure(audio, sr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressor_preserves_silence_and_stereo_balance_and_recovers() {
        let settings = CompressorSettings {
            threshold_db: -20.0,
            ratio: 2.0,
            attack_ms: 4.0,
            release_ms: 50.0,
        };
        assert!(settings.valid());
        assert!(!CompressorSettings {
            ratio: 0.5,
            ..settings
        }
        .valid());
        let mut bus = StereoCompressor::new(1000.0, settings);
        assert_eq!(bus.tick(Stereo::default()).peak(), 0.0);
        let hit = Stereo::new(0.4, 0.2);
        assert_eq!(bus.tick(hit).l, hit.l);
        for _ in 0..100 {
            bus.tick(hit);
        }
        let held = bus.tick(hit);
        assert!((held.l - 0.2).abs() < 0.002);
        assert_eq!(held.l, 2.0 * held.r);
        for _ in 0..500 {
            bus.tick(Stereo::default());
        }
        assert!((bus.tick(hit).l - hit.l).abs() < 0.002);
    }

    #[test]
    fn kick_envelope_attacks_holds_recovers_and_retriggers() {
        let mut duck = KickDucker::new(1000.0, SidechainSettings::default());
        assert_eq!(duck.tick(false), 1.0);
        assert_eq!(duck.tick(true), 1.0);
        assert!((duck.tick(false) - db_gain(-1.5)).abs() < 1e-6);
        for _ in 0..41 {
            assert!((duck.tick(false) - db_gain(-3.0)).abs() < 1e-6);
        }
        for _ in 0..99 {
            duck.tick(false);
        }
        assert_eq!(duck.tick(false), 1.0);
        assert_eq!(duck.tick(true), 1.0);
    }

    #[test]
    fn parallel_bass_harmonics_blend_at_the_requested_rms() {
        let sr = 24_000.0;
        let mut exciter = BassHarmonics::new(sr, -16.0);
        assert_eq!(exciter.tick(0.0), 0.0);
        let mut dry = 0.0;
        let mut wet = 0.0;
        for i in 0..48_000 {
            let sample = 0.3 * (std::f32::consts::TAU * 55.0 * i as f32 / sr).sin();
            let side = exciter.tick(sample);
            if i >= 24_000 {
                dry += sample * sample;
                wet += side * side;
            }
        }
        let level = 10.0 * (wet / dry).log10();
        assert!((level + 16.0).abs() < 0.3, "{level}");
    }

    #[test]
    fn limiter_catches_intersample_peak_and_lookahead_transients() {
        let mut input: Vec<_> = (0..8000)
            .map(|i| {
                let wave = (std::f32::consts::FRAC_PI_2 * (i % 4) as f32
                    + std::f32::consts::FRAC_PI_4)
                    .sin();
                Stereo::new(wave, -wave * 0.9)
            })
            .collect();
        input[3000].l = 4.0;
        let input_metrics = Analysis::measure(&input, 48_000);
        assert!(input_metrics.peak_dbfs > 10.0);
        let mut tone = input[100..1000].to_vec();
        let metrics = Analysis::measure(&tone, 48_000);
        assert!(metrics.true_peak_dbtp > metrics.peak_dbfs + 2.0);
        limit(&mut tone, 48_000, -1.0, 1.0);
        limit(&mut input, 48_000, -1.0, 1.0);
        for output in [&input, &tone] {
            let metrics = Analysis::measure(output, 48_000);
            assert!(metrics.true_peak_dbtp <= -1.0, "{metrics:?}");
            assert!(metrics.peak_dbfs > -12.0);
        }
    }
}
