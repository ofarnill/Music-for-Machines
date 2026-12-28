use serde::Deserialize;

use super::{DelayLine, Stereo};

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    #[default]
    Lowpass,
    Bandpass,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MotionFilterSettings {
    mode: Mode,
    pub cutoff_hz: f32,
    pub resonance: f32,
}

impl Default for MotionFilterSettings {
    fn default() -> Self {
        Self {
            mode: Mode::Lowpass,
            cutoff_hz: 6000.0,
            resonance: 0.707,
        }
    }
}

impl MotionFilterSettings {
    pub fn valid(self) -> bool {
        (20.0..=20000.0).contains(&self.cutoff_hz) && (0.5..=4.0).contains(&self.resonance)
    }
}

pub struct MotionFilter {
    mode: Mode,
    rate: f32,
    integrators: [Stereo; 2],
}

impl MotionFilter {
    pub fn new(rate: f32, settings: MotionFilterSettings) -> Self {
        Self {
            mode: settings.mode,
            rate,
            integrators: [Stereo::default(); 2],
        }
    }

    pub fn tick(&mut self, input: Stereo, hz: f32, q: f32) -> Stereo {
        let g = (std::f32::consts::PI * (hz / self.rate).min(0.45)).tan();
        let d = q.recip();
        let [z1, z2] = self.integrators;
        let band = (z1 + (input - z2) * g) * (1.0 + g * (g + d)).recip();
        let low = z2 + band * g;
        self.integrators = [band * 2.0 - z1, low * 2.0 - z2];
        match self.mode {
            Mode::Lowpass => low,
            Mode::Bandpass => band * d,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CombSettings {
    pub delay_ms: f32,
    feedback: f32,
    feedforward: f32,
    damping_hz: f32,
    stereo_spread: f32,
    pub wet: f32,
}

impl Default for CombSettings {
    fn default() -> Self {
        Self {
            delay_ms: 4.0,
            feedback: 0.43,
            feedforward: 0.7,
            damping_hz: 4700.0,
            stereo_spread: 0.12,
            wet: 0.0,
        }
    }
}

impl CombSettings {
    pub const MIN_MS: f32 = 0.25;
    pub const MAX_MS: f32 = 36.0;

    pub fn valid(self) -> bool {
        (Self::MIN_MS..=Self::MAX_MS).contains(&self.delay_ms)
            && (-0.86..=0.86).contains(&self.feedback)
            && (-1.0..=1.0).contains(&self.feedforward)
            && (100.0..=18000.0).contains(&self.damping_hz)
            && (0.0..=0.5).contains(&self.stereo_spread)
            && (0.0..=1.0).contains(&self.wet)
    }
}

pub struct Comb {
    lines: [DelayLine; 2],
    damped: Stereo,
    damping: f32,
    frames_per_ms: f32,
    settings: CombSettings,
}

impl Comb {
    pub fn new(rate: f32, settings: CombSettings) -> Self {
        let frames_per_ms = rate * 0.001;
        let capacity = (CombSettings::MAX_MS * frames_per_ms * (1.0 + settings.stereo_spread))
            .ceil() as usize
            + 2;
        Self {
            lines: std::array::from_fn(|_| DelayLine::new(capacity)),
            damped: Stereo::default(),
            damping: 1.0 - (-std::f32::consts::TAU * settings.damping_hz / rate).exp(),
            frames_per_ms,
            settings,
        }
    }

    pub fn tick(&mut self, input: Stereo, delay_ms: f32, wet: f32) -> Stereo {
        let delay = delay_ms * self.frames_per_ms;
        let spread = delay * self.settings.stereo_spread;
        let tap = Stereo::new(
            self.lines[0].read(delay - spread),
            self.lines[1].read(delay + spread),
        );
        self.damped += (tap - self.damped) * self.damping;
        let recirculate = input + self.damped * self.settings.feedback;
        self.lines[0].push(recirculate.l);
        self.lines[1].push(recirculate.r);
        input + tap * (self.settings.feedforward * wet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comb_moves_taps_and_decays_with_feedback() {
        let settings = CombSettings {
            stereo_spread: 0.25,
            ..Default::default()
        };
        assert!(settings.valid());
        assert!(!CombSettings {
            feedback: 1.0,
            ..settings
        }
        .valid());
        let first_taps = |delay_ms| {
            let mut comb = Comb::new(24000.0, settings);
            assert_eq!(comb.tick(Stereo::default(), delay_ms, 1.0).peak(), 0.0);
            assert_eq!(comb.tick(Stereo::mono(1.0), delay_ms, 0.0).l, 1.0);
            let response: Vec<_> = (1..4000)
                .map(|i| {
                    let sample = comb.tick(Stereo::default(), delay_ms, 1.0);
                    assert!(sample.peak().is_finite());
                    if i > 3500 {
                        assert!(sample.peak() < 0.001);
                    }
                    sample
                })
                .collect();
            assert!(response.iter().skip(200).any(|x| x.peak() > 0.01));
            (
                1 + response.iter().position(|x| x.l.abs() > 0.1).unwrap(),
                1 + response.iter().position(|x| x.r.abs() > 0.1).unwrap(),
            )
        };
        assert_eq!(first_taps(4.0), (72, 120));
        assert_eq!(first_taps(6.0), (108, 180));
    }

    #[test]
    fn moving_filter_changes_band_focus_without_resetting_state() {
        let settings = MotionFilterSettings {
            mode: Mode::Bandpass,
            ..Default::default()
        };
        let mut filter = MotionFilter::new(24000.0, settings);
        let mut levels = [0.0; 2];
        for frame in 0..4800 {
            let cutoff = 400.0 + (frame as f32 / 2400.0).min(1.0) * 4400.0;
            let input = (std::f32::consts::TAU * 400.0 * frame as f32 / 24000.0).sin();
            let sample = filter.tick(Stereo::mono(input), cutoff, 2.0);
            assert!(sample.peak().is_finite());
            if (16..240).contains(&frame) {
                levels[0] += sample.l.powi(2);
            }
            if frame >= 4576 {
                levels[1] += sample.l.powi(2);
            }
        }
        assert!(levels[0] > levels[1] * 5.0, "{levels:?}");
    }
}
