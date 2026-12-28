//! Additive painting of a bitmap or a word into the spectrum.

use std::f64::consts::TAU;

use serde::Deserialize;

use super::{db_gain, Stereo};
use crate::visualizer::hud::glyph;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpectrogramSettings {
    text: Option<String>,
    image: Option<Vec<String>>,
    pub bar: u32,
    pub bars: u32,
    low_hz: f32,
    high_hz: f32,
    level_db: f32,
}

impl SpectrogramSettings {
    /// Rows from the top (highest frequency) down; `true` is a lit pixel.
    fn rows(&self) -> Option<Vec<Vec<bool>>> {
        let rows: Vec<Vec<bool>> = match (&self.text, &self.image) {
            (Some(text), None) => {
                let glyphs: Vec<_> = text.to_uppercase().chars().map(glyph).collect();
                (0..7)
                    .map(|row| {
                        glyphs
                            .iter()
                            .flat_map(|g| (0..6).map(move |x| x < 5 && g[row] >> (4 - x) & 1 == 1))
                            .collect()
                    })
                    .collect()
            }
            (None, Some(image)) => image
                .iter()
                .map(|row| row.chars().map(|c| c == '#').collect())
                .collect(),
            _ => return None,
        };
        let width = rows.first()?.len();
        (rows.len() <= 64 && (1..=512).contains(&width) && rows.iter().all(|r| r.len() == width))
            .then_some(rows)
    }

    pub fn valid(&self, sample_rate: u32) -> bool {
        self.rows().is_some()
            && self.bar >= 1
            && self.bars >= 1
            && self.low_hz >= 100.0
            && self.high_hz > self.low_hz
            && self.high_hz <= sample_rate as f32 * 0.45
            && (-60.0..=-12.0).contains(&self.level_db)
    }
}

const PARTIALS: usize = 4;

pub struct Spectrogram {
    rows: Vec<Vec<bool>>,
    /// Per row: phase increment and phase of each sine filling its band.
    bands: Vec<[(f64, f64); PARTIALS]>,
    levels: Vec<f32>,
    start: usize,
    length: usize,
    slew: f32,
    gain: f32,
}

impl Spectrogram {
    /// `start` and `length` are in frames; `settings` must be valid.
    pub fn new(sr: u32, settings: &SpectrogramSettings, start: usize, length: usize) -> Self {
        let rows = settings.rows().unwrap_or_default();
        let height = f64::from(settings.high_hz - settings.low_hz) / rows.len() as f64;
        let bands = (0..rows.len())
            .map(|row| {
                std::array::from_fn(|i| {
                    let hz = f64::from(settings.high_hz)
                        - height * (row as f64 + 0.15 + 0.7 * i as f64 / PARTIALS as f64);
                    // Golden-ratio phases keep the summed crest factor low.
                    let phase = ((row * PARTIALS + i) as f64 * 0.618_033_988_749_895).fract();
                    (hz / f64::from(sr), phase)
                })
            })
            .collect();
        Self {
            levels: vec![0.0; rows.len()],
            bands,
            start,
            length: length.max(1),
            slew: 1.0 - (-1.0 / (0.004 * sr as f32)).exp(),
            gain: db_gain(settings.level_db) / ((rows.len() * PARTIALS) as f32).sqrt(),
            rows,
        }
    }

    pub fn tick(&mut self, frame: usize) -> Stereo {
        if frame < self.start || frame >= self.start + self.length + 2048 {
            return Stereo::default();
        }
        let width = self.rows.first().map_or(0, Vec::len);
        let column = (frame - self.start) * width / self.length;
        let mut sum = 0.0;
        for ((row, band), level) in self.rows.iter().zip(&mut self.bands).zip(&mut self.levels) {
            let target = f32::from(u8::from(row.get(column).copied().unwrap_or(false)));
            *level += (target - *level) * self.slew;
            for (step, phase) in band {
                *phase = (*phase + *step).fract();
                sum += (TAU * *phase).sin() as f32 * *level;
            }
        }
        Stereo::mono(sum * self.gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn energy(samples: &[f32], sr: f32, hz: f32) -> f32 {
        let (re, im) = samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(re, im), (i, x)| {
                let angle = std::f32::consts::TAU * hz * i as f32 / sr;
                (re + x * angle.cos(), im + x * angle.sin())
            });
        re.hypot(im) / samples.len() as f32
    }

    #[test]
    fn lit_pixels_carry_energy_in_their_time_and_frequency_cell() {
        let settings: SpectrogramSettings = toml::from_str(
            "image=['#.','.#']\nbar=1\nbars=1\nlow_hz=2000\nhigh_hz=4000\nlevel_db=-20",
        )
        .unwrap();
        assert!(settings.valid(24_000));
        let mut art = Spectrogram::new(24_000, &settings, 0, 4800);
        let audio: Vec<_> = (0..4800).map(|i| art.tick(i).l).collect();
        let (first, second) = audio.split_at(2400);
        // Row centres of the first partial in the top and bottom bands.
        let (top, bottom) = (3850.0, 2850.0);
        assert!(
            energy(&first[200..], 24_000.0, top) > 8.0 * energy(&first[200..], 24_000.0, bottom)
        );
        assert!(
            energy(&second[200..], 24_000.0, bottom) > 8.0 * energy(&second[200..], 24_000.0, top)
        );
    }
}
