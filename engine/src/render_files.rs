use std::error::Error;
use std::path::{Path, PathBuf};

use crate::{fx::Stereo, wav};

fn absolute_target(path: &Path) -> std::io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    if let Ok(target) = path.canonicalize() {
        return Ok(target);
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(parent) = parent.canonicalize() {
            return Ok(parent.join(name));
        }
    }
    Ok(path)
}

pub(crate) struct RenderFiles<'a> {
    output: &'a Path,
    bit_depth: u16,
    pub master: PathBuf,
    pub score: PathBuf,
}

impl<'a> RenderFiles<'a> {
    pub fn new(output: &'a Path, bit_depth: u16) -> Self {
        Self {
            output,
            bit_depth,
            master: if bit_depth == 24 {
                output.to_owned()
            } else {
                output.with_extension("master.wav")
            },
            score: output.with_extension("song.toml"),
        }
    }

    pub fn contains(&self, path: &Path) -> bool {
        let target = absolute_target(path);
        [self.output, &self.master, &self.score]
            .into_iter()
            .any(|artifact| {
                artifact == path
                    || absolute_target(artifact).is_ok_and(|artifact| {
                        target.as_ref().is_ok_and(|target| &artifact == target)
                    })
            })
    }

    pub fn write(
        &self,
        audio: &[Stereo],
        sample_rate: u32,
        score: &str,
    ) -> Result<(), Box<dyn Error>> {
        wav::write(&self.master, audio, sample_rate, 24)
            .map_err(|e| format!("{}: {e}", self.master.display()))?;
        if self.bit_depth != 24 {
            wav::write(self.output, audio, sample_rate, self.bit_depth)
                .map_err(|e| format!("{}: {e}", self.output.display()))?;
        }
        std::fs::write(&self.score, score).map_err(|e| format!("{}: {e}", self.score.display()))?;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                std::env::temp_dir().join(format!("idm-render-{}-{unique}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn assert_master(path: &Path) {
        let wav = fs::read(path).unwrap();
        assert!(wav.len() > 44);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(&wav[20..24], &[1, 0, 2, 0]);
        assert_eq!(&wav[32..36], &[6, 0, 24, 0]);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(
            u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize,
            wav.len() - 44
        );
        assert_eq!((wav.len() - 44) % 6, 0);
    }
}
