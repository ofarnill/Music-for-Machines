use std::io::{self, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

pub const SAMPLE_RATE: usize = 44_100;
const FFT: usize = 2048;
const WAVE: usize = 256;
const EDGES: [f32; 6] = [20., 80., 250., 800., 3500., 16000.];

#[derive(Clone)]
pub struct Frame {
    pub bands: [f32; 5],
    pub spectrum: [f32; 64],
    pub rms: f32,
    pub flux: f32,
    pub centroid: f32,
    pub stereo_width: f32,
    pub waveform: [(f32, f32); WAVE],
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            bands: [0.; 5],
            spectrum: [0.; 64],
            rms: 0.,
            flux: 0.,
            centroid: 0.,
            stereo_width: 0.,
            waveform: [(0., 0.); WAVE],
        }
    }
}

pub fn decode(path: &Path) -> io::Result<Vec<(f32, f32)>> {
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-f", "f32le", "-ac", "2", "-ar", "44100", "-vn", "pipe:1"])
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| {
        let mut reader = BufReader::new(child.stdout.take().expect("piped stdout"));
        let mut samples = Vec::new();
        let mut bytes = [0; 8];
        while reader.read(&mut bytes[..1])? != 0 {
            reader.read_exact(&mut bytes[1..])?;
            let sample = |b: &[u8]| {
                let x = f32::from_le_bytes(b.try_into().expect("four bytes"));
                if x.is_finite() {
                    x
                } else {
                    0.
                }
            };
            samples.push((sample(&bytes[..4]), sample(&bytes[4..])));
        }
        Ok(samples)
    })();
    let status = child.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "FFmpeg audio decode failed ({status})"
        )));
    }
    result
}

struct Radix2 {
    window: [f32; FFT],
    permutation: [usize; FFT],
    twiddles: [(f32, f32); FFT / 2],
}

impl Radix2 {
    fn new() -> Self {
        use std::f32::consts::TAU;
        Self {
            window: std::array::from_fn(|i| 0.5 - 0.5 * (TAU * i as f32 / (FFT - 1) as f32).cos()),
            permutation: std::array::from_fn(|i: usize| {
                i.reverse_bits() >> (usize::BITS - FFT.ilog2())
            }),
            twiddles: std::array::from_fn(|i| {
                let (s, c) = (-TAU * i as f32 / FFT as f32).sin_cos();
                (c, s)
            }),
        }
    }

    fn magnitudes(&self, input: &[(f32, f32); FFT]) -> [f32; FFT / 2] {
        let mut values = [(0., 0.); FFT];
        for (i, v) in values.iter_mut().enumerate() {
            let j = self.permutation[i];
            let (l, r) = input[j];
            *v = (l * self.window[j], r * self.window[j]);
        }
        let mut size = 2;
        while size <= FFT {
            let half = size / 2;
            for block in values.chunks_exact_mut(size) {
                for j in 0..half {
                    let (wr, wi) = self.twiddles[j * FFT / size];
                    let (r, i) = block[j + half];
                    let (tr, ti) = (r * wr - i * wi, r * wi + i * wr);
                    let (ar, ai) = block[j];
                    block[j] = (ar + tr, ai + ti);
                    block[j + half] = (ar - tr, ai - ti);
                }
            }
            size *= 2;
        }
        // Pack left and right into one transform; conjugate pairs sum their power.
        std::array::from_fn(|i| {
            let (a, b) = values[i];
            let (c, d) = values[(FFT - i) % FFT];
            ((a * a + b * b + c * c + d * d) * 0.5).sqrt() / FFT as f32
        })
    }
}

fn band_power(spectrum: &[f32], lo: f32, hi: f32) -> f32 {
    let hz = SAMPLE_RATE as f32 / FFT as f32;
    let left = lo / hz;
    let right = hi / hz;
    let first = (left + 0.5).floor() as usize;
    let last = ((right + 0.5).ceil() as usize).min(spectrum.len());
    let mut total = 0.;
    for (i, &value) in spectrum.iter().enumerate().take(last).skip(first) {
        let bin = i as f32;
        let overlap = (right.min(bin + 0.5) - left.max(bin - 0.5)).max(0.);
        total += value * value * overlap;
    }
    total
}

fn lag(next: f32, previous: f32, fps: u32, attack: f32, release: f32) -> f32 {
    let time = if next > previous { attack } else { release };
    let weight = 1. - (-1. / (time * fps as f32)).exp();
    previous + weight * (next - previous)
}

fn normalize(frames: &mut [Frame], get: impl Fn(&mut Frame) -> &mut f32) {
    let mut values: Vec<_> = frames.iter_mut().map(|f| *get(f)).collect();
    if values.is_empty() {
        return;
    }
    values.sort_unstable_by(f32::total_cmp);
    let floor = values[values.len() - 1] * 0.12;
    let first = values.partition_point(|&x| x <= floor);
    if first == values.len() {
        return;
    }
    let p95 = values[first + (values.len() - 1 - first) * 95 / 100].max(1e-9);
    for frame in frames {
        let v = get(frame);
        *v = (*v / p95).clamp(0., 1.);
    }
}

