use serde::Deserialize;

use crate::fx::{modulation::Curve, CombSettings, VocoderSettings};
use crate::mix::{ChannelMotion, ChannelSettings};
use crate::synth::{Timbre, Tone};

macro_rules! parameters {
    ($($parameter:ident => $field:ident: $min:expr, $max:expr, $initial:expr;)+) => {
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
        #[serde(rename_all = "snake_case")]
        pub(super) enum Parameter {
            $($parameter,)+
        }

        impl Parameter {
            fn bounds(self) -> (f32, f32) {
                match self {
                    $(Self::$parameter => ($min, $max),)+
                }
            }
        }

        #[derive(Clone, Copy)]
        pub(super) struct Point {
            $(pub $field: f32,)+
        }

        impl Point {
            pub fn new(tone: Tone, channel: ChannelSettings) -> Self {
                Self::init((tone, channel))
            }

            fn init(input: (Tone, ChannelSettings)) -> Self {
                Self {
                    $($field: ($initial)(input),)+
                }
            }

            pub fn set(&mut self, parameter: Parameter, value: f32) {
                *self.slot(parameter) = value;
            }

            fn slot(&mut self, parameter: Parameter) -> &mut f32 {
                match parameter {
                    $(Parameter::$parameter => &mut self.$field,)+
                }
            }

            pub fn toward(self, target: Self, progress: f32) -> Self {
                Self {
                    $($field: self.$field + (target.$field - self.$field) * progress,)+
                }
            }

            fn clamp(&mut self) {
                $(self.$field = self.$field.clamp($min, $max);)+
            }
        }
    }
}

parameters! {
    CutoffHz => cutoff: 20.0, 20_000.0, |(tone, _): (Tone, ChannelSettings)| tone.cutoff_hz;
    AttackMs => attack_ms: 1.0, 5000.0, |(tone, _): (Tone, ChannelSettings)| tone.attack_ms;
    DecayMs => decay_ms: 1.0, 10_000.0, |(tone, _): (Tone, ChannelSettings)| tone.decay_ms;
    ReleaseMs => release_ms: 1.0, 10_000.0, |(tone, _): (Tone, ChannelSettings)| tone.release_ms;
    ReverbSend => reverb: 0.0, 1.0, |(_, channel): (Tone, ChannelSettings)| channel.reverb_send;
    GainDb => gain: -60.0, 12.0, |(_, channel): (Tone, ChannelSettings)| channel.gain_db;
    DelaySend => delay: 0.0, 1.0, |(_, channel): (Tone, ChannelSettings)| channel.delay_send;
    RoomSend => room: 0.0, 1.0, |(_, channel): (Tone, ChannelSettings)| channel.room_send;
    Warmth => warmth: -1.0, 2.0, |_| 0.0;
    PmIndex => pm_index: 0.0, 0.8, |_| 0.0;
    Detune => detune: 0.0, 0.018, |_| 0.0;
    DrumDecay => drum_decay: -0.65, 1.5, |_| 0.0;
    DrumTone => drum_tone: -1.0, 1.0, |_| 0.0;
    PitchSemitones => pitch_semitones: -12.0, 12.0, |_| 0.0;
    Velocity => velocity: -0.75, 1.0, |_| 0.0;
    FilterHz => filter_hz: 20.0, 20_000.0, |(_, channel): (Tone, ChannelSettings)| channel.filter.unwrap_or_default().cutoff_hz;
    Resonance => resonance: 0.5, 4.0, |(_, channel): (Tone, ChannelSettings)| channel.filter.unwrap_or_default().resonance;
    CombDelayMs => comb_delay_ms: CombSettings::MIN_MS, CombSettings::MAX_MS, |(_, channel): (Tone, ChannelSettings)| channel.comb.unwrap_or_default().delay_ms;
    CombWet => comb_wet: 0.0, 1.0, |(_, channel): (Tone, ChannelSettings)| channel.comb.unwrap_or_default().wet;
    VocoderReleaseMs => vocoder_release_ms: VocoderSettings::MIN_RELEASE_MS, VocoderSettings::MAX_RELEASE_MS, |(_, channel): (Tone, ChannelSettings)| channel.vocoder.unwrap_or_default().release_ms;
    VocoderWet => vocoder_wet: 0.0, 1.0, |(_, channel): (Tone, ChannelSettings)| channel.vocoder.unwrap_or_default().wet;
}

impl Parameter {
    pub fn accepts(self, value: f32, channel: ChannelSettings) -> bool {
        let (min, max) = self.bounds();
        self.available(channel) && (min..=max).contains(&value)
    }

    fn available(self, channel: ChannelSettings) -> bool {
        match self {
            Self::FilterHz | Self::Resonance => channel.filter.is_some(),
            Self::CombDelayMs | Self::CombWet => channel.comb.is_some(),
            Self::VocoderReleaseMs | Self::VocoderWet => channel.vocoder.is_some(),
            _ => true,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Modulation {
    target: Parameter,
    curve: Curve,
}

impl Modulation {
    pub fn valid(&self, channel: ChannelSettings) -> bool {
        let (min, max) = self.target.bounds();
        self.target.available(channel) && self.curve.valid(max - min)
    }
}

impl Point {
    pub fn modulated(mut self, sources: &[Modulation], bar: f64, seed: u64) -> Self {
        for (i, source) in sources.iter().enumerate() {
            let seed = seed.wrapping_add((i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            *self.slot(source.target) += source.curve.at(bar, seed);
        }
        self.clamp();
        self
    }

    pub fn timbre(self) -> Timbre {
        Timbre {
            warmth: self.warmth,
            pm_index: self.pm_index,
            detune: self.detune,
            drum_decay: self.drum_decay,
            drum_tone: self.drum_tone,
            pitch_offset: (self.pitch_semitones / 12.0).exp2() - 1.0,
            note_envelope_ms: Some([self.attack_ms, self.decay_ms, self.release_ms]),
        }
    }

    pub fn channel(self) -> ChannelMotion {
        ChannelMotion {
            filter_hz: self.filter_hz,
            resonance: self.resonance,
            comb_delay_ms: self.comb_delay_ms,
            comb_wet: self.comb_wet,
            vocoder_release_ms: self.vocoder_release_ms,
            vocoder_wet: self.vocoder_wet,
        }
    }
}
