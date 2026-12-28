mod export;
pub(crate) mod generate;
mod motion;
mod time;
mod tuning;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::Deserialize;

use crate::fx::{
    album::{
        Lofi, LofiSettings, NoiseBed, NoiseSettings, TunedReverb, TunedSettings, Warble,
        WarbleSettings,
    },
    db_gain,
    modulation::{smooth, Curve},
    spectrogram::{Spectrogram, SpectrogramSettings},
    DelaySettings, DubDelay, Filter, ParallelSettings, ParallelWarmth, Reverb, ReverbSettings,
    Stereo, StereoFilter,
};
use crate::mix::{
    analysis::Analysis, master, Channel, ChannelSettings, CompressorSettings, KickDucker,
    MasterSettings, SidechainSettings, StereoCompressor,
};
use crate::strudel::{Drum, Pattern, Sound, Transform};
use crate::synth::{Articulation, DrumContext, DrumSettings, Instrument, Synth, Tone};

use self::generate::{Form, Generator};
use self::motion::{Modulation, Parameter, Point};
use self::time::Tempo;
use self::tuning::{Preset, Ratio, TuningTable};

#[derive(Debug)]
pub struct SongError(String);

impl fmt::Display for SongError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SongError {}

type Result<T> = std::result::Result<T, SongError>;

fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(SongError(message.into()))
}