pub fn analyze(samples: &[(f32, f32)], fps: u32) -> Vec<Frame> {
    if samples.is_empty() || fps == 0 {
        return Vec::new();
    }
    let fft = Radix2::new();
    let log_edges: [f32; 65] = std::array::from_fn(|i| 20. * 800_f32.powf(i as f32 / 64.));
    let mut previous = Frame::default();
    let mut previous_mags = [0.; FFT / 2];
    let count = (samples.len() * fps as usize).div_ceil(SAMPLE_RATE);
    let mut output = Vec::with_capacity(count);
    for index in 0..count {
        let center = index * SAMPLE_RATE / fps as usize;
        if center >= samples.len() {
            break;
        }
        let get = |i: usize| {
            (center + i)
                .checked_sub(FFT / 2)
                .and_then(|n| samples.get(n).copied())
                .unwrap_or_default()
        };
        let data = std::array::from_fn(get);
        let mags = fft.magnitudes(&data);
        let mut frame = Frame::default();
        for i in 0..5 {
            frame.bands[i] = lag(
                band_power(&mags, EDGES[i], EDGES[i + 1]).sqrt(),
                previous.bands[i],
                fps,
                0.024,
                0.16,
            );
        }
        for i in 0..64 {
            let value = (band_power(&mags, log_edges[i], log_edges[i + 1])
                / ((log_edges[i + 1] - log_edges[i]) * FFT as f32 / SAMPLE_RATE as f32))
                .sqrt();
            frame.spectrum[i] = lag(value, previous.spectrum[i], fps, 0.022, 0.13);
        }
        let (energy, side) = data.iter().fold((0., 0.), |(e, s), &(l, r)| {
            (e + l * l + r * r, s + (l - r) * (l - r))
        });
        frame.rms = lag(
            (energy / (2 * FFT) as f32).sqrt(),
            previous.rms,
            fps,
            0.022,
            0.15,
        );
        frame.stereo_width = lag(
            (side / (2. * energy + 1e-12)).clamp(0., 1.),
            previous.stereo_width,
            fps,
            0.045,
            0.16,
        );
        let (total, weighted, flux) = mags
            .iter()
            .enumerate()
            .skip(1)
            .fold((0., 0., 0.), |(t, w, f), (i, &m)| {
                (t + m, w + m * i as f32, f + (m - previous_mags[i]).max(0.))
            });
        frame.centroid = lag(
            weighted / (total * (FFT / 2) as f32 + 1e-12),
            previous.centroid,
            fps,
            0.05,
            0.16,
        );
        frame.flux = lag(flux, previous.flux, fps, 0.008, 0.075);
        frame.waveform = std::array::from_fn(|i| data[FFT / 2 - WAVE / 2 + i]);
        previous = frame.clone();
        previous_mags = mags;
        output.push(frame);
    }
    normalize(&mut output, |f| &mut f.rms);
    normalize(&mut output, |f| &mut f.flux);
    for i in 0..5 {
        normalize(&mut output, |f| &mut f.bands[i]);
    }
    // Use one reference for the entire spectrum to retain its shape.
    let mut peaks: Vec<_> = output
        .iter()
        .map(|f| f.spectrum.iter().copied().fold(0., f32::max))
        .collect();
    peaks.sort_unstable_by(f32::total_cmp);
    let limit = peaks[(peaks.len() - 1) * 95 / 100]
        .max(peaks[peaks.len() - 1] * 0.15)
        .max(1e-9);
    for frame in &mut output {
        for bin in &mut frame.spectrum {
            *bin = (*bin / limit).clamp(0., 1.);
        }
    }
    output
}

pub fn find_best_window(frames: &[Frame], duration_secs: f64, fps: u32) -> usize {
    let length = (duration_secs * f64::from(fps)).ceil() as usize;
    if length == 0 || length >= frames.len() {
        return 0;
    }
    let score = |f: &Frame| {
        0.62 * f.rms + 0.25 * f.flux * f.rms.sqrt() + 0.13 * f.bands.iter().sum::<f32>() / 5.
    };
    let mut sum: f32 = frames[..length].iter().map(score).sum();
    let mut best = (sum, 0);
    for i in 1..=frames.len() - length {
        sum += score(&frames[i + length - 1]) - score(&frames[i - 1]);
        if frames[i].rms < 0.035 {
            continue;
        }
        let rating = sum + 0.25 * score(&frames[i]);
        if rating > best.0 {
            best = (rating, i);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_centers_a_tone_and_preserves_antiphase() {
        let tone = std::array::from_fn(|i| {
            let v = (std::f32::consts::TAU * 9. * i as f32 / FFT as f32).sin();
            (v, -v)
        });
        let bins = Radix2::new().magnitudes(&tone);
        assert!(bins[9] > 0.24);
        assert!(band_power(&bins, 80., 250.) > 100. * band_power(&bins, 250., 800.));
        let analyzed = analyze(&tone, 30);
        assert!(analyzed.iter().all(|f| f.stereo_width > 0.5));
        assert!(analyzed.iter().any(|f| f.rms > 0.9));
    }

    #[test]
    fn empty_and_silent_audio_stay_flat() {
        assert!(analyze(&[], 30).is_empty());
        let frames = analyze(&[(0., 0.); SAMPLE_RATE], 30);
        assert_eq!(frames.len(), 30);
        assert!(frames
            .iter()
            .all(|f| f.rms == 0. && f.flux == 0. && f.spectrum == [0.; 64]));
        assert_eq!(find_best_window(&frames, 0.5, 30), 0);
    }

    #[test]
    fn hook_skips_silence_and_favors_onsets() {
        let mut frames = vec![Frame::default(); 50];
        for (i, f) in frames.iter_mut().enumerate().skip(20) {
            f.rms = 0.6;
            f.flux = if (30..40).contains(&i) { 0.9 } else { 0.05 };
        }
        assert_eq!(find_best_window(&frames, 1., 10), 30);
        assert_eq!(find_best_window(&frames, 10., 10), 0);
    }
}
