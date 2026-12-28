use std::f32::consts::TAU;

use serde::Deserialize;

use crate::song::generate::infinity;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Shape {
    Sine,
    Triangle,
    Drift,
    SampleAndHold,
    Swell,
    Fractal,
    InfinitySeries,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Curve {
    shape: Shape,
    bars: f32,
    depth: f32,
    #[serde(default)]
    phase: f32,
}

impl Curve {
    pub fn valid(self, max_depth: f32) -> bool {
        (0.125..=128.0).contains(&self.bars)
            && (-max_depth..=max_depth).contains(&self.depth)
            && (0.0..=1.0).contains(&self.phase)
    }

    pub fn at(self, bar: f64, seed: u64) -> f32 {
        let position = bar / f64::from(self.bars) + f64::from(self.phase);
        let phase = position.fract() as f32;
        let value = match self.shape {
            Shape::Sine => (TAU * phase).sin(),
            Shape::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            Shape::Swell => 0.5 - 0.5 * (TAU * phase).cos(),
            Shape::SampleAndHold => knot(seed, position.floor() as u64),
            Shape::Drift => drift(seed, position),
            // Octaves of drift with 1/f amplitudes: the same contour at every time scale.
            Shape::Fractal => {
                (0..5)
                    .map(|octave| {
                        let scale = f64::from(1_u32 << octave);
                        drift(seed ^ octave, position * scale) / scale as f32
                    })
                    .sum::<f32>()
                    / 1.9375
            }
            Shape::InfinitySeries => {
                (infinity(position.floor() as u64) as f32 / 6.0).clamp(-1.0, 1.0)
            }
        };
        value * self.depth
    }
}

fn knot(seed: u64, index: u64) -> f32 {
    let mut value = seed ^ index.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((value ^ (value >> 31)) >> 40) as f32 / 8_388_608.0 - 1.0
}

fn drift(seed: u64, position: f64) -> f32 {
    let index = position.floor() as u64;
    let from = knot(seed, index);
    from + (knot(seed, index + 1) - from) * smooth(position.fract() as f32)
}

pub fn smooth(value: f32) -> f32 {
    value * value * (3.0 - 2.0 * value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_and_hold_is_constant_per_step_and_seeded() {
        let curve = Curve {
            shape: Shape::SampleAndHold,
            bars: 0.25,
            depth: 1.5,
            phase: 0.0,
        };
        assert_eq!(curve.at(0.25, 22), curve.at(0.499, 22));
        assert_ne!(curve.at(0.249, 22), curve.at(0.25, 22));
        assert_ne!(curve.at(0.25, 22), curve.at(0.25, 23));
        assert!((0..100).all(|step| curve.at(f64::from(step) / 4.0, 22).abs() <= 1.5));
    }

    #[test]
    fn math_shapes_are_bounded_and_follow_their_sequence() {
        let mut curve = Curve {
            shape: Shape::InfinitySeries,
            bars: 0.5,
            depth: 6.0,
            phase: 0.0,
        };
        assert_eq!(
            [0.0, 0.5, 1.0, 1.5].map(|bar| curve.at(bar, 1)),
            [0.0, 1.0, -1.0, 2.0]
        );
        curve.shape = Shape::Fractal;
        assert!((0..500).all(|i| curve.at(f64::from(i) / 37.0, 9).abs() <= 6.0));
        assert!((curve.at(2.0 - 1e-6, 9) - curve.at(2.0 + 1e-6, 9)).abs() < 1e-3);
    }

    #[test]
    fn tempo_curves_are_bounded_continuous_and_seeded() {
        let mut curve = Curve {
            shape: Shape::Sine,
            bars: 4.0,
            depth: 2.0,
            phase: 0.0,
        };
        assert!((curve.at(1.0, 42) - 2.0).abs() < 1e-6);
        assert!(curve.at(4.0, 42).abs() < 1e-6);
        curve.shape = Shape::Triangle;
        assert_eq!(curve.at(2.0, 42), 2.0);
        curve.shape = Shape::Swell;
        assert_eq!(curve.at(0.0, 42), 0.0);
        assert_eq!(curve.at(2.0, 42), 2.0);
        curve.shape = Shape::Drift;
        assert_eq!(curve.at(3.5, 42), curve.at(3.5, 42));
        assert_ne!(curve.at(3.5, 42), curve.at(3.5, 43));
        assert!((curve.at(4.0 - 0.0001, 42) - curve.at(4.0 + 0.0001, 42)).abs() < 1e-6);
        assert!((0..100).all(|i| curve.at(f64::from(i) / 7.0, 42).abs() <= 2.0));
        assert!(curve.valid(2.0));
        assert!(!curve.valid(1.0));
        curve.bars = 0.0;
        assert!(!curve.valid(2.0));
    }
}
