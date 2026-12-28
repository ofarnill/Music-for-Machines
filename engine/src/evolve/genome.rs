use std::error::Error;

use serde::{Deserialize, Serialize};
use toml::Value;

use crate::fx::{CombSettings, VocoderSettings};
use crate::song::Song;

pub(super) struct Rng(u64);

impl Rng {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(super) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub(super) fn index(&mut self, len: usize) -> usize {
        let len = len as u64;
        loop {
            let draw = self.next();
            if draw >= len.wrapping_neg() % len {
                return (draw % len) as usize;
            }
        }
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

macro_rules! genome {
    ($($field:ident: $min:literal, $max:literal, $base:literal;)+) => {
        #[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
        #[serde(default)]
        pub(super) struct Genome {
            pub id: String,
            pub generation: usize,
            pub parents: Vec<String>,
            pub seed_offset: u64,
            $(pub $field: f64,)+
        }

        impl Default for Genome {
            fn default() -> Self {
                Self::baseline()
            }
        }

        impl Genome {
            pub fn baseline() -> Self {
                Self {
                    id: "g000_v000".into(),
                    generation: 0,
                    parents: Vec::new(),
                    seed_offset: 0,
                    $($field: $base,)+
                }
            }

            pub fn mutate(&self, id: String, generation: usize, rng: &mut Rng, sigma: f64) -> Self {
                self.offspring(self, id, generation, rng, sigma, vec![self.id.clone()])
            }

            pub fn crossover(a: &Self, b: &Self, id: String, generation: usize, rng: &mut Rng, sigma: f64) -> Self {
                a.offspring(b, id, generation, rng, sigma, vec![a.id.clone(), b.id.clone()])
            }

            fn offspring(&self, other: &Self, id: String, generation: usize, rng: &mut Rng, sigma: f64, parents: Vec<String>) -> Self {
                let seed_offset = if rng.index(2) == 0 { self.seed_offset } else { other.seed_offset };
                let seed_offset = if rng.unit() < sigma { rng.next() } else { seed_offset };
                Self {
                    id,
                    generation,
                    parents,
                    seed_offset,
                    $($field: {
                        let blend = rng.unit();
                        let parent = self.$field * (1.0 - blend) + other.$field * blend;
                        (parent + (rng.unit() - rng.unit()) * sigma * ($max - $min)).clamp($min, $max)
                    },)+
                }
            }

            fn valid(&self) -> bool {
                $(($min..=$max).contains(&self.$field))&&+
            }
        }
    };
}

genome! {
    bpm_scale: 0.88, 1.18, 1.0;
    swing_scale: 0.5, 1.6, 1.0;
    mod_depth_scale: 0.5, 1.8, 1.0;
    mod_rate_scale: 0.5, 2.0, 1.0;
    filter_cutoff_scale: 0.6, 1.5, 1.0;
    filter_res_scale: 0.6, 1.4, 1.0;
    comb_wet_scale: 0.4, 2.0, 1.0;
    reverb_decay_scale: 0.6, 1.6, 1.0;
    delay_feedback_scale: 0.5, 1.5, 1.0;
    warmth_drive_scale: 0.6, 1.5, 1.0;
    sub_gain_offset_db: -3.0, 3.0, 0.0;
    perc_gain_offset_db: -3.0, 3.0, 0.0;
    master_glue: 0.25, 0.75, 0.45;
    math_start_offset: -32.0, 32.0, 0.0;
    math_pulse_scale: 0.6, 1.4, 1.0;
    math_prime_grid_scale: 0.75, 1.3, 1.0;
    math_surprise_scale: 0.4, 1.8, 1.0;
    math_form_block_scale: 0.5, 2.0, 1.0;
    math_partial_offset: -3.0, 3.0, 0.0;
    math_tilt_scale: 0.6, 1.6, 1.0;
    math_glyph_gain_db: -9.0, 9.0, 0.0;
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_float()
        .or_else(|| value.as_integer().map(|n| n as f64))
}

fn edit(table: &mut Value, key: &str, min: f64, max: f64, transform: impl FnOnce(f64) -> f64) {
    if let Some(value) = table.get_mut(key) {
        if let Some(n) = number(value) {
            let changed = transform(n).clamp(min, max);
            if changed != n {
                *value = Value::Float(changed);
            }
        }
    }
}

fn scale(table: &mut Value, key: &str, factor: f64, min: f64, max: f64) {
    edit(table, key, min, max, |n| n * factor);
}

fn integer(table: &Value, key: &str, default: i64) -> i64 {
    table
        .get(key)
        .and_then(Value::as_integer)
        .unwrap_or(default)
}

fn edit_int(table: &mut Value, key: &str, old: i64, value: f64, min: i64, max: i64) {
    let new = (value.round() as i64).clamp(min, max);
    if new != old {
        if let Some(fields) = table.as_table_mut() {
            fields.insert(key.into(), Value::Integer(new));
        }
    }
}

fn math_track(track: &mut Value, genome: &Genome) {
    if let Some(generator) = track.get_mut("generate") {
        let kind = generator.get("type").and_then(Value::as_str).unwrap_or("");
        let steps = integer(generator, "steps", 0);
        let cycles = integer(generator, "cycles", 0);
        let melodic = kind == "infinity_series";
        let alternating = melodic || kind == "sequence";
        if kind == "prime_polyrhythm" && genome.math_prime_grid_scale != 1.0 {
            let grid = integer(generator, "steps_per_cycle", 0);
            edit_int(
                generator,
                "steps_per_cycle",
                grid,
                grid as f64 * genome.math_prime_grid_scale,
                1,
                64,
            );
        }
        if alternating {
            if genome.math_start_offset != 0.0 {
                let start = integer(generator, "start", 0);
                edit_int(
                    generator,
                    "start",
                    start,
                    start as f64 + genome.math_start_offset,
                    0,
                    i64::from(u32::MAX),
                );
            }
            if melodic && (1..=64).contains(&steps) && genome.math_pulse_scale != 1.0 {
                let pulses = integer(generator, "pulses", steps);
                edit_int(
                    generator,
                    "pulses",
                    pulses,
                    pulses as f64 * genome.math_pulse_scale,
                    1,
                    steps,
                );
            }
            if (1..=64).contains(&steps)
                && (1..=128).contains(&cycles)
                && genome.math_surprise_scale != 1.0
            {
                if let Some(surprise) = generator.get_mut("surprise") {
                    let count = integer(surprise, "count", 0);
                    edit_int(
                        surprise,
                        "count",
                        count,
                        count as f64 * genome.math_surprise_scale,
                        0,
                        steps * cycles,
                    );
                }
            }
        }
    }
    if let Some(form) = track.get_mut("form") {
        if genome.math_form_block_scale != 1.0 {
            let block = integer(form, "block", 1);
            edit_int(
                form,
                "block",
                block,
                block as f64 * genome.math_form_block_scale,
                1,
                64,
            );
        }
    }
    if let Some(tone) = track
        .get_mut("tone")
        .filter(|tone| tone.get("series").is_some())
    {
        if genome.math_partial_offset != 0.0 {
            let count = integer(tone, "partials", 6);
            edit_int(
                tone,
                "partials",
                count,
                count as f64 + genome.math_partial_offset,
                1,
                8,
            );
        }
        if genome.math_tilt_scale != 1.0 {
            let tilt = tone.get("tilt").and_then(number).unwrap_or(1.4);
            if let Some(fields) = tone.as_table_mut() {
                fields.insert(
                    "tilt".into(),
                    Value::Float((tilt * genome.math_tilt_scale).clamp(0.5, 4.0)),
                );
            }
        }
    }
}

fn math_mix(mix: &mut Value, genome: &Genome, preview_cycles: Option<usize>) {
    if let Some(glyphs) = mix.get_mut("spectrogram").and_then(Value::as_array_mut) {
        if let Some(limit) = preview_cycles {
            let limit = i64::try_from(limit).unwrap_or(i64::MAX);
            glyphs.retain_mut(|glyph| {
                let bar = integer(glyph, "bar", 0);
                if bar > limit {
                    return false;
                }
                if bar >= 1 {
                    if let Some(bars) = glyph.get_mut("bars") {
                        if let Some(n) = bars.as_integer() {
                            *bars = Value::Integer(n.min(limit - bar + 1));
                        }
                    }
                }
                true
            });
        }
        for glyph in glyphs {
            edit(glyph, "level_db", -60.0, -12.0, |level| {
                level + genome.math_glyph_gain_db
            });
        }
    }
}

fn swing(table: &mut Value, factor: f64) {
    for t in table
        .get_mut("transforms")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        match t.get("type").and_then(Value::as_str) {
            Some("swing") => scale(t, "amount", factor, 0.0, 1.0),
            Some("swing_ms") => scale(t, "ms", factor, 0.0, 100.0),
            _ => {}
        }
    }
}

fn curve_depth(target: &str) -> Option<f64> {
    let bounds = match target {
        "cutoff_hz" | "filter_hz" => (20.0, 20_000.0),
        "attack_ms" => (1.0, 5000.0),
        "decay_ms" | "release_ms" => (1.0, 10_000.0),
        "reverb_send" | "delay_send" | "room_send" | "comb_wet" | "vocoder_wet" => (0.0, 1.0),
        "gain_db" => (-60.0, 12.0),
        "warmth" => (-1.0, 2.0),
        "pm_index" => (0.0, 0.8),
        "detune" => (0.0, 0.018),
        "drum_decay" => (-0.65, 1.5),
        "drum_tone" => (-1.0, 1.0),
        "pitch_semitones" => (-12.0, 12.0),
        "velocity" => (-0.75, 1.0),
        "resonance" => (0.5, 4.0),
        "comb_delay_ms" => (CombSettings::MIN_MS, CombSettings::MAX_MS),
        "vocoder_release_ms" => (
            VocoderSettings::MIN_RELEASE_MS,
            VocoderSettings::MAX_RELEASE_MS,
        ),
        _ => return None,
    };
    Some(f64::from(bounds.1 - bounds.0))
}

fn warmth(table: &mut Value, factor: f64) {
    scale(table, "drive_db", factor, 0.0, 30.0);
    scale(table, "wow", factor, 0.0, 1.0);
}

fn delay(table: &mut Value, genome: &Genome) {
    scale(table, "feedback", genome.delay_feedback_scale, 0.0, 0.88);
    scale(table, "wow", genome.warmth_drive_scale, 0.0, 1.0);
}

fn preview(arrangement: &mut Value, limit: usize) {
    let mut remaining = i64::try_from(limit).unwrap_or(i64::MAX);
    if let Some(sections) = arrangement
        .get_mut("sections")
        .and_then(Value::as_array_mut)
    {
        sections.retain_mut(|section| {
            if remaining == 0 {
                return false;
            }
            if let Some(cycles) = section.get_mut("cycles") {
                if let Some(count) = cycles.as_integer().filter(|&n| n > 0) {
                    let shortened = count.min(remaining);
                    *cycles = Value::Integer(shortened);
                    remaining -= shortened;
                    if let Some(fill_cycles) =
                        section.get_mut("fill").and_then(|f| f.get_mut("cycles"))
                    {
                        if let Some(n) = fill_cycles.as_integer() {
                            *fill_cycles = Value::Integer(n.min(shortened));
                        }
                    }
                }
            }
            true
        });
    }
    if let Some(cues) = arrangement.get_mut("cues").and_then(Value::as_array_mut) {
        cues.retain(|cue| {
            cue.get("bar")
                .and_then(Value::as_integer)
                .is_none_or(|bar| usize::try_from(bar).map_or(true, |bar| bar <= limit))
        });
    }
}

pub(super) fn apply_genome(
    base_toml: &str,
    genome: &Genome,
    preview_cycles: Option<usize>,
) -> Result<String, Box<dyn Error>> {
    if !genome.valid() {
        return Err("genome parameters outside their bounds".into());
    }
    if preview_cycles == Some(0) {
        return Err("preview cycles must be positive".into());
    }
    let mut score: Value = toml::from_str(base_toml)?;
    if let Some(meta) = score.get_mut("meta") {
        scale(meta, "bpm", genome.bpm_scale, 40.0, 300.0);
        if genome.seed_offset != 0 {
            let seed = meta.get("seed").and_then(Value::as_integer).unwrap_or(0);
            if let Some(table) = meta.as_table_mut() {
                table.insert(
                    "seed".into(),
                    Value::Integer(seed.wrapping_add(genome.seed_offset as i64) & i64::MAX),
                );
            }
        }
    }
    if let Some(groove) = score.get_mut("groove") {
        swing(groove, genome.swing_scale);
    }
    let mut gain_offsets = std::collections::BTreeMap::new();
    if let Some(tracks) = score.get_mut("tracks").and_then(Value::as_table_mut) {
        for (name, track) in tracks {
            math_track(track, genome);
            match track.get("instrument").and_then(Value::as_str) {
                Some("sub_bass") => gain_offsets.insert(name.clone(), genome.sub_gain_offset_db),
                Some("tr606" | "micro_click") => {
                    gain_offsets.insert(name.clone(), genome.perc_gain_offset_db)
                }
                _ => None,
            };
            swing(track, genome.swing_scale);
            if let Some(tone) = track.get_mut("tone") {
                scale(
                    tone,
                    "cutoff_hz",
                    genome.filter_cutoff_scale,
                    20.0,
                    20_000.0,
                );
            }
            for modulation in track
                .get_mut("modulation")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                let max_depth = modulation
                    .get("target")
                    .and_then(Value::as_str)
                    .and_then(curve_depth);
                if let Some(curve) = modulation.get_mut("curve") {
                    if let Some(max) = max_depth {
                        scale(curve, "depth", genome.mod_depth_scale, -max, max);
                    }
                    scale(curve, "bars", genome.mod_rate_scale, 0.125, 128.0);
                }
            }
        }
    }
    if let Some(mix) = score.get_mut("mix") {
        math_mix(mix, genome, preview_cycles);
        for name in ["reverb", "delay_reverb"] {
            if let Some(reverb) = mix.get_mut(name) {
                scale(
                    reverb,
                    "decay_seconds",
                    genome.reverb_decay_scale,
                    0.15,
                    12.0,
                );
            }
        }
        if let Some(main_delay) = mix.get_mut("delay") {
            delay(main_delay, genome);
        }
        if let Some(analog_return) = mix.get_mut("analog_return") {
            if let Some(analog_delay) = analog_return.get_mut("delay") {
                delay(analog_delay, genome);
            }
            if let Some(color) = analog_return
                .get_mut("color")
                .and_then(|c| c.get_mut("warmth"))
            {
                warmth(color, genome.warmth_drive_scale);
            }
        }
        if let Some(channels) = mix.get_mut("tracks").and_then(Value::as_table_mut) {
            for (name, channel) in channels {
                if let Some(offset) = gain_offsets.get(name) {
                    edit(channel, "gain_db", -60.0, 12.0, |n| n + offset);
                }
                scale(channel, "reverb_send", genome.reverb_decay_scale, 0.0, 1.0);
                scale(channel, "delay_send", genome.delay_feedback_scale, 0.0, 1.0);
                if let Some(filter) = channel.get_mut("filter") {
                    scale(
                        filter,
                        "cutoff_hz",
                        genome.filter_cutoff_scale,
                        20.0,
                        20_000.0,
                    );
                    scale(filter, "resonance", genome.filter_res_scale, 0.5, 4.0);
                }
                if let Some(comb) = channel.get_mut("comb") {
                    scale(comb, "wet", genome.comb_wet_scale, 0.0, 1.0);
                }
                if let Some(analog) = channel.get_mut("analog") {
                    warmth(analog, genome.warmth_drive_scale);
                }
                if let Some(analog) = channel
                    .get_mut("analog_parallel")
                    .and_then(|a| a.get_mut("warmth"))
                {
                    warmth(analog, genome.warmth_drive_scale);
                }
            }
        }
    }
    if let Some(master) = score.get_mut("master").and_then(Value::as_table_mut) {
        master.insert("glue".into(), Value::Float(genome.master_glue));
        if let Some(analog) = master.get_mut("analog") {
            warmth(analog, genome.warmth_drive_scale);
        }
    } else if let Some(root) = score.as_table_mut() {
        root.entry("master").or_insert_with(|| {
            Value::Table(toml::Table::from_iter([(
                "glue".into(),
                Value::Float(genome.master_glue),
            )]))
        });
    }
    if let Some(arrangement) = score.get_mut("arrangement") {
        if let Some(limit) = preview_cycles {
            preview(arrangement, limit);
        }
        if let Some(sections) = arrangement
            .get_mut("sections")
            .and_then(Value::as_array_mut)
        {
            for section in sections {
                scale(section, "bpm_end", genome.bpm_scale, 40.0, 300.0);
            }
        }
    }
    let text = toml::to_string_pretty(&score)?;
    Song::parse(&text)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evolution_is_deterministic_and_bounded() {
        let base = Genome::baseline();
        let mut rng = Rng::new(42);
        assert_eq!(rng.next(), 0xbdd7_3226_2feb_6e95);
        let mut rng = Rng::new(42);
        let mut same = Rng::new(42);
        for i in 0..64 {
            let a = base.mutate(format!("a{i}"), 0, &mut rng, 8.0);
            assert_eq!(a, base.mutate(format!("a{i}"), 0, &mut same, 8.0));
            assert!(a.valid());
            let child = Genome::crossover(&base, &a, format!("b{i}"), 1, &mut rng, 8.0);
            assert_eq!(
                child,
                Genome::crossover(&base, &a, format!("b{i}"), 1, &mut same, 8.0)
            );
            assert!(child.valid());
            assert_eq!(child.parents, [base.id.clone(), a.id]);
        }
    }

