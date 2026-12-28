use std::fmt;

use crate::fx::{Biquad, Stereo};

fn db(value: f64) -> f64 {
    20.0 * value.log10()
}

pub struct TruePeak([[f32; 16]; 3]);

impl TruePeak {
    pub fn new() -> Self {
        Self(std::array::from_fn(|phase| {
            let fraction = (phase + 1) as f64 / 4.0;
            let taps = std::array::from_fn(|tap| {
                let x = tap as f64 - 7.0 - fraction;
                let a = std::f64::consts::PI * x;
                (a.sin() / a * (0.5 + 0.5 * (a / 8.0).cos())) as f32
            });
            let total: f32 = taps.iter().sum();
            taps.map(|tap| tap / total)
        }))
    }

    pub fn at(&self, audio: &[Stereo], frame: usize) -> f32 {
        let mut peak = audio[frame].peak();
        let window = if frame >= 7 && frame + 8 < audio.len() {
            &audio[frame - 7..frame + 9]
        } else {
            return self.boundary(audio, frame, peak);
        };
        for taps in &self.0 {
            let mut sum = Stereo::default();
            for (&sample, &tap) in window.iter().zip(taps) {
                sum += sample * tap;
            }
            peak = peak.max(sum.peak());
        }
        peak
    }

    fn boundary(&self, audio: &[Stereo], frame: usize, mut peak: f32) -> f32 {
        for taps in &self.0 {
            let mut sum = Stereo::default();
            for (i, &tap) in taps.iter().enumerate() {
                if let Some(sample) = (frame + i)
                    .checked_sub(7)
                    .and_then(|index| audio.get(index))
                {
                    sum += *sample * tap;
                }
            }
            peak = peak.max(sum.peak());
        }
        peak
    }
}

fn k_weighting(sr: u32) -> [Biquad; 2] {
    let tangent = |frequency: f64| (std::f64::consts::PI * frequency / f64::from(sr)).tan();
    let k = tangent(1681.974450955533);
    let q = 0.7071752369554196;
    let vh = 10_f64.powf(3.999843853973347 / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad::from_coefficients(
        [
            (vh + vb * k / q + k * k) as f32 / a0 as f32,
            (2.0 * (k * k - vh) / a0) as f32,
            ((vh - vb * k / q + k * k) / a0) as f32,
        ],
        [
            (2.0 * (k * k - 1.0) / a0) as f32,
            ((1.0 - k / q + k * k) / a0) as f32,
        ],
    );
    let k = tangent(38.13547087602444);
    let q = 0.5003270373238773;
    let a0 = 1.0 + k / q + k * k;
    let highpass = Biquad::from_coefficients(
        [1.0, -2.0, 1.0],
        [
            (2.0 * (k * k - 1.0) / a0) as f32,
            ((1.0 - k / q + k * k) / a0) as f32,
        ],
    );
    [shelf, highpass]
}

pub fn loudness(audio: &[Stereo], sr: u32) -> f64 {
    if audio.is_empty() {
        return f64::NEG_INFINITY;
    }
    let mut filters = [k_weighting(sr); 2];
    let hop = (sr / 10) as usize;
    let mut subblocks = Vec::new();
    for samples in audio.chunks(hop) {
        let mut energy = 0.0;
        for sample in samples {
            for (value, [shelf, hp]) in [sample.l, sample.r].into_iter().zip(&mut filters) {
                energy += f64::from(hp.tick(shelf.tick(value))).powi(2);
            }
        }
        if samples.len() == hop || audio.len() < 4 * hop {
            subblocks.push(energy);
        }
    }
    let windows: Vec<_> = if subblocks.len() >= 4 {
        subblocks
            .windows(4)
            .map(|window| window.iter().sum::<f64>() / (4 * hop) as f64)
            .collect()
    } else {
        vec![subblocks.iter().sum::<f64>() / audio.len() as f64]
    };
    let absolute = 10.0_f64.powf((-70.0 + 0.691) / 10.0);
    let mean = |gate: f64| {
        let (count, sum) = windows
            .iter()
            .filter(|&&x| x > gate)
            .fold((0, 0.0), |(n, sum), x| (n + 1, sum + x));
        if count == 0 {
            0.0
        } else {
            sum / f64::from(count)
        }
    };
    let relative = mean(absolute) * 0.1;
    -0.691 + 10.0 * mean(absolute.max(relative)).log10()
}

#[derive(Debug)]
pub struct Analysis {
    pub peak_dbfs: f64,
    pub true_peak_dbtp: f64,
    pub rms_dbfs: f64,
    pub integrated_lufs: f64,
    pub crest_db: f64,
    pub stereo_correlation: f64,
    pub duration: f64,
}

impl Analysis {
    pub fn measure(audio: &[Stereo], sr: u32) -> Self {
        let interpolator = TruePeak::new();
        let mut sample_peak = 0.0_f32;
        let mut true_peak = 0.0_f32;
        let (mut ll, mut rr, mut lr, mut l, mut r) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, &sample) in audio.iter().enumerate() {
            sample_peak = sample_peak.max(sample.peak());
            true_peak = true_peak.max(interpolator.at(audio, i));
            let (left, right) = (f64::from(sample.l), f64::from(sample.r));
            ll += left * left;
            rr += right * right;
            lr += left * right;
            l += left;
            r += right;
        }
        let n = audio.len().max(1) as f64;
        let rms = db(((ll + rr) / (2.0 * n)).sqrt());
        let peak = db(f64::from(sample_peak));
        let stereo_energy = ((ll - l * l / n).max(0.0) * (rr - r * r / n).max(0.0)).sqrt();
        Self {
            peak_dbfs: peak,
            true_peak_dbtp: db(f64::from(true_peak)),
            rms_dbfs: rms,
            integrated_lufs: loudness(audio, sr),
            crest_db: if sample_peak == 0.0 { 0.0 } else { peak - rms },
            stereo_correlation: if stereo_energy == 0.0 {
                0.0
            } else {
                (lr - l * r / n) / stereo_energy
            }
            .clamp(-1.0, 1.0),
            duration: audio.len() as f64 / f64::from(sr),
        }
    }
}

impl fmt::Display for Analysis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "  Peak:              {:.2} dBFS", self.peak_dbfs)?;
        writeln!(f, "  True peak:         {:.2} dBTP", self.true_peak_dbtp)?;
        writeln!(f, "  RMS:               {:.2} dBFS", self.rms_dbfs)?;
        writeln!(f, "  Integrated:        {:.2} LUFS", self.integrated_lufs)?;
        writeln!(f, "  Crest factor:      {:.2} dB", self.crest_db)?;
        writeln!(f, "  Stereo correlation: {:.3}", self.stereo_correlation)?;
        write!(f, "  Duration:          {:.2} s", self.duration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bs1770_reference_tone_and_silence() {
        let tone: Vec<_> = (0..48_000)
            .map(|i| Stereo::mono(0.1 * (std::f32::consts::TAU * (i % 48) as f32 / 48.0).sin()))
            .collect();
        let metrics = Analysis::measure(&tone, 48_000);
        assert!((metrics.integrated_lufs + 20.0).abs() < 0.15, "{metrics:?}");
        assert!((metrics.crest_db - 3.01).abs() < 0.02);
        assert_eq!(metrics.stereo_correlation, 1.0);
        assert_eq!(
            Analysis::measure(&[], 48_000).integrated_lufs,
            f64::NEG_INFINITY
        );
    }
}
