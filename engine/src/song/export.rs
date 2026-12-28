use std::fmt::Write;

use super::{ScoreTrack, Song};
use crate::strudel::Transform;
use crate::synth::Instrument;

fn mini_string(pattern: &str, drums: bool) -> String {
    let mut chars = pattern.chars().peekable();
    let mut browser = String::new();
    while let Some(c) = chars.next() {
        if c == '^' {
            if chars
                .peek()
                .is_some_and(|c| matches!(c, 'r' | 'a' | 's' | 'b'))
            {
                chars.next();
            }
            while chars.peek().is_some_and(char::is_ascii_digit) {
                chars.next();
            }
        } else {
            browser.push(c);
        }
    }
    let pattern = browser.as_str();
    let mut output = String::from("\"");
    let mut start = 0;
    for (end, token) in pattern.char_indices().chain([(pattern.len(), ' ')]) {
        if token.is_ascii_alphanumeric() || token == '#' || token == '-' {
            continue;
        }
        let word = &pattern[start..end];
        output.push_str(match (drums, word) {
            (true, "ch") => "hh",
            (true, "oh") => "ho",
            (true, "cy") => "cr",
            (true, "rim") => "rs",
            (true, "click" | "tick") => "hh",
            (true, "zap" | "pop") => "rs",
            _ => word,
        });
        if end < pattern.len() {
            output.push(if token.is_whitespace() { ' ' } else { token });
        }
        start = end + token.len_utf8();
    }
    output.push('"');
    output
}

fn modifier(transform: Transform, cps: f64) -> String {
    match transform {
        Transform::Slow { factor } => format!(".slow({factor})"),
        Transform::Fast { factor } => format!(".fast({factor})"),
        Transform::Swing { amount } => format!(".swingBy({}, 4)", amount * 0.5),
        Transform::SwingMs { ms } => format!(".swingBy({}, 4)", 8.0 * ms * 0.001 * cps),
        Transform::MicroShift { ms } => format!(".late({})", ms * 0.001 * cps),
        Transform::DegradeBy { amount } => format!(".degradeBy({amount})"),
        Transform::Humanize { .. } => String::new(),
        Transform::Every { cycles, transform } => {
            let inner = modifier(transform.into(), cps);
            if inner.is_empty() {
                inner
            } else {
                format!(".firstOf({cycles}, p => p{inner})")
            }
        }
    }
}

fn voice_source(instrument: Instrument, pattern: &str) -> String {
    if matches!(instrument, Instrument::Tr606 | Instrument::MicroClick) {
        format!("s({})", mini_string(pattern, true))
    } else {
        let waveform = if instrument == Instrument::AmbientPad {
            "triangle"
        } else if instrument == Instrument::AcidMono {
            "sawtooth"
        } else {
            "sine"
        };
        format!("note({}).s(\"{waveform}\")", mini_string(pattern, false))
    }
}

fn voice(track: &ScoreTrack, pattern: &str, cps: f64, offset: u32, cycles: u32) -> String {
    let mut out = voice_source(track.definition.instrument, pattern);
    for &transform in &track.transforms {
        out.push_str(&modifier(transform, cps));
    }
    if let Some(form) = track.definition.form {
        out.push_str(&form.mask(cycles));
    }
    if offset != 0 {
        write!(out, ".early({offset})").unwrap();
    }
    write!(
        out,
        ".gain({:.4})",
        crate::fx::db_gain(track.channel.gain_db)
    )
    .unwrap();
    out
}

impl Song {
    pub fn export_strudel(&self) -> String {
        let cps = f64::from(self.meta.bpm) / (60.0 * self.meta.beats_per_cycle);
        let mut out = String::from(
            "// Strudel sketch; Rust renders the synths, automation, exact swing, collisions and mix.\n",
        );
        writeln!(out, "setcps({cps})\n").unwrap();
        if !self.cues.is_empty() {
            out.push_str("stack(\n");
        }
        out.push_str("arrange(\n");
        for section in &self.sections {
            let fill = section
                .definition
                .fill
                .as_ref()
                .map_or(0, |fill| fill.cycles);
            let main = section.definition.cycles - fill;
            for (start, length) in [(section.start, main), (section.start + main, fill)] {
                if length == 0 {
                    continue;
                }
                if section.definition.tracks.is_empty() {
                    writeln!(out, "  [{length}, s(\"~\")],").unwrap();
                    continue;
                }
                writeln!(out, "  [{length}, stack(").unwrap();
                for name in &section.definition.tracks {
                    let track = &self.tracks[name];
                    let source = &section.pattern(start, name, track).source;
                    writeln!(
                        out,
                        "    {},",
                        voice(track, source, cps, start, self.cycles())
                    )
                    .unwrap();
                }
                out.push_str("  )],\n");
            }
        }
        out.push(')');
        if !self.cues.is_empty() {
            let tracks: Vec<_> = self.tracks.values().collect();
            let duration = self.cycles();
            for cue in &self.cues {
                let track = tracks[cue.track];
                let source = voice_source(track.definition.instrument, &cue.token);
                let clip = cue.gate_cycles / f64::from(duration);
                let gain = cue.velocity * crate::fx::db_gain(track.channel.gain_db);
                write!(
                    out,
                    ",\n  {source}.slow({duration}).late({}).clip({clip:.9}).gain({gain:.4})",
                    cue.start_cycle
                )
                .unwrap();
            }
            out.push_str("\n)");
        }
        out.push('\n');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drum_tokens_are_converted_to_browser_aliases() {
        assert_eq!(
            mini_string("[ch(5,8)\noh],hh? cy rim", true),
            "\"[hh(5,8) ho],hh? cr rs\""
        );
        assert_eq!(mini_string("[c#3,eb3]\u{2028}~", false), "\"[c#3,eb3] ~\"");
    }
}
