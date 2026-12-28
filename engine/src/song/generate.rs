//! Number sequences that expand into mini-notation, so generated scores stay pasteable.

use serde::Deserialize;

use crate::strudel::Sound;

const PHI: f64 = 1.0 + 0.618_033_988_749_895;

/// Per Nørgård's infinity series: every fourth term repeats the whole series.
pub(crate) fn infinity(n: u64) -> i64 {
    (0..64 - n.leading_zeros()).rev().fold(
        0,
        |value, bit| {
            if n >> bit & 1 == 1 {
                value + 1
            } else {
                -value
            }
        },
    )
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    ThueMorse,
    Fibonacci,
    RudinShapiro,
    Primes,
}

fn is_prime(n: u64) -> bool {
    n >= 2
        && (2..)
            .take_while(|d| d * d <= n)
            .all(|d| !n.is_multiple_of(d))
}

impl Kind {
    pub fn symbol(self, n: u64) -> bool {
        match self {
            Self::ThueMorse => n.count_ones() % 2 == 1,
            Self::Fibonacci => ((n + 2) as f64 / PHI).floor() > ((n + 1) as f64 / PHI).floor(),
            Self::RudinShapiro => (n & (n >> 1)).count_ones() % 2 == 1,
            Self::Primes => is_prime(n),
        }
    }
}

/// Plays a track only in the blocks where the sequence is one.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Form {
    sequence: Kind,
    #[serde(default = "one")]
    block: u32,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    invert: bool,
}

fn one() -> u32 {
    1
}

impl Form {
    pub fn valid(self) -> bool {
        (1..=64).contains(&self.block) && self.offset <= 4096
    }

    pub fn plays(self, cycle: u32) -> bool {
        self.sequence
            .symbol(u64::from(cycle / self.block + self.offset))
            != self.invert
    }

    pub fn mask(self, cycles: u32) -> String {
        let bits: Vec<_> = (0..cycles)
            .map(|c| if self.plays(c) { "1" } else { "0" })
            .collect();
        format!(".mask(\"<{}>\")", bits.join(" "))
    }
}

/// Alterations spread over the period by the golden ratio, so they never fall into a meter.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Surprise {
    action: Action,
    count: u32,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Rest,
    Octave,
    Ratchet,
}

