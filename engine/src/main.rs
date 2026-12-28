mod evolve;
mod fx;
mod mix;
mod render_files;
mod song;
mod strudel;
mod synth;
mod visualizer;
mod wav;

use std::error::Error;
use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};
use render_files::RenderFiles;
use song::Song;

const DEMO: &str = include_str!("../songs/midnight_606.toml");

#[derive(Parser)]
#[command(
    version,
    about = "Render Strudel mini-notation scores with Rust synths"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render a TOML score to stereo PCM WAV.
    Render {
        song: PathBuf,
        #[command(flatten)]
        output: Output,
    },
    /// Render the built-in Midnight 606 demo.
    Demo {
        #[command(flatten)]
        output: Output,
    },
    /// Validate a TOML score and schedule its events without rendering.
    Check { song: PathBuf },
    /// Render a vertical audio-reactive MP4.
    Visualize(visualizer::Single),
    /// Render a directory or album manifest of audio tracks to MP4s.
    VisualizeBatch(visualizer::Batch),
    /// Render, score and breed song variants using a blind listener panel.
    Evolve(evolve::EvolveArgs),
}

#[derive(Args)]
struct Output {
    #[arg(short, long)]
    output: PathBuf,
    #[arg(long, value_name = "JS")]
    export_strudel: Option<PathBuf>,
    #[arg(long, default_value_t = 24, value_parser = parse_bits)]
    bit_depth: u16,
}

fn parse_bits(value: &str) -> Result<u16, String> {
    match value {
        "16" => Ok(16),
        "24" => Ok(24),
        _ => Err("bit depth must be 16 or 24".into()),
    }
}

fn create_parent(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

fn read_score(path: &Path) -> Result<String, Box<dyn Error>> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()).into())
}

fn render(source: Option<&Path>, out: Output) -> Result<(), Box<dyn Error>> {
    let files = RenderFiles::new(&out.output, out.bit_depth);
    if out
        .export_strudel
        .as_deref()
        .is_some_and(|path| files.contains(path))
    {
        return Err("WAV, score and Strudel export must use different paths".into());
    }
    let (score, song) = if let Some(path) = source {
        if files.contains(path) {
            return Err("input score and render artifacts must use different paths".into());
        }
        let score = read_score(path)?;
        let directory = path.parent().unwrap_or_else(|| Path::new("."));
        let score =
            song::inline_scala(score, directory).map_err(|e| format!("{}: {e}", path.display()))?;
        let song = Song::parse(&score).map_err(|e| format!("{}: {e}", path.display()))?;
        (score, song)
    } else {
        (DEMO.to_owned(), Song::parse(DEMO)?)
    };
    println!(
        "Rendering {} ({} BPM, {} cycles, {} sections, {} tracks)",
        song.meta.title,
        song.meta.bpm,
        song.cycles(),
        song.section_count(),
        song.track_count()
    );
    let result = song.render()?;
    create_parent(&out.output)?;
    files.write(&result.audio, song.meta.sample_rate, &score)?;
    println!(
        "WAV: {} ({} Hz, {}-bit stereo)",
        out.output.display(),
        song.meta.sample_rate,
        out.bit_depth
    );
    if files.master != out.output {
        println!("24-bit master: {}", files.master.display());
    }
    println!("Rendered score: {}", files.score.display());
    if let Some(path) = out.export_strudel {
        create_parent(&path)?;
        std::fs::write(&path, song.export_strudel())
            .map_err(|e| format!("{}: {e}", path.display()))?;
        println!("Strudel sketch: {}", path.display());
    }
    println!("Mix/master analysis:\n{}", result.analysis);
    Ok(())
}