    #[test]
    fn midnight_score_changes_and_preview_parses() {
        let base = include_str!("../../songs/midnight_606.toml");
        let genome = Genome {
            bpm_scale: 1.1,
            seed_offset: 19,
            swing_scale: 1.2,
            filter_cutoff_scale: 0.8,
            sub_gain_offset_db: 1.5,
            perc_gain_offset_db: -2.0,
            warmth_drive_scale: 1.5,
            master_glue: 0.6,
            ..Genome::baseline()
        };
        let text = apply_genome(base, &genome, Some(3)).unwrap();
        let song = Song::parse(&text).unwrap();
        assert_eq!(song.cycles(), 3);
        assert_eq!(song.meta.bpm, 121.0);
        assert_eq!(song.meta.seed, 6062008);
        let score: Value = toml::from_str(&text).unwrap();
        assert_eq!(score["master"]["glue"].as_float(), Some(0.6));
        assert_eq!(
            score["mix"]["tracks"]["sub"]["gain_db"].as_float(),
            Some(-7.0)
        );
        assert_eq!(
            score["mix"]["tracks"]["kick"]["gain_db"].as_float(),
            Some(-8.5)
        );
        assert_eq!(
            score["mix"]["analog_return"]["color"]["warmth"]["drive_db"].as_float(),
            Some(30.0)
        );
        assert_eq!(
            score["groove"]["transforms"][0]["amount"].as_float(),
            Some(0.19 * 1.2)
        );
    }