impl Surprise {
    fn apply(self, steps: &mut [String]) {
        let mut sounding: Vec<_> = (0..steps.len()).filter(|&i| steps[i] != "~").collect();
        for k in 1..=self.count {
            if sounding.is_empty() {
                break;
            }
            let at = (f64::from(k) * PHI).fract() * sounding.len() as f64;
            let step = &mut steps[sounding.remove(at as usize)];
            match self.action {
                Action::Rest => *step = "~".into(),
                Action::Ratchet => step.push_str("^3"),
                Action::Octave => {
                    if let Some(Sound::Note(note)) = Sound::parse(step) {
                        *step = name(i64::from(note) + 12);
                    }
                }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lane {
    token: String,
    period: u32,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Generator {
    /// Melody walking scale degrees along the infinity series.
    InfinitySeries {
        scale: Vec<String>,
        steps: u32,
        pulses: Option<u32>,
        cycles: u32,
        #[serde(default)]
        start: u32,
        surprise: Option<Surprise>,
    },
    /// A binary word choosing between two tokens on every step.
    Sequence {
        sequence: Kind,
        tokens: [String; 2],
        steps: u32,
        cycles: u32,
        #[serde(default)]
        start: u32,
        surprise: Option<Surprise>,
    },
    /// Loops of distinct prime lengths that only realign after their product.
    PrimePolyrhythm {
        lanes: Vec<Lane>,
        steps_per_cycle: u32,
    },
}

fn name(midi: i64) -> String {
    const NAMES: [&str; 12] = [
        "c", "c#", "d", "eb", "e", "f", "f#", "g", "ab", "a", "bb", "b",
    ];
    let midi = midi.clamp(12, 127);
    format!("{}{}", NAMES[(midi % 12) as usize], midi / 12 - 1)
}

fn alternation(
    steps: u32,
    cycles: u32,
    surprise: Option<Surprise>,
    mut token: impl FnMut(u32) -> String,
) -> Result<String, String> {
    if !(1..=64).contains(&steps) || !(1..=128).contains(&cycles) {
        return Err("generators need 1..64 steps and 1..128 cycles".into());
    }
    let mut all: Vec<_> = (0..steps * cycles).map(&mut token).collect();
    if let Some(surprise) = surprise {
        surprise.apply(&mut all);
    }
    let bars: Vec<_> = all
        .chunks(steps as usize)
        .map(|bar| format!("[{}]", bar.join(" ")))
        .collect();
    Ok(format!("<{}>", bars.join(" ")))
}

impl Generator {
    pub fn pattern(&self) -> Result<String, String> {
        match self {
            Self::InfinitySeries {
                scale,
                steps,
                pulses,
                cycles,
                start,
                surprise,
            } => {
                let scale = scale
                    .iter()
                    .map(|token| match Sound::parse(token) {
                        Some(Sound::Note(note)) => Ok(i64::from(note)),
                        _ => Err(format!("invalid scale note '{token}'")),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let pulses = pulses.unwrap_or(*steps);
                if scale.is_empty() || !(1..=*steps).contains(&pulses) {
                    return Err("infinity_series needs a scale and 1..steps pulses".into());
                }
                let len = scale.len() as i64;
                let mut n = u64::from(*start);
                alternation(*steps, *cycles, *surprise, |i| {
                    let step = i % steps;
                    // Euclidean onsets; the series only advances on sounding steps.
                    if u64::from(step) * u64::from(pulses) % u64::from(*steps) >= u64::from(pulses)
                    {
                        return "~".into();
                    }
                    let degree = infinity(n);
                    n += 1;
                    name(scale[degree.rem_euclid(len) as usize] + 12 * degree.div_euclid(len))
                })
            }
            Self::Sequence {
                sequence,
                tokens,
                steps,
                cycles,
                start,
                surprise,
            } => {
                if tokens.iter().any(|t| t != "~" && Sound::parse(t).is_none()) {
                    return Err("sequence tokens must be notes, drums or '~'".into());
                }
                alternation(*steps, *cycles, *surprise, |i| {
                    tokens[usize::from(sequence.symbol(u64::from(*start) + u64::from(i)))].clone()
                })
            }
            Self::PrimePolyrhythm {
                lanes,
                steps_per_cycle,
            } => {
                let distinct = lanes
                    .iter()
                    .enumerate()
                    .all(|(i, lane)| lanes[..i].iter().all(|other| other.period != lane.period));
                if !(1..=8).contains(&lanes.len())
                    || !(1..=64).contains(steps_per_cycle)
                    || !distinct
                    || lanes.iter().any(|lane| {
                        !is_prime(lane.period.into())
                            || lane.period > 61
                            || Sound::parse(&lane.token).is_none()
                    })
                {
                    return Err("prime_polyrhythm needs 1..8 valid tokens with distinct prime periods up to 61 and 1..64 steps_per_cycle".into());
                }
                let lanes: Vec<_> = lanes
                    .iter()
                    .map(|lane| {
                        let rests = " ~".repeat(lane.period as usize - 1);
                        format!("{{{}{rests}}}%{steps_per_cycle}", lane.token)
                    })
                    .collect();
                Ok(lanes.join(","))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strudel::Pattern;

    fn generator(text: &str) -> Generator {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn sequences_match_their_definitions_and_self_similarity() {
        let series: Vec<_> = (0..16).map(infinity).collect();
        assert_eq!(
            series,
            [0, 1, -1, 2, 1, 0, -2, 3, -1, 2, 0, 1, 2, -1, -3, 4]
        );
        assert!((0..256).all(|n| infinity(4 * n) == infinity(n)));
        let word = |kind: Kind| (0..8).map(|n| u8::from(kind.symbol(n))).collect::<Vec<_>>();
        assert_eq!(word(Kind::ThueMorse), [0, 1, 1, 0, 1, 0, 0, 1]);
        assert_eq!(word(Kind::Fibonacci), [1, 0, 1, 1, 0, 1, 0, 1]);
        assert_eq!(word(Kind::RudinShapiro), [0, 0, 0, 1, 0, 0, 1, 0]);
        assert_eq!(word(Kind::Primes), [0, 0, 1, 1, 0, 1, 0, 1]);
    }

    #[test]
    fn melody_follows_the_series_and_surprises_alter_only_the_counted_steps() {
        let base = "type='infinity_series'\nscale=['c3','d3','e3']\nsteps=4\ncycles=2";
        let plain = generator(base).pattern().unwrap();
        assert_eq!(plain, "<[c3 d3 e2 e3] [d3 c3 d2 c4]>");
        let surprised = generator(&format!("{base}\nsurprise={{action='octave',count=2}}"))
            .pattern()
            .unwrap();
        let changed = plain
            .split(' ')
            .zip(surprised.split(' '))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(changed, 2);
        let euclid = generator(&format!("{base}\npulses=2")).pattern().unwrap();
        assert_eq!(euclid, "<[c3 ~ d3 ~] [e2 ~ e3 ~]>");
        assert!(
            generator("type='infinity_series'\nscale=[]\nsteps=4\ncycles=1")
                .pattern()
                .is_err()
        );
    }

    #[test]
    fn prime_loops_carry_their_phase_across_cycles() {
        let pattern = generator(
            "type='prime_polyrhythm'\nsteps_per_cycle=16\nlanes=[{token='bd',period=5},{token='rs',period=7}]",
        )
        .pattern()
        .unwrap();
        let parsed = Pattern::parse(&pattern).unwrap();
        let mut onsets = [Vec::new(), Vec::new()];
        for cycle in 0..4 {
            for event in parsed.events(cycle, 2.0, 1, &[]).unwrap() {
                let lane = usize::from(event.sound != Sound::parse("bd").unwrap());
                onsets[lane].push((event.start * 16.0).round() as u32);
            }
        }
        assert_eq!(onsets[0], (0..64).step_by(5).collect::<Vec<_>>());
        assert_eq!(onsets[1], (0..64).step_by(7).collect::<Vec<_>>());
        assert!(generator(
            "type='prime_polyrhythm'\nsteps_per_cycle=16\nlanes=[{token='bd',period=6}]"
        )
        .pattern()
        .is_err());
    }
}
