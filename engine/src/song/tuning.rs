use std::path::Path;

use serde::Deserialize;

use crate::strudel::Sound;

const JUST: [f64; 12] = [
    1.0,
    16.0 / 15.0,
    9.0 / 8.0,
    6.0 / 5.0,
    5.0 / 4.0,
    4.0 / 3.0,
    45.0 / 32.0,
    3.0 / 2.0,
    8.0 / 5.0,
    5.0 / 3.0,
    9.0 / 5.0,
    15.0 / 8.0,
];

#[derive(Clone, Copy, Default, Deserialize)]
pub(super) enum Preset {
    #[default]
    #[serde(rename = "12tet")]
    Equal,
    #[serde(rename = "just")]
    Just,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub(super) enum Ratio {
    Number(f64),
    Fraction(String),
}

fn ratio(text: &str) -> Option<f64> {
    let (a, b) = text.split_once('/')?;
    Some(a.trim().parse::<f64>().ok()? / b.trim().parse::<f64>().ok()?)
}

pub(super) fn scala(source: &str) -> Option<Vec<f64>> {
    let mut lines = source
        .lines()
        .map(|line| line.split('!').next().unwrap_or("").trim())
        .filter(|line| !line.is_empty());
    lines.next()?;
    let length: usize = lines.next()?.parse().ok()?;
    if !(1..=128).contains(&length) {
        return None;
    }
    let steps: Vec<_> = lines
        .take(length)
        .map(|line| {
            let value = line.split_whitespace().next()?;
            if value.contains('/') {
                ratio(value)
            } else if value.contains('.') {
                Some((value.parse::<f64>().ok()? / 1200.0).exp2())
            } else {
                value.parse().ok()
            }
        })
        .collect::<Option<_>>()?;
    (steps.len() == length).then_some(steps)
}

pub(super) struct TuningTable([f64; 128]);

impl TuningTable {
    pub fn new(meta: &super::Meta, directory: &Path) -> Result<Self, String> {
        let detune = meta.master_detune_cents;
        if !(-1200.0..=1200.0).contains(&detune) {
            return Err("master_detune_cents must be between -1200 and 1200".into());
        }
        let root = match &meta.tuning_root {
            Some(root) => {
                let name = if root.chars().any(|c| c.is_ascii_digit()) {
                    root.clone()
                } else {
                    format!("{root}4")
                };
                match Sound::parse(&name) {
                    Some(Sound::Note(n)) => i32::from(n),
                    _ => return Err("invalid tuning_root".into()),
                }
            }
            None => 60,
        };
        let equal = |midi: i32| 440.0 * ((f64::from(midi - 69) + detune / 100.0) / 12.0).exp2();
        let mut ratios = match (&meta.tuning_ratios, &meta.tuning_scl) {
            (Some(_), Some(_)) => return Err("choose tuning_ratios or tuning_scl, not both".into()),
            (Some(values), None) => values
                .iter()
                .map(|value| match value {
                    Ratio::Number(x) => Some(*x),
                    Ratio::Fraction(text) => ratio(text),
                })
                .collect::<Option<Vec<_>>>()
                .ok_or("invalid tuning_ratios fraction")?,
            (None, Some(path)) => {
                let file = std::fs::read_to_string(directory.join(path))
                    .map_err(|e| format!("cannot read Scala file {path}: {e}"))?;
                scala(&file).ok_or("invalid Scala scale")?
            }
            (None, None) if matches!(meta.tuning, Preset::Just) => {
                JUST.into_iter().skip(1).chain([2.0]).collect()
            }
            (None, None) => return Ok(Self(std::array::from_fn(|n| equal(n as i32)))),
        };
        if ratios.first() == Some(&1.0) {
            ratios.remove(0);
        }
        if ratios.is_empty()
            || ratios.len() > 128
            || ratios.iter().any(|r| !(1.0..=4.0).contains(r))
            || ratios[0] <= 1.0
            || ratios.windows(2).any(|w| w[0] >= w[1])
        {
            return Err("tuning ratios must increase from unison to the period (e.g. 2/1)".into());
        }
        let period = ratios.pop().unwrap();
        ratios.insert(0, 1.0);
        let length = ratios.len() as i32;
        let table = Self(std::array::from_fn(|n| {
            let step = n as i32 - root;
            equal(root)
                * period.powi(step.div_euclid(length))
                * ratios[step.rem_euclid(length) as usize]
        }));
        if table
            .0
            .iter()
            .any(|&hz| !(0.001..=1_000_000.0).contains(&hz))
        {
            return Err("scale maps MIDI outside the supported frequency range".into());
        }
        Ok(table)
    }

    pub fn hz(&self, midi: u8) -> f64 {
        self.0[usize::from(midi)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scala_understands_cents_ratios_and_comments() {
        assert_eq!(
            scala("! comment\nTest scale\n3\n100.0\n3/2 ! fifth\n2\n").unwrap(),
            [2.0_f64.powf(1.0 / 12.0), 1.5, 2.0]
        );
        assert!(scala("broken\n3\n2/1").is_none());
    }
}