    #[test]
    fn bad_score_or_genome_is_rejected() {
        let base = include_str!("../../songs/midnight_606.toml");
        let genome = Genome::baseline();
        assert!(apply_genome("", &genome, None).is_err());
        assert!(apply_genome(base, &genome, Some(0)).is_err());
        assert!(apply_genome(
            base,
            &Genome {
                bpm_scale: f64::NAN,
                ..genome
            },
            None
        )
        .is_err());
    }

    #[test]
    fn math_genes_change_valid_scores_and_trim_glyphs_for_preview() {
        let base = r#"
[meta]
title = "Math"
bpm = 120
[tracks.lead]
instrument = "soft_sine"
generate = { type = "infinity_series", scale = ["d3", "f3", "a3"], steps = 4, pulses = 2, cycles = 8, surprise = { action = "octave", count = 2 } }
form = { sequence = "thue_morse" }
tone = { series = "golden" }
modulation = [{ target = "velocity", curve = { shape = "infinity_series", depth = 0.2, bars = 0.5 } }]
[tracks.drums]
instrument = "tr606"
generate = { type = "prime_polyrhythm", steps_per_cycle = 16, lanes = [{ token = "bd", period = 5 }, { token = "ch", period = 7 }] }
[[arrangement.sections]]
name = "Math"
cycles = 8
tracks = ["lead", "drums"]
[mix]
spectrogram = [
    { text = "IN", bar = 2, bars = 4, low_hz = 4000, high_hz = 9000, level_db = -24 },
    { text = "OUT", bar = 7, bars = 2, low_hz = 4000, high_hz = 9000, level_db = -30 },
]
"#;
        let old: Genome = serde_json::from_str(r#"{"id":"g000_v002","bpm_scale":1.1}"#).unwrap();
        assert_eq!(old.math_tilt_scale, 1.0);
        assert_eq!(old.math_start_offset, 0.0);
        let neutral = Genome::baseline();
        let score: Value = toml::from_str(base).unwrap();
        let baseline: Value = toml::from_str(&apply_genome(base, &neutral, None).unwrap()).unwrap();
        assert_eq!(baseline["tracks"], score["tracks"]);
        assert_eq!(baseline["mix"], score["mix"]);
        let changed = Genome {
            math_start_offset: 8.0,
            math_pulse_scale: 1.4,
            math_prime_grid_scale: 1.25,
            math_surprise_scale: 1.8,
            math_form_block_scale: 2.0,
            math_partial_offset: -3.0,
            math_tilt_scale: 1.5,
            math_glyph_gain_db: 6.0,
            mod_depth_scale: 1.5,
            mod_rate_scale: 2.0,
            ..neutral
        };
        let preview = apply_genome(base, &changed, Some(4)).unwrap();
        assert_eq!(Song::parse(&preview).unwrap().cycles(), 4);
        let score: Value = toml::from_str(&preview).unwrap();
        let lead = &score["tracks"]["lead"];
        assert_eq!(lead["generate"]["start"].as_integer(), Some(8));
        assert_eq!(lead["generate"]["pulses"].as_integer(), Some(3));
        assert_eq!(lead["generate"]["surprise"]["count"].as_integer(), Some(4));
        assert_eq!(lead["form"]["block"].as_integer(), Some(2));
        assert_eq!(lead["tone"]["partials"].as_integer(), Some(3));
        assert_eq!(lead["tone"]["tilt"].as_float(), Some(1.4 * 1.5));
        assert_eq!(lead["modulation"][0]["curve"]["bars"].as_float(), Some(1.0));
        assert_eq!(
            lead["modulation"][0]["curve"]["depth"].as_float(),
            Some(0.2 * 1.5)
        );
        let drums = &score["tracks"]["drums"]["generate"];
        assert_eq!(drums["steps_per_cycle"].as_integer(), Some(20));
        assert_eq!(drums["lanes"][0]["period"].as_integer(), Some(5));
        let glyphs = score["mix"]["spectrogram"].as_array().unwrap();
        assert_eq!(glyphs.len(), 1);
        assert_eq!(glyphs[0]["bars"].as_integer(), Some(3));
        assert_eq!(glyphs[0]["level_db"].as_float(), Some(-18.0));
    }
}
