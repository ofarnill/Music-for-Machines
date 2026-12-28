use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::fx::Stereo;

fn write_pcm(mut writer: impl Write, audio: &[Stereo], sr: u32, bits: u16) -> io::Result<()> {
    let block = match bits {
        16 => 4_u16,
        24 => 6,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected 16 or 24 bits",
            ))
        }
    };
    let size = u32::try_from(audio.len())
        .ok()
        .and_then(|n| n.checked_mul(u32::from(block)))
        .filter(|&n| n <= u32::MAX - 36)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "audio exceeds RIFF size"))?;
    writer.write_all(b"RIFF")?;
    writer.write_all(&(36 + size).to_le_bytes())?;
    writer.write_all(b"WAVEfmt ")?;
    writer.write_all(&16_u32.to_le_bytes())?;
    writer.write_all(&1_u16.to_le_bytes())?;
    writer.write_all(&2_u16.to_le_bytes())?;
    writer.write_all(&sr.to_le_bytes())?;
    writer.write_all(&(sr * u32::from(block)).to_le_bytes())?;
    writer.write_all(&block.to_le_bytes())?;
    writer.write_all(&bits.to_le_bytes())?;
    writer.write_all(b"data")?;
    writer.write_all(&size.to_le_bytes())?;
    let width = usize::from(bits / 8);
    let scale = (1 << (bits - 1)) as f32;
    for sample in audio {
        let encode = |x: f32| ((x * scale).round().clamp(-scale, scale - 1.0) as i32).to_le_bytes();
        let mut frame = [0; 6];
        frame[..width].copy_from_slice(&encode(sample.l)[..width]);
        frame[width..width * 2].copy_from_slice(&encode(sample.r)[..width]);
        writer.write_all(&frame[..width * 2])?;
    }
    writer.flush()
}

pub fn write(path: &Path, audio: &[Stereo], sr: u32, bits: u16) -> io::Result<()> {
    write_pcm(BufWriter::new(File::create(path)?), audio, sr, bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_stereo_pcm_in_both_bit_depths() {
        for bits in [16, 24] {
            let mut wav = Vec::new();
            write_pcm(&mut wav, &[Stereo::new(-1.0, 1.0)], 48_000, bits).unwrap();
            assert_eq!(&wav[..4], b"RIFF");
            assert_eq!(&wav[8..16], b"WAVEfmt ");
            assert_eq!(&wav[22..24], &2_u16.to_le_bytes());
            assert_eq!(&wav[34..36], &bits.to_le_bytes());
            assert_eq!(&wav[36..40], b"data");
            let width = usize::from(bits / 8);
            assert_eq!(wav[44 + width - 1], 0x80);
            assert_eq!(wav[44 + width * 2 - 1], 0x7f);
        }
        let mut wav = Vec::new();
        write_pcm(&mut wav, &[], 48_000, 24).unwrap();
        assert_eq!(wav.len(), 44);
        assert!(write_pcm(&mut wav, &[], 48_000, 8).is_err());
    }
}