pub(crate) fn inline_scala(text: String, directory: &Path) -> Result<String> {
    let mut score: toml::Value = toml::from_str(&text).map_err(|e| SongError(e.to_string()))?;
    let Some(meta) = score.get_mut("meta").and_then(toml::Value::as_table_mut) else {
        return Ok(text);
    };
    let Some(path) = meta.get("tuning_scl").and_then(toml::Value::as_str) else {
        return Ok(text);
    };
    if meta.contains_key("tuning_ratios") {
        return invalid("choose tuning_ratios or tuning_scl, not both");
    }
    let scala = std::fs::read_to_string(directory.join(path))
        .map_err(|e| SongError(format!("cannot read Scala file {path}: {e}")))?;
    let ratios = tuning::scala(&scala).ok_or_else(|| SongError("invalid Scala scale".into()))?;
    meta.remove("tuning_scl");
    meta.insert(
        "tuning_ratios".into(),
        toml::Value::try_from(ratios).map_err(|e| SongError(e.to_string()))?,
    );
    toml::to_string_pretty(&score).map_err(|e| SongError(e.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    meta: Meta,
    #[serde(default)]
    groove: Groove,
    tracks: BTreeMap<String, Track>,
    arrangement: Arrangement,
    #[serde(default)]
    mix: Mix,
    #[serde(default)]
    master: MasterSettings,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub title: String,
    pub bpm: f32,
    #[serde(default = "default_beats")]
    pub beats_per_cycle: f64,
    #[serde(default)]
    master_detune_cents: f64,
    #[serde(default)]
    tuning: Preset,
    tuning_root: Option<String>,
    tuning_ratios: Option<Vec<Ratio>>,
    tuning_scl: Option<String>,
    #[serde(default = "default_sr")]
    pub sample_rate: u32,
    #[serde(default)]
    pub seed: u64,
    #[serde(default = "default_tail")]
    pub tail_seconds: f32,
}

fn default_beats() -> f64 {
    4.0
}

fn default_sr() -> u32 {
    48_000
}
fn default_tail() -> f32 {
    4.0
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Groove {
    transforms: Vec<Transform>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    instrument: Instrument,
    #[serde(default)]
    pattern: String,
    generate: Option<Generator>,
    form: Option<Form>,
    #[serde(default)]
    transforms: Vec<Transform>,
    #[serde(default)]
    tone: Tone,
    #[serde(default)]
    drums: DrumSettings,
    #[serde(default)]
    straight: bool,
    #[serde(default)]
    linear_choke: bool,
    #[serde(default)]
    reverse: bool,
    #[serde(default)]
    retrigger: Retrigger,
    tape_warble: Option<WarbleSettings>,
    lofi: Option<LofiSettings>,
    #[serde(default)]
    tuned_send: f32,
    #[serde(default)]
    wet_only: bool,
    #[serde(default)]
    snare_collision: SnareCollision,
    #[serde(default)]
    modulation: Vec<Modulation>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Retrigger {
    bounce_ratio: f64,
    end_velocity: f32,
    end_pitch_cents: f32,
}

impl Default for Retrigger {
    fn default() -> Self {
        Self {
            bounce_ratio: 0.84,
            end_velocity: 0.45,
            end_pitch_cents: 0.0,
        }
    }
}

impl Retrigger {
    fn valid(self) -> bool {
        (0.75..=0.92).contains(&self.bounce_ratio)
            && (0.0..=2.0).contains(&self.end_velocity)
            && (-2400.0..=2400.0).contains(&self.end_pitch_cents)
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SnareCollision {
    #[default]
    Keep,
    Halve,
    Skip,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arrangement {
    sections: Vec<Section>,
    #[serde(default)]
    cues: Vec<Cue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    bar: u32,
    beat: f64,
    track: String,
    token: String,
    velocity: f32,
    #[serde(default)]
    offset_ms: f64,
    #[serde(default = "default_gate")]
    gate_beats: f64,
    #[serde(default)]
    delay_throw: f32,
    reverse: Option<bool>,
    #[serde(default)]
    accent: bool,
    #[serde(default)]
    slide: bool,
}

fn default_gate() -> f64 {
    0.25
}

struct ScoreCue {
    track: usize,
    token: String,
    sound: Sound,
    start_cycle: f64,
    gate_end_cycle: f64,
    gate_cycles: f64,
    velocity: f32,
    delay_throw: f32,
    articulation: Articulation,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    name: String,
    cycles: u32,
    bpm_end: Option<f32>,
    reverse: Option<bool>,
    tracks: Vec<String>,
    tuned_chord: Option<Vec<String>>,
    #[serde(default)]
    patterns: BTreeMap<String, String>,
    #[serde(default)]
    fill: Option<Fill>,
    #[serde(default)]
    automation: BTreeMap<String, BTreeMap<Parameter, f32>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fill {
    cycles: u32,
    patterns: BTreeMap<String, String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Mix {
    delay: DelaySettings,
    reverb: ReverbSettings,
    tracks: BTreeMap<String, ChannelSettings>,
    room: Option<RoomSettings>,
    delay_reverb: Option<ReverbSettings>,
    delay_feedback_lfo: Option<Curve>,
    delay_wow_lfo: Option<Curve>,
    analog_return: Option<AnalogReturnSettings>,
    return_sidechain: Option<SidechainSettings>,
    drum_compressor: Option<CompressorSettings>,
    synth_compressor: Option<CompressorSettings>,
    tape_warble: Option<WarbleSettings>,
    noise_bed: Option<NoiseSettings>,
    lofi: Option<LofiSettings>,
    tuned_reverb: Option<TunedSettings>,
    tuned_chord_track: Option<String>,
    #[serde(default)]
    spectrogram: Vec<SpectrogramSettings>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnalogReturnSettings {
    delay: DelaySettings,
    color: ParallelSettings,
}

impl AnalogReturnSettings {
    fn valid(self) -> bool {
        self.delay.valid() && self.color.valid()
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RoomSettings {
    highpass_hz: f32,
    pre_delay_ms: f32,
    decay_seconds: f32,
    damping_hz: f32,
    return_gain: f32,
}

impl Default for RoomSettings {
    fn default() -> Self {
        Self {
            highpass_hz: 250.0,
            pre_delay_ms: 20.0,
            decay_seconds: 0.45,
            damping_hz: 3800.0,
            return_gain: 0.62,
        }
    }
}

impl RoomSettings {
    fn reverb(self) -> ReverbSettings {
        ReverbSettings {
            pre_delay_ms: self.pre_delay_ms,
            decay_seconds: self.decay_seconds,
            damping_hz: self.damping_hz,
            return_gain: self.return_gain,
        }
    }

    fn valid(self) -> bool {
        (20.0..=5000.0).contains(&self.highpass_hz) && self.reverb().valid()
    }
}

struct Layer {
    source: String,
    pattern: Pattern,
}

struct ScoreTrack {
    definition: Track,
    base: Layer,
    transforms: Vec<Transform>,
    channel: ChannelSettings,
    seed: u64,
}

struct RenderTrack<'a> {
    score: &'a ScoreTrack,
    synth: Synth,
    channel: Channel,
    controls: (Point, Point),
    echo_throw: f32,
    warble: Option<Warble>,
    lofi: Option<Lofi>,
}

struct ScoreSection {
    definition: Section,
    start: u32,
    tempo: Tempo,
    tuned_chord: Vec<f32>,
    patterns: BTreeMap<String, Layer>,
    fills: BTreeMap<String, Layer>,
    automation: Vec<(Point, Point)>,
}

impl ScoreSection {
    fn pattern<'a>(&'a self, cycle: u32, name: &str, track: &'a ScoreTrack) -> &'a Layer {
        let in_fill = self
            .definition
            .fill
            .as_ref()
            .is_some_and(|fill| cycle >= self.start + self.definition.cycles - fill.cycles);
        in_fill
            .then(|| self.fills.get(name))
            .flatten()
            .or_else(|| self.patterns.get(name))
            .unwrap_or(&track.base)
    }
}

pub struct Song {
    pub meta: Meta,
    tracks: BTreeMap<String, ScoreTrack>,
    sections: Vec<ScoreSection>,
    cues: Vec<ScoreCue>,
    mix: Mix,
    master: MasterSettings,
    tuning: TuningTable,
}

#[derive(Clone, Copy)]
struct Hit {
    frame: usize,
    track: usize,
    sound: Sound,
    gate: f32,
    velocity: f32,
    context: DrumContext,
    delay_throw: f32,
    articulation: Articulation,
}

pub struct Render {
    pub audio: Vec<Stereo>,
    pub analysis: Analysis,
}

fn layer(source: &str, instrument: Instrument, context: &str) -> Result<Layer> {
    let pattern = Pattern::parse(source).map_err(|e| SongError(format!("{context}: {e}")))?;
    if let Some(sound) = pattern.sounds().find(|&sound| !instrument.accepts(sound)) {
        return invalid(format!(
            "{context}: {sound:?} does not match {instrument:?}"
        ));
    }
    Ok(Layer {
        source: source.into(),
        pattern,
    })
}

fn seed_for_name(name: &str, seed: u64) -> u64 {
    name.bytes()
        .fold(seed ^ 0x243f_6a88_85a3_08d3, |seed, byte| {
            (seed ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
        })
}

impl Song {
    pub fn parse(text: &str) -> Result<Self> {
        Self::parse_in(text, Path::new("."))
    }

    pub fn parse_in(text: &str, directory: &Path) -> Result<Self> {
        let Source {
            meta,
            groove,
            tracks: definitions,
            arrangement,
            mix,
            master,
        } = toml::from_str(text).map_err(|e| SongError(e.to_string()))?;
        if meta.title.trim().is_empty()
            || !(40.0..=300.0).contains(&meta.bpm)
            || !(1.0..=16.0).contains(&meta.beats_per_cycle)
            || ![24_000, 44_100, 48_000].contains(&meta.sample_rate)
            || !(0.0..=30.0).contains(&meta.tail_seconds)
        {
            return invalid("invalid [meta]: expected a title, 40..300 BPM, 1..16 beats per cycle, 24000/44100/48000 Hz, and 0..30 seconds of tail");
        }
        let tuning = TuningTable::new(&meta, directory).map_err(SongError)?;
        if definitions.is_empty() || arrangement.sections.is_empty() {
            return invalid("a song needs at least one track and arrangement section");
        }
        if definitions.len() > 64 || arrangement.sections.len() > 256 {
            return invalid("a song supports at most 64 tracks and 256 sections");
        }
        if !mix.delay.valid()
            || !mix.reverb.valid()
            || !master.valid()
            || mix.room.is_some_and(|room| !room.valid())
            || mix.delay_reverb.is_some_and(|reverb| !reverb.valid())
            || mix.delay_feedback_lfo.is_some_and(|lfo| !lfo.valid(0.88))
            || mix.delay_wow_lfo.is_some_and(|lfo| !lfo.valid(1.0))
            || mix.analog_return.is_some_and(|settings| !settings.valid())
        {
            return invalid("invalid delay, reverb, analog return or master settings");
        }
        if mix
            .return_sidechain
            .is_some_and(|settings| !settings.valid())
            || [mix.drum_compressor, mix.synth_compressor]
                .into_iter()
                .flatten()
                .any(|settings| !settings.valid())
        {
            return invalid("invalid mix bus dynamics settings");
        }
        if mix.tape_warble.is_some_and(|s| !s.valid())
            || mix.lofi.is_some_and(|s| !s.valid())
            || mix.noise_bed.is_some_and(|s| !s.valid())
            || mix.tuned_reverb.is_some_and(|s| !s.valid())
        {
            return invalid("invalid tape warble, noise bed, lo-fi or tuned reverb settings");
        }
        if let Some(source) = &mix.tuned_chord_track {
            if mix.tuned_reverb.is_none()
                || definitions
                    .get(source)
                    .is_none_or(|t| !t.instrument.accepts(Sound::Note(60)))
            {
                return invalid(
                    "tuned_chord_track requires tuned_reverb and an existing pitched track",
                );
            }
        }
        if mix
            .tracks
            .keys()
            .any(|name| !definitions.contains_key(name))
        {
            return invalid("[mix.tracks] references an unknown track");
        }
        if groove.transforms.len() > 32 || groove.transforms.iter().any(|t| !t.validate()) {
            return invalid("invalid [groove] transforms");
        }
        let mut tracks = BTreeMap::new();
        for (name, mut definition) in definitions {
            let channel = mix.tracks.get(&name).copied().unwrap_or_default();
            if !definition.tone.valid()
                || !definition.drums.valid()
                || !definition.retrigger.valid()
                || !channel.valid()
            {
                return invalid(format!("invalid tone or mix settings for track '{name}'"));
            }
            if definition.tape_warble.is_some_and(|s| !s.valid())
                || definition.lofi.is_some_and(|s| !s.valid())
                || !(0.0..=1.0).contains(&definition.tuned_send)
                || (definition.tuned_send > 0.0 && mix.tuned_reverb.is_none())
                || (definition.wet_only && definition.tuned_send == 0.0)
            {
                return invalid(format!(
                    "invalid tape, lo-fi or tuned routing for track '{name}'"
                ));
            }
            if channel.analog_send > 0.0 && mix.analog_return.is_none() {
                return invalid(format!(
                    "analog_send on track '{name}' needs [mix.analog_return]"
                ));
            }
            if definition.modulation.len() > 32
                || definition.modulation.iter().any(|lfo| !lfo.valid(channel))
            {
                return invalid(format!("invalid modulation for track '{name}'"));
            }
            let mut transforms = if definition.straight {
                Vec::new()
            } else {
                groove.transforms.clone()
            };
            transforms.extend(&definition.transforms);
            if transforms.len() > 32 || transforms.iter().any(|t| !t.validate()) {
                return invalid(format!("invalid transforms for track '{name}'"));
            }
            if definition.form.is_some_and(|form| !form.valid()) {
                return invalid(format!("invalid form for track '{name}'"));
            }
            if let Some(generator) = &definition.generate {
                if !definition.pattern.is_empty() {
                    return invalid(format!(
                        "track '{name}' takes either pattern or generate, not both"
                    ));
                }
                definition.pattern = generator
                    .pattern()
                    .map_err(|e| SongError(format!("track '{name}': {e}")))?;
            }
            let seed = seed_for_name(&name, meta.seed);
            let base = layer(
                &definition.pattern,
                definition.instrument,
                &format!("track '{name}'"),
            )?;
            tracks.insert(
                name,
                ScoreTrack {
                    definition,
                    base,
                    transforms,
                    channel,
                    seed,
                },
            );
        }
        let mut sections = Vec::new();
        let mut position = 0_u32;
        let mut seconds = 0.0;
        let mut bpm = meta.bpm;
        let mut state: Vec<_> = tracks
            .values()
            .map(|track| Point::new(track.definition.tone, track.channel))
            .collect();
        for section in arrangement.sections {
            let context = format!("section '{}'", section.name);
            let tuned_chord = if let Some(chord) = &section.tuned_chord {
                if mix.tuned_reverb.is_none() || !(1..=8).contains(&chord.len()) {
                    return invalid(format!(
                        "{context}: tuned_chord needs tuned_reverb and 1..8 notes"
                    ));
                }
                chord
                    .iter()
                    .map(|token| match Sound::parse(token) {
                        Some(Sound::Note(note)) => Ok(tuning.hz(note) as f32),
                        _ => invalid(format!("{context}: invalid chord pitch '{token}'")),
                    })
                    .collect::<Result<Vec<_>>>()?
            } else {
                Vec::new()
            };
            if section.cycles == 0 || section.cycles > 2048 || section.name.trim().is_empty() {
                return invalid(format!("{context}: expected a name and 1..2048 cycles"));
            }
            let end_bpm = section.bpm_end.unwrap_or(bpm);
            if !(40.0..=300.0).contains(&end_bpm) {
                return invalid(format!("{context}: bpm_end must be between 40 and 300"));
            }
            let tempo = Tempo::new(
                position,
                seconds,
                section.cycles,
                meta.beats_per_cycle,
                bpm,
                end_bpm,
            );
            bpm = end_bpm;
            seconds = tempo.at(f64::from(position + section.cycles));
            if seconds + f64::from(meta.tail_seconds) > 900.0 {
                return invalid("render length exceeds 15 minutes");
            }
            let active: BTreeSet<_> = section.tracks.iter().collect();
            if active.len() != section.tracks.len()
                || active.iter().any(|&name| !tracks.contains_key(name))
            {
                return invalid(format!("{context}: duplicate or unknown active track"));
            }
            let compile = |patterns: &BTreeMap<String, String>| -> Result<_> {
                patterns
                    .iter()
                    .map(|(name, text)| {
                        if !active.contains(name) {
                            return invalid(format!(
                                "{context}: pattern for inactive or unknown track '{name}'"
                            ));
                        }
                        Ok((
                            name.clone(),
                            layer(
                                text,
                                tracks[name].definition.instrument,
                                &format!("{context}, track '{name}'"),
                            )?,
                        ))
                    })
                    .collect::<Result<BTreeMap<_, _>>>()
            };
            let patterns = compile(&section.patterns)?;
            let fills = match &section.fill {
                Some(fill)
                    if (1..=section.cycles).contains(&fill.cycles) && !fill.patterns.is_empty() =>
                {
                    compile(&fill.patterns)?
                }
                Some(_) => {
                    return invalid(format!(
                        "{context}: invalid fill length or missing patterns"
                    ))
                }
                None => BTreeMap::new(),
            };
            for (name, target) in &section.automation {
                if tracks.get(name).is_none_or(|track| {
                    target
                        .iter()
                        .any(|(&parameter, &value)| !parameter.accepts(value, track.channel))
                }) {
                    return invalid(format!("{context}: invalid automation target for '{name}'"));
                }
            }
            let automation = tracks
                .keys()
                .zip(&mut state)
                .map(|(name, previous)| {
                    let from = *previous;
                    if let Some(target) = section.automation.get(name) {
                        for (&parameter, &value) in target {
                            previous.set(parameter, value);
                        }
                    }
                    (from, *previous)
                })
                .collect();
            let start = position;
            position += section.cycles;
            sections.push(ScoreSection {
                definition: section,
                start,
                tempo,
                tuned_chord,
                patterns,
                fills,
                automation,
            });
        }
        if mix.spectrogram.len() > 16
            || mix.spectrogram.iter().any(|art| {
                !art.valid(meta.sample_rate)
                    || u64::from(art.bar) + u64::from(art.bars) > u64::from(position) + 1
            })
        {
            return invalid("invalid [[mix.spectrogram]]: give text or image, a band inside 100 Hz..0.45 x sample rate, level_db -60..-12 and bars inside the arrangement");
        }
        let section_at = |cycle: f64| {
            &sections[sections
                .partition_point(|section| f64::from(section.start) <= cycle)
                .saturating_sub(1)]
        };
        let cues = arrangement
            .cues
            .into_iter()
            .map(|cue| {
                let context = format!(
                    "cue on bar {}, beat {} for '{}'",
                    cue.bar, cue.beat, cue.track
                );
                let Some(track) = tracks.keys().position(|name| name == &cue.track) else {
                    return invalid(format!("{context}: unknown track"));
                };
                let Some(sound) = Sound::parse(&cue.token)
                    .filter(|&sound| tracks[&cue.track].definition.instrument.accepts(sound))
                else {
                    return invalid(format!("{context}: invalid token '{}'", cue.token));
                };
                if !(1..=position).contains(&cue.bar) {
                    return invalid(format!("{context}: bar is outside the arrangement"));
                }
                let bar = f64::from(cue.bar - 1);
                let nominal = bar + (cue.beat - 1.0) / meta.beats_per_cycle;
                let section = section_at(bar);
                let tempo = section.tempo;
                let start_cycle = tempo.cycle_at(tempo.at(nominal) + cue.offset_ms * 0.001);
                let local = start_cycle - bar;
                if !(1.0..1.0 + meta.beats_per_cycle).contains(&cue.beat)
                    || !(0.0..1.0).contains(&local)
                    || !(-200.0..=200.0).contains(&cue.offset_ms)
                    || !(0.0..=1.0).contains(&cue.velocity)
                    || !(0.01..=32.0).contains(&cue.gate_beats)
                    || !(0.0..=1.0).contains(&cue.delay_throw)
                {
                    return invalid(format!(
                        "{context}: invalid bar, beat, offset, gate, velocity, or delay throw"
                    ));
                }
                Ok(ScoreCue {
                    track,
                    token: cue.token,
                    sound,
                    start_cycle,
                    gate_end_cycle: start_cycle + cue.gate_beats / meta.beats_per_cycle,
                    gate_cycles: cue.gate_beats / meta.beats_per_cycle,
                    velocity: cue.velocity,
                    delay_throw: cue.delay_throw,
                    articulation: Articulation {
                        reverse: cue
                            .reverse
                            .or(section.definition.reverse)
                            .unwrap_or(tracks[&cue.track].definition.reverse),
                        accent: cue.accent,
                        slide: cue.slide,
                        ..Articulation::default()
                    },
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            meta,
            tracks,
            sections,
            cues,
            mix,
            master,
            tuning,
        })
    }

    pub fn cycles(&self) -> u32 {
        self.sections
            .last()
            .map_or(0, |section| section.start + section.definition.cycles)
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    #[cfg(test)]
    fn frames_per_cycle(&self) -> f64 {
        f64::from(self.meta.sample_rate) * 60.0 * self.meta.beats_per_cycle
            / f64::from(self.meta.bpm)
    }

    fn seconds_at(&self, cycle: f64) -> f64 {
        self.sections[self
            .sections
            .partition_point(|section| f64::from(section.start) <= cycle)
            .saturating_sub(1)]
        .tempo
        .at(cycle)
    }

    fn hits(&self) -> Result<Vec<Hit>> {
        let sr = f64::from(self.meta.sample_rate);
        let frame_at = |cycle| (self.seconds_at(cycle) * sr).round() as usize;
        let last = frame_at(f64::from(self.cycles())) - 1;
        let mut hits: Vec<_> = self
            .cues
            .iter()
            .map(|cue| Hit {
                frame: frame_at(cue.start_cycle).min(last),
                track: cue.track,
                sound: cue.sound,
                velocity: cue.velocity,
                gate: (self.seconds_at(cue.gate_end_cycle) - self.seconds_at(cue.start_cycle))
                    as f32,
                context: DrumContext::default(),
                delay_throw: cue.delay_throw,
                articulation: cue.articulation,
            })
            .collect();
        if hits.len() > 1_000_000 {
            return invalid("song exceeds the one-million-hit limit");
        }
        for section in &self.sections {
            let end = section.start + section.definition.cycles;
            let from = frame_at(f64::from(section.start));
            let through = frame_at(f64::from(end)) - 1;
            let active: BTreeSet<_> = section.definition.tracks.iter().collect();
            for (i, (name, track)) in self
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, (name, _))| active.contains(name))
            {
                for cycle in section.start..end {
                    if track.definition.form.is_some_and(|form| !form.plays(cycle)) {
                        continue;
                    }
                    let layer = section.pattern(cycle, name, track);
                    let events = layer
                        .pattern
                        .events(
                            cycle,
                            section.tempo.at(f64::from(cycle + 1))
                                - section.tempo.at(f64::from(cycle)),
                            track.seed,
                            &track.transforms,
                        )
                        .map_err(|e| {
                            SongError(format!(
                                "section '{}', track '{name}', cycle {cycle}: {e}",
                                section.definition.name
                            ))
                        })?;
                    for event in events {
                        let count = i32::from(event.step.ratchets.max(1));
                        if hits.len() + count as usize > 1_000_000 {
                            return invalid("song exceeds the one-million-hit limit");
                        }
                        let settings = track.definition.retrigger;
                        let ratio = if event.step.bounce {
                            settings.bounce_ratio
                        } else {
                            1.0
                        };
                        let unit = event.length / (0..count).map(|n| ratio.powi(n)).sum::<f64>();
                        let mut start = event.start;
                        for n in 0..count {
                            let end = start + unit * ratio.powi(n);
                            let progress = n as f32 / (count - 1).max(1) as f32;
                            hits.push(Hit {
                                frame: frame_at(start).clamp(from, through),
                                track: i,
                                sound: event.sound,
                                gate: (self.seconds_at(end) - self.seconds_at(start)) as f32 * 0.91,
                                velocity: event.velocity
                                    * (1.0 + (settings.end_velocity - 1.0) * progress),
                                context: DrumContext::default(),
                                delay_throw: 0.0,
                                articulation: Articulation {
                                    reverse: event.step.reverse
                                        || section
                                            .definition
                                            .reverse
                                            .unwrap_or(track.definition.reverse),
                                    accent: event.step.accent,
                                    slide: event.step.slide,
                                    pitch_cents: settings.end_pitch_cents * progress,
                                },
                            });
                            start = end;
                        }
                    }
                }
            }
        }
        hits.sort_by_key(|hit| (hit.frame, hit.sound == Sound::Drum(Drum::Ch)));
        self.apply_collisions(&mut hits);
        Ok(hits)
    }

    fn apply_collisions(&self, hits: &mut Vec<Hit>) {
        let sr = f64::from(self.meta.sample_rate);
        let window = (sr * 0.024).round() as usize;
        let drum_onsets = |drum| {
            hits.iter()
                .filter(|hit| hit.velocity > 0.0 && hit.sound == Sound::Drum(drum))
                .map(|hit| hit.frame)
                .collect::<Vec<_>>()
        };
        let kicks = drum_onsets(Drum::Bd);
        let snares = drum_onsets(Drum::Sd);
        let tracks: Vec<_> = self
            .tracks
            .values()
            .map(|track| &track.definition)
            .collect();
        let subs: Vec<_> = hits
            .iter()
            .filter(|hit| hit.velocity > 0.0 && tracks[hit.track].instrument == Instrument::SubBass)
            .map(|hit| {
                (
                    hit.frame,
                    hit.frame + (f64::from(hit.gate) * sr).round() as usize,
                )
            })
            .collect();
        let near = |onsets: &[usize], frame: usize| {
            let i = onsets.partition_point(|&other| other < frame.saturating_sub(window));
            onsets.get(i).is_some_and(|&other| other <= frame + window)
        };
        let mut following_sub = 0;
        let mut sub_end = 0;
        hits.retain_mut(|hit| {
            match hit.sound {
                Sound::Drum(Drum::Bd) => {
                    while let Some(&(start, end)) = subs
                        .get(following_sub)
                        .filter(|&&(start, _)| start <= hit.frame + window)
                    {
                        sub_end = sub_end.max(end.max(start));
                        following_sub += 1;
                    }
                    hit.context.under_sub = sub_end > hit.frame;
                }
                Sound::Drum(Drum::Sd) => hit.context.exposed_snare = !near(&kicks, hit.frame),
                Sound::Drum(_) if near(&snares, hit.frame) => {
                    match tracks[hit.track].snare_collision {
                        SnareCollision::Keep => {}
                        SnareCollision::Halve => hit.velocity *= 0.5,
                        SnareCollision::Skip => return false,
                    }
                }
                _ => {}
            }
            hit.velocity > 0.0
        });
    }

    pub fn check(&self) -> Result<usize> {
        Ok(self.hits()?.len())
    }

    pub fn render(&self) -> Result<Render> {
        let sr = self.meta.sample_rate as f32;
        let frame_at = |cycle| (self.seconds_at(cycle) * f64::from(sr)).round() as usize;
        let mut hits = self.hits()?.into_iter().peekable();
        let mut tracks: Vec<_> = self
            .tracks
            .values()
            .map(|track| {
                let point = Point::new(track.definition.tone, track.channel);
                RenderTrack {
                    score: track,
                    synth: Synth::new(
                        track.definition.instrument,
                        track.definition.tone,
                        sr,
                        track.seed as u32,
                    )
                    .with_drums(track.definition.drums)
                    .with_tuning(std::array::from_fn(|n| self.tuning.hz(n as u8) as f32)),
                    channel: Channel::new(sr, track.channel, track.seed),
                    controls: (point, point),
                    echo_throw: 0.0,
                    warble: track
                        .definition
                        .tape_warble
                        .map(|s| Warble::new(sr, s, track.seed as u32)),
                    lofi: track.definition.lofi.map(|s| Lofi::new(sr, s)),
                }
            })
            .collect();
        let mut delay = DubDelay::new(sr, self.meta.bpm, self.mix.delay);
        let mut warble = self
            .mix
            .tape_warble
            .map(|s| Warble::new(sr, s, self.meta.seed as u32 ^ 87));
        let mut noise_bed = self
            .mix
            .noise_bed
            .map(|s| NoiseBed::new(sr, s, self.meta.seed as u32 ^ 328));
        let mut lofi = self.mix.lofi.map(|s| Lofi::new(sr, s));
        let mut tuned = self.mix.tuned_reverb.map(|s| TunedReverb::new(sr, s));
        let chord_track = self
            .mix
            .tuned_chord_track
            .as_ref()
            .and_then(|source| self.tracks.keys().position(|name| name == source));
        let mut held_chord = [0_usize; 128];
        let mut chord_expiry = usize::MAX;
        let mut reverb = Reverb::new(sr, self.mix.reverb);
        let mut art: Vec<_> = self
            .mix
            .spectrogram
            .iter()
            .map(|settings| {
                let start = frame_at(f64::from(settings.bar - 1));
                let end = frame_at(f64::from(settings.bar - 1 + settings.bars));
                Spectrogram::new(self.meta.sample_rate, settings, start, end - start)
            })
            .collect();
        let mut room = self.mix.room.map(|room| {
            (
                StereoFilter::new(Filter::HighPass, sr, room.highpass_hz, 0.707),
                Reverb::room(sr, room.reverb()),
            )
        });
        let mut delay_reverb = self
            .mix
            .delay_reverb
            .map(|settings| Reverb::new(sr, settings));
        let mut analog_return = self.mix.analog_return.map(|settings| {
            (
                DubDelay::new(sr, self.meta.bpm, settings.delay),
                ParallelWarmth::new(sr, settings.color, self.meta.seed ^ 2),
                settings.delay,
            )
        });
        let mut return_duck = self
            .mix
            .return_sidechain
            .map(|settings| KickDucker::new(sr, settings));
        let mut drum_compressor = self
            .mix
            .drum_compressor
            .map(|settings| StereoCompressor::new(sr, settings));
        let mut synth_compressor = self
            .mix
            .synth_compressor
            .map(|settings| StereoCompressor::new(sr, settings));
        let frames = ((self.seconds_at(f64::from(self.cycles()))
            + f64::from(self.meta.tail_seconds))
            * f64::from(sr))
        .round() as usize;
        let mut audio = Vec::with_capacity(frames);
        let mut kick = 0.0_f32;
        let kick_decay = (-1.0 / (0.145 * sr)).exp();
        let kick_attack = 1.0 - (-1.0 / (0.004 * sr)).exp();
        let mut kick_target = 0.0_f32;
        let mut section_index = 0;
        let mut current = &self.sections[section_index];
        if let Some(verb) = &mut tuned {
            verb.chord(&current.tuned_chord);
        }
        let mut first_frame = 0;
        let mut next_frame = frame_at(f64::from(current.definition.cycles));
        let throw_decay = (-1.0 / (0.16 * sr)).exp();
        let mut control_start = 0;
        let mut control_end = 0;
        let mut control_span = 1.0;
        let mut delay_start = (self.mix.delay.feedback, self.mix.delay.wow);
        let mut delay_end = delay_start;
        let delay_point = |bar| {
            let value = |curve: Option<Curve>, base: f32, max, seed| {
                (base + curve.map_or(0.0, |curve| curve.at(bar, seed))).clamp(0.0, max)
            };
            (
                value(
                    self.mix.delay_feedback_lfo,
                    self.mix.delay.feedback,
                    0.88,
                    self.meta.seed,
                ),
                value(
                    self.mix.delay_wow_lfo,
                    self.mix.delay.wow,
                    1.0,
                    self.meta.seed ^ 1,
                ),
            )
        };
        for frame in 0..frames {
            if frame == next_frame && section_index + 1 < self.sections.len() {
                section_index += 1;
                current = &self.sections[section_index];
                if let Some(verb) = &mut tuned {
                    verb.chord(&current.tuned_chord);
                }
                held_chord.fill(0);
                chord_expiry = usize::MAX;
                first_frame = next_frame;
                next_frame = frame_at(f64::from(current.start + current.definition.cycles));
            }
            let position = |at: usize| {
                smooth(((at - first_frame) as f32 / (next_frame - first_frame) as f32).min(1.0))
            };
            if frame == control_end {
                control_start = frame;
                control_end = (frame + 64).min(if frame < next_frame {
                    next_frame
                } else {
                    frames
                });
                control_span = 1.0 / (control_end - control_start) as f32;
                let bars = (
                    current.tempo.cycle_at(frame as f64 / f64::from(sr)),
                    current.tempo.cycle_at(control_end as f64 / f64::from(sr)),
                );
                let progress = (position(frame), position(control_end));
                for (track, &(from, to)) in tracks.iter_mut().zip(&current.automation) {
                    let sources = &track.score.definition.modulation;
                    track.controls = (
                        from.toward(to, progress.0)
                            .modulated(sources, bars.0, track.score.seed),
                        from.toward(to, progress.1)
                            .modulated(sources, bars.1, track.score.seed),
                    );
                }
                delay_start = delay_point(bars.0);
                delay_end = delay_point(bars.1);
            }
            let blend = (frame - control_start) as f32 * control_span;
            let mut kick_onset = false;
            let mut chord_changed = frame == chord_expiry;
            while hits.peek().is_some_and(|hit| hit.frame == frame) {
                let hit = hits.next().unwrap();
                if chord_track == Some(hit.track) && current.tuned_chord.is_empty() {
                    if let Sound::Note(note) = hit.sound {
                        held_chord[usize::from(note)] =
                            frame + (hit.gate * sr).round().max(1.0) as usize;
                        chord_changed = true;
                    }
                }
                let (from, to) = current.automation[hit.track];
                let score = tracks[hit.track].score;
                let hit_point = from.toward(to, position(frame)).modulated(
                    &score.definition.modulation,
                    current.tempo.cycle_at(frame as f64 / f64::from(sr)),
                    score.seed,
                );
                let velocity = hit.velocity * (1.0 + hit_point.velocity);
                if hit.sound == Sound::Drum(Drum::Bd) {
                    kick_onset = true;
                    kick_target = kick_target.max(velocity);
                }
                if hit.sound == Sound::Drum(Drum::Ch) {
                    for track in &mut tracks {
                        track.synth.choke_hats();
                    }
                }
                let track = &mut tracks[hit.track];
                track.synth.set_timbre(hit_point.timbre());
                track.echo_throw = track.echo_throw.max(hit.delay_throw);
                if score.definition.linear_choke && matches!(hit.sound, Sound::Drum(_)) {
                    track.synth.choke_drums();
                }
                track.synth.play(
                    hit.sound,
                    hit.gate,
                    velocity,
                    frame as f32 / sr,
                    hit.context,
                    hit.articulation,
                    hit_point.cutoff,
                );
            }
            if chord_changed {
                let mut pitches = [0.0; 8];
                let mut len = 0;
                chord_expiry = usize::MAX;
                for (note, &end) in held_chord.iter().enumerate() {
                    if end > frame {
                        chord_expiry = chord_expiry.min(end);
                        if len < pitches.len() {
                            pitches[len] = self.tuning.hz(note as u8) as f32;
                            len += 1;
                        }
                    }
                }
                if let Some(verb) = &mut tuned {
                    verb.chord(&pitches[..len]);
                }
            }
            kick += (kick_target - kick) * kick_attack;
            kick_target *= kick_decay;
            let (mut mix, mut echo, mut long, mut short) = (
                Stereo::default(),
                Stereo::default(),
                Stereo::default(),
                Stereo::default(),
            );
            let mut analog_send = Stereo::default();
            let mut tuned_send = Stereo::default();
            let mut drums = Stereo::default();
            let mut synths = Stereo::default();
            for track in &mut tracks {
                let (from, to) = track.controls;
                let point = from.toward(to, blend);
                track.synth.set_timbre(point.timbre());
                let mut source = track.synth.tick(point.cutoff);
                if let Some(warble) = &mut track.warble {
                    source = warble.tick(source);
                }
                if let Some(lofi) = &mut track.lofi {
                    source = lofi.tick(source);
                }
                let sample = track.channel.tick(
                    source,
                    db_gain(point.gain),
                    kick,
                    kick_onset,
                    point.channel(),
                );
                tuned_send += sample * track.score.definition.tuned_send;
                if track.score.definition.wet_only {
                    continue;
                }
                match track.score.definition.instrument {
                    Instrument::Tr606 | Instrument::MicroClick if drum_compressor.is_some() => {
                        drums += sample
                    }
                    Instrument::SoftSine | Instrument::AmbientPad | Instrument::AcidMono
                        if synth_compressor.is_some() =>
                    {
                        synths += sample
                    }
                    _ => mix += sample,
                }
                echo += sample * (point.delay + track.echo_throw).min(1.0);
                long += sample * point.reverb;
                short += sample * point.room;
                analog_send += sample * track.score.channel.analog_send;
                if track.echo_throw > 0.0001 {
                    track.echo_throw *= throw_decay;
                } else {
                    track.echo_throw = 0.0;
                }
            }
            let faded = if self.master.analog.is_some() {
                1.0
            } else {
                ((frames - frame - 1) as f32 / (sr * 0.045)).min(1.0)
            };
            let lerp = |a, b| a + (b - a) * blend;
            let (echo, repeats) = delay.tick(
                echo,
                lerp(delay_start.0, delay_end.0),
                lerp(delay_start.1, delay_end.1),
            );
            let short = room
                .as_mut()
                .map_or(Stereo::default(), |(hp, room)| room.tick(hp.tick(short)));
            let echo_tail = delay_reverb
                .as_mut()
                .map_or(Stereo::default(), |verb| verb.tick(repeats));
            let analog =
                analog_return
                    .as_mut()
                    .map_or(Stereo::default(), |(delay, color, settings)| {
                        let (wet, _) = delay.tick(analog_send, settings.feedback, settings.wow);
                        color.tick(wet)
                    });
            if let Some(bus) = &mut drum_compressor {
                mix += bus.tick(drums);
            }
            if let Some(bus) = &mut synth_compressor {
                mix += bus.tick(synths);
            }
            let tuned = tuned
                .as_mut()
                .map_or(Stereo::default(), |verb| verb.tick(tuned_send));
            let wet = echo + reverb.tick(long) + short + echo_tail + analog + tuned;
            let duck = return_duck
                .as_mut()
                .map_or(1.0, |duck| duck.tick(kick_onset));
            let mut sample = mix + wet * duck;
            if let Some(lofi) = &mut lofi {
                sample = lofi.tick(sample);
            }
            if let Some(warble) = &mut warble {
                sample = warble.tick(sample);
            }
            if let Some(noise) = &mut noise_bed {
                sample += noise.tick(sample, kick);
            }
            for art in &mut art {
                sample += art.tick(frame);
            }
            audio.push(sample * faded);
        }
        let analysis = master(
            &mut audio,
            self.meta.sample_rate,
            self.master,
            self.meta.seed,
        );
        if audio
            .iter()
            .any(|frame| !frame.l.is_finite() || !frame.r.is_finite())
        {
            return invalid("render produced a non-finite sample");
        }
        Ok(Render { audio, analysis })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_meter_tempo_ramp_and_ratchets_are_scheduled_in_frames() {
        let text = r#"
[meta]
title = "Five-beat decelerando"
bpm = 100
beats_per_cycle = 5
sample_rate = 24000
tail_seconds = 0
[tracks.kit]
instrument = "tr606"
pattern = "bd^b4"
linear_choke = true
retrigger = { bounce_ratio = 0.8, end_velocity = 0.3, end_pitch_cents = -300 }
[[arrangement.sections]]
name = "Ramp"
tracks = ["kit"]
cycles = 2
bpm_end = 50
[[arrangement.sections]]
name = "Hold"
tracks = ["kit"]
cycles = 1
patterns = {kit = "{bd ~ ~ ~ ~}%16"}
[[arrangement.cues]]
bar = 2
beat = 5
track = "kit"
token = "rs"
velocity = 0.8
"#;
        let song = Song::parse(text).unwrap();
        let hits = song.hits().unwrap();
        let seconds = |cycle: f64| -12.0 * (-0.25 * cycle).ln_1p();
        let frame = |seconds: f64| (24_000.0 * seconds).round() as usize;
        let interval = 1.0 / (1.0 + 0.8 + 0.64 + 0.512);
        assert_eq!(hits[1].frame, frame(seconds(interval)));
        assert_eq!(hits[2].frame, frame(seconds(interval * 1.8)));
        assert!((hits[3].velocity - 0.3).abs() < 1e-6);
        assert_eq!(hits[3].articulation.pitch_cents, -300.0);
        assert!(hits
            .iter()
            .any(|hit| hit.sound == Sound::Drum(Drum::Rim) && hit.frame == frame(seconds(1.8))));
        assert!(hits
            .iter()
            .any(|hit| hit.frame == frame(seconds(2.0) + 6.0 * 3.0 / 16.0)));
        assert!(song.export_strudel().contains("setcps(0.3333333333333333)"));
        assert!(!song.export_strudel().contains('^'));
        for (from, to) in [
            ("bpm_end = 50", "bpm_end = 0"),
            ("beat = 5", "beat = 6"),
            ("bd^b4", "bd^9"),
        ] {
            assert!(Song::parse(&text.replace(from, to)).is_err());
        }
    }

    #[test]
    fn tuning_routes_just_intervals_and_detunes_the_root() {
        let score = SONG.replace(
            "bpm = 240",
            "bpm = 240\ntuning = \"just\"\ntuning_root = \"a\"\nmaster_detune_cents = 50",
        );
        let song = Song::parse(&score).unwrap();
        let a = song.tuning.hz(69);
        assert!((a - 440.0 * 2.0_f64.powf(50.0 / 1200.0)).abs() < 1e-9);
        assert!((song.tuning.hz(73) / a - 1.25).abs() < 1e-9);
        assert!((song.tuning.hz(64) / a - 0.75).abs() < 1e-9);
        let equal = Song::parse(SONG).unwrap();
        assert_eq!(equal.tuning.hz(69), 440.0);
        assert!(Song::parse(&score.replace("tuning_root = \"a\"", "tuning_ratios = []")).is_err());
        assert!(
            Song::parse(&score.replace("tuning_root = \"a\"", "tuning_scl = \"missing.scl\""))
                .is_err()
        );
    }

    #[test]
    fn album_effects_and_voice_controls_render_and_validate() {
        let text = r#"
[meta]
title = "Ghost circuit"
bpm = 240
sample_rate = 24000
tail_seconds = 0.25
[tracks.keys]
instrument = "acid_mono"
pattern = "[c4,e4,g4]^a d4^s"
tuned_send = 0.8
wet_only = true
lofi = { bit_depth = 12, sample_rate_hz = 18000 }
[tracks.clicks]
instrument = "micro_click"
pattern = "click^r [tick zap] pop ~"
tape_warble = { wow_cents = 12 }
[[arrangement.sections]]
name = "Follow the score"
tracks = ["keys", "clicks"]
cycles = 1
[[arrangement.sections]]
name = "Freeze the chord"
tracks = ["keys"]
cycles = 1
tuned_chord = ["d4", "f4", "a4"]
[mix]
tuned_chord_track = "keys"
tuned_reverb = { crossfade_ms = 80 }
noise_bed = { level_db = -46 }
lofi = {}
"#;
        let song = Song::parse(text).unwrap();
        assert!(song.export_strudel().contains(".s(\"sawtooth\")"));
        let hits = song.hits().unwrap();
        assert!(hits.iter().any(|hit| hit.articulation.reverse));
        assert!(hits.iter().any(|hit| hit.articulation.accent));
        assert!(hits.iter().any(|hit| hit.articulation.slide));
        let audio = song.render().unwrap().audio;
        assert_eq!(audio.len(), 54_000);
        assert!(audio.iter().any(|s| s.peak() > 0.03));
        assert!(audio.iter().all(|s| s.l.is_finite() && s.r.is_finite()));
        for (from, to) in [
            ("bit_depth = 12", "bit_depth = 1"),
            ("wow_cents = 12", "wow_hz = 10"),
            ("crossfade_ms = 80", "crossfade_ms = 10"),
            ("level_db = -46", "level_db = 0"),
            (
                "tuned_chord_track = \"keys\"",
                "tuned_chord_track = \"clicks\"",
            ),
            ("tuned_chord = [\"d4\", \"f4\", \"a4\"]", "tuned_chord = []"),
        ] {
            assert!(Song::parse(&text.replace(from, to)).is_err(), "{to}");
        }
    }

    const SONG: &str = r#"
[meta]
title = "Test"
bpm = 240
sample_rate = 24000
tail_seconds = 0.25
[tracks.kit]
instrument = "tr606"
pattern = "bd ~"
[tracks.keys]
instrument = "soft_sine"
pattern = "<[c3,eb3,g3] [d3,f3,a3]>"
[[arrangement.sections]]
name = "A"
cycles = 2
tracks = ["kit", "keys"]
[arrangement.sections.automation.keys]
cutoff_hz = 900
gain_db = -20
[arrangement.sections.fill]
cycles = 1
[arrangement.sections.fill.patterns]
kit = "sd*4"
[[arrangement.sections]]
name = "B"
cycles = 1
tracks = []
"#;

    #[test]
    fn exact_cues_and_collisions_follow_the_score() {
        let source = SONG.replacen(
            "[[arrangement.sections]]",
            r#"
[tracks.hats]
instrument = "tr606"
pattern = "~"
snare_collision = "halve"
[tracks.rim]
instrument = "tr606"
pattern = "~"
snare_collision = "skip"
[tracks.sub]
instrument = "sub_bass"
pattern = "~"
[arrangement]
cues = [
    { bar = 1, beat = 1, track = "hats", token = "hh", velocity = 0.8 },
    { bar = 1, beat = 1, track = "rim", token = "rs", velocity = 0.7 },
    { bar = 1, beat = 1, track = "kit", token = "sd", velocity = 0.8 },
    { bar = 1, beat = 1, offset_ms = 6, track = "sub", token = "c2", velocity = 1, gate_beats = 6 },
]
[[arrangement.sections]]
"#,
            1,
        );
        let song = Song::parse(&source).unwrap();
        let hits = song.hits().unwrap();
        let drawn = |sound| hits.iter().find(|hit| hit.sound == sound).unwrap();
        assert!(drawn(Sound::Drum(Drum::Bd)).context.under_sub);
        assert!(!drawn(Sound::Drum(Drum::Sd)).context.exposed_snare);
        assert_eq!(drawn(Sound::Drum(Drum::Ch)).velocity, 0.4);
        assert!(!hits.iter().any(|hit| hit.sound == Sound::Drum(Drum::Rim)));
        let sub = drawn(Sound::Note(36));
        assert_eq!(sub.frame, 144);
        assert_eq!(sub.gate, 1.5);
        assert!(Song::parse(&source.replace("gate_beats = 6", "gate_beats = -1")).is_err());
        assert!(Song::parse(&source.replace("token = \"c2\"", "token = \"lt\"")).is_err());
    }

    #[test]
    fn midnight_v2_preserves_the_form_and_places_the_turns() {
        let song = Song::parse(include_str!("../../songs/midnight_606.toml")).unwrap();
        let hits = song.hits().unwrap();
        let fpc = song.frames_per_cycle();
        let track_names: Vec<_> = song.tracks.keys().map(String::as_str).collect();
        let bars = |a: u32, b: u32, names: &[&str]| {
            hits.iter()
                .filter(|hit| {
                    let cycle = hit.frame as f64 / fpc + 0.00001;
                    cycle >= f64::from(a - 1)
                        && cycle < f64::from(b)
                        && names.contains(&track_names[hit.track])
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(song.cycles(), 80);
        assert!(bars(9, 16, &["chimes", "chime_echo"]).is_empty());
        assert_eq!(bars(17, 19, &["chimes", "chime_echo"]).len(), 5);
        assert!(bars(35, 36, &["chimes", "chime_echo"]).is_empty());
        assert!(bars(61, 64, &["keys", "pad"]).is_empty());
        assert!(!bars(65, 72, &["pad"]).is_empty());
        assert!(bars(74, 74, &["keys", "pad", "chimes", "chime_echo"]).is_empty());
        assert_eq!(bars(74, 74, &["rim_cue"]).len(), 1);
        assert!(bars(77, 77, &["chimes", "chime_echo"]).is_empty());
        for bar in [15, 31, 59, 67] {
            let grid = f64::from(bar - 1);
            let snares = bars(bar, bar, &["snare"]);
            assert_eq!(snares.len(), 2);
            assert_eq!(snares[1].velocity, 0.70);
            assert!(
                (snares[1].frame as f64 / fpc - grid - 0.875 - 0.032 * 110.0 / 240.0).abs() < 1e-5
            );
            assert!(bars(bar, bar, &["kick"])
                .iter()
                .any(|hit| (hit.frame as f64 / fpc - grid - 0.75).abs() < 1e-5));
        }
        assert_eq!(
            bars(40, 40, &["snare_roll", "snare_ring"])
                .iter()
                .map(|hit| hit.velocity)
                .collect::<Vec<_>>(),
            [1.0, 0.65, 0.40]
        );
        assert!(bars(52, 52, &["chime_echo"]).iter().any(|hit| {
            hit.sound == Sound::Note(82)
                && hit.frame as f64 + f64::from(hit.gate) * 48_000.0 > 52.0 * fpc
        }));
    }

    #[test]
    fn motion_and_cue_throws_change_audio_without_moving_hits() {
        let base = SONG.replacen(
            "[[arrangement.sections]]",
            r#"
[arrangement]
cues = [{ bar = 1, beat = 2, track = "keys", token = "e4", velocity = 0.8 }]

[[arrangement.sections]]"#,
            1,
        );
        let moving = base
            .replace("velocity = 0.8", "velocity = 0.8, delay_throw = 0.8")
            .replace(
                "[tracks.keys]",
                r#"[tracks.keys]
modulation = [{ target = "warmth", curve = { shape = "triangle", bars = 2, depth = 0.9 } }]"#,
            );
        let original = Song::parse(&base).unwrap();
        let song = Song::parse(&moving).unwrap();
        assert_eq!(original.check().unwrap(), song.check().unwrap());
        assert!(song
            .hits()
            .unwrap()
            .iter()
            .any(|hit| hit.delay_throw == 0.8));
        let original = original.render().unwrap().audio;
        let motion = song.render().unwrap().audio;
        assert!(original
            .iter()
            .zip(motion)
            .any(|(&a, b)| (a - b).peak() > 0.02));
        assert!(Song::parse(&moving.replace("depth = 0.9", "depth = 4")).is_err());
        assert!(Song::parse(&moving.replace("delay_throw = 0.8", "delay_throw = -0.1")).is_err());
        assert!(
            Song::parse(&moving.replace("target = \"warmth\"", "target = \"comb_wet\"")).is_err()
        );
    }

    #[test]
    fn generators_forms_and_spectrograms_schedule_render_and_export() {
        let text = r#"
[meta]
title = "Math"
bpm = 240
sample_rate = 24000
tail_seconds = 0
[tracks.lead]
instrument = "soft_sine"
tone = { series = "golden" }
generate = { type = "infinity_series", scale = ["d3", "f3", "a3"], steps = 4, cycles = 4 }
form = { sequence = "thue_morse" }
[[arrangement.sections]]
name = "A"
cycles = 4
tracks = ["lead"]
[mix]
spectrogram = [{ text = "AI", bar = 2, bars = 2, low_hz = 4000, high_hz = 9000, level_db = -24 }]
"#;
        let song = Song::parse(text).unwrap();
        let cycle = song.frames_per_cycle();
        let cycles: BTreeSet<_> = song
            .hits()
            .unwrap()
            .iter()
            .map(|hit| (hit.frame as f64 / cycle) as u32)
            .collect();
        assert_eq!(cycles, BTreeSet::from([1, 2]));
        let sketch = song.export_strudel();
        assert!(sketch.contains("note(\"<["));
        assert!(sketch.contains(".mask(\"<0 1 1 0>\")"));
        let plain = Song::parse(text.split("spectrogram =").next().unwrap()).unwrap();
        let energy = |song: &Song| {
            song.render()
                .unwrap()
                .audio
                .iter()
                .map(|s| s.l)
                .collect::<Vec<_>>()
        };
        assert_ne!(energy(&song), energy(&plain));
        for (from, to) in [
            ("bars = 2", "bars = 9"),
            ("instrument = \"soft_sine\"", "instrument = \"tr606\""),
            ("form = {", "pattern = \"c3\"\nform = {"),
        ] {
            assert!(Song::parse(&text.replace(from, to)).is_err());
        }
    }

    #[test]
    fn renders_arrangement_and_ringout_deterministically() {
        let song = Song::parse(SONG).unwrap();
        assert_eq!(song.check().unwrap(), 11);
        let keys = song.tracks.keys().position(|name| name == "keys").unwrap();
        assert_eq!(song.sections[1].automation[keys].0.cutoff, 900.0);
        assert_eq!(song.sections[1].automation[keys].1.gain, -20.0);
        let output = song.render().unwrap();
        assert_eq!(output.audio.len(), 78_000);
        assert!(output.analysis.integrated_lufs.is_finite());
        assert!(output.analysis.true_peak_dbtp <= -1.0);
        assert!(output.audio.iter().any(|frame| frame.peak() > 0.05));
        let other = song.render().unwrap();
        assert!(output
            .audio
            .iter()
            .zip(other.audio)
            .all(|(a, b)| a.l == b.l && a.r == b.r));
        let export = song.export_strudel();
        assert!(
            export.contains("setcps(")
                && export.contains("stack(")
                && export.contains("s(\"sd*4\")")
                && export.contains("note(\"<[c3,eb3,g3] [d3,f3,a3]>\")")
        );
    }

    #[test]
    fn analog_send_adds_a_stereo_return_without_changing_the_score() {
        let settings = r#"
[mix.analog_return]
delay = { beats = 0.125, feedback = 0.38, highpass_hz = 575, lowpass_hz = 3800, wow = 0.7 }
color = { highpass_hz = 730, lowpass_hz = 3300, gain_db = 17, warmth = { drive_db = 27, bias = 0.42 } }

[mix.tracks.keys]
analog_send = 1
"#;
        let source = format!("{SONG}{settings}");
        let wet = Song::parse(&source).unwrap();
        let dry = Song::parse(&source.replace("analog_send = 1", "analog_send = 0")).unwrap();
        assert_eq!(wet.check().unwrap(), dry.check().unwrap());
        let wet = wet.render().unwrap().audio;
        let dry = dry.render().unwrap().audio;
        assert!(wet
            .iter()
            .zip(dry)
            .any(|(&wet, dry)| { ((wet.l - wet.r) - (dry.l - dry.r)).abs() > 0.002 }));
        assert!(Song::parse(&format!("{SONG}\n[mix.tracks.keys]\nanalog_send = 1")).is_err());
    }

    #[test]
    fn bus_dynamics_change_audio_without_altering_hits() {
        let settings = r#"
[mix]
return_sidechain = { depth_db = 6, attack_ms = 8, hold_ms = 32, recovery_ms = 280 }
drum_compressor = { threshold_db = -30, ratio = 2, attack_ms = 11, release_ms = 105 }
synth_compressor = { threshold_db = -25, ratio = 2, attack_ms = 22, release_ms = 210 }

[mix.tracks.keys]
reverb_send = 0.6
"#;
        let source = format!("{SONG}{settings}");
        let wet = Song::parse(&source).unwrap();
        let dry = Song::parse(&format!("{SONG}\n[mix.tracks.keys]\nreverb_send = 0.6")).unwrap();
        assert_eq!(wet.check().unwrap(), dry.check().unwrap());
        let wet = wet.render().unwrap().audio;
        let dry = dry.render().unwrap().audio;
        assert!(wet.iter().zip(dry).any(|(&a, b)| (a - b).peak() > 0.01));
        assert!(Song::parse(&source.replace("ratio = 2", "ratio = 0.5")).is_err());
        assert!(Song::parse(&source.replace("depth_db = 6", "depth_db = -1")).is_err());
    }

    #[test]
    fn silence_is_valid_and_bad_references_are_reported() {
        let muted = SONG.replace("tracks = [\"kit\", \"keys\"]", "tracks = []")
            .replace("[arrangement.sections.fill]\ncycles = 1\n[arrangement.sections.fill.patterns]\nkit = \"sd*4\"\n", "");
        let song = Song::parse(&muted).unwrap();
        assert_eq!(song.check().unwrap(), 0);
        assert_eq!(song.render().unwrap().analysis.peak_dbfs, f64::NEG_INFINITY);
        let error = Song::parse(&SONG.replace("sd*4", "c3"))
            .err()
            .expect("expected invalid song");
        assert!(error.to_string().contains("does not match"));
        assert!(Song::parse(&SONG.replace("\"kit\", \"keys\"", "\"kit\", \"unknown\"")).is_err());
    }
}