fn run(command: Command) -> Result<(), Box<dyn Error>> {
    match command {
        Command::Render { song, output } => render(Some(&song), output),
        Command::Demo { output } => render(None, output),
        Command::Visualize(args) => visualizer::single(args),
        Command::VisualizeBatch(args) => visualizer::batch(args),
        Command::Evolve(args) => evolve::run(args),
        Command::Check { song } => {
            let score = read_score(&song)?;
            let song = Song::parse_in(&score, song.parent().unwrap_or_else(|| Path::new(".")))
                .map_err(|e| format!("{}: {e}", song.display()))?;
            println!(
                "Valid: {} ({} cycles, {} sections, {} tracks, {} scheduled hits)",
                song.meta.title,
                song.cycles(),
                song.section_count(),
                song.track_count(),
                song.check()?
            );
            Ok(())
        }
    }
}

fn main() -> std::process::ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_files::tests::{assert_master, TempDir};
    use std::fs;

    const SCORE: &str = r#"
# Preserve the exact score, including comments and formatting.
[meta]
title = "Master test"
bpm = 120
sample_rate = 24000
tail_seconds = 0
[tracks.lead]
instrument = "soft_sine"
pattern = "c4 e4 g4"
[[arrangement.sections]]
name = "Test"
tracks = ["lead"]
cycles = 1
"#;

    #[test]
    fn render_archives_the_original_score_at_either_bit_depth() {
        let temp = TempDir::new();
        let source = temp.0.join("source.toml");
        fs::write(&source, SCORE).unwrap();
        for bits in [16, 24] {
            let output = temp.0.join(bits.to_string()).join("track.wav");
            render(
                Some(&source),
                Output {
                    output: output.clone(),
                    export_strudel: None,
                    bit_depth: bits,
                },
            )
            .unwrap();
            let master = if bits == 16 {
                let listening = fs::read(&output).unwrap();
                assert_eq!(&listening[34..36], &16_u16.to_le_bytes());
                output.with_extension("master.wav")
            } else {
                assert!(!output.with_extension("master.wav").exists());
                output.clone()
            };
            assert_master(&master);
            assert_eq!(
                fs::read(output.with_extension("song.toml")).unwrap(),
                SCORE.as_bytes()
            );
        }
    }

    #[test]
    fn archived_scala_score_renders_identically_without_the_scale_file() {
        let temp = TempDir::new();
        let source = temp.0.join("source.toml");
        let scale = temp.0.join("scale.scl");
        let text = SCORE.replace("bpm = 120", "bpm = 120\ntuning_scl = \"scale.scl\"");
        fs::write(&source, &text).unwrap();
        fs::write(
            &scale,
            "Test scale\n12\n101.0\n200.0\n300.0\n400.0\n500.0\n600.0\n3/2\n800.0\n900.0\n1000.0\n1100.0\n2\n",
        )
        .unwrap();
        let original = Song::parse_in(&text, &temp.0).unwrap().render().unwrap();
        let output = temp.0.join("renders/track.wav");
        render(
            Some(&source),
            Output {
                output: output.clone(),
                export_strudel: None,
                bit_depth: 24,
            },
        )
        .unwrap();
        fs::remove_file(scale).unwrap();
        let archived = fs::read_to_string(output.with_extension("song.toml")).unwrap();
        let replay = Song::parse(&archived).unwrap().render().unwrap();
        assert!(replay
            .audio
            .iter()
            .map(|frame| (frame.l, frame.r))
            .eq(original.audio.iter().map(|frame| (frame.l, frame.r))));
    }

    #[test]
    fn empty_scores_and_colliding_exports_do_not_produce_render_artifacts() {
        let temp = TempDir::new();
        let source = temp.0.join("source.toml");
        let output = temp.0.join("track.wav");
        let sidecar = output.with_extension("song.toml");
        fs::write(&source, "").unwrap();
        assert!(render(
            Some(&source),
            Output {
                output: output.clone(),
                export_strudel: None,
                bit_depth: 24
            },
        )
        .is_err());
        fs::write(&source, SCORE).unwrap();
        fs::create_dir(temp.0.join("sub")).unwrap();
        let error = render(
            Some(&source),
            Output {
                output: output.clone(),
                export_strudel: Some(temp.0.join("sub/../track.song.toml")),
                bit_depth: 24,
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("must use different paths"));
        assert!(!output.exists());
        assert!(!sidecar.exists());
    }
}
