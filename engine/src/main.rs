mod evolve;
mod fx;
mod mix;
mod song;
mod strudel;
mod synth;
mod visualizer;
mod wav;

use std::error::Error;
use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};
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

fn load(path: &Path) -> Result<Song, Box<dyn Error>> {
    let score = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Song::parse_in(&score, path.parent().unwrap_or_else(|| Path::new(".")))
        .map_err(|e| format!("{}: {e}", path.display()).into())
}

fn render(song: Song, out: Output) -> Result<(), Box<dyn Error>> {
    if out.export_strudel.as_ref() == Some(&out.output) {
        return Err("WAV output and Strudel export must use different paths".into());
    }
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
    wav::write(
        &out.output,
        &result.audio,
        song.meta.sample_rate,
        out.bit_depth,
    )
    .map_err(|e| format!("{}: {e}", out.output.display()))?;
    println!(
        "WAV: {} ({} Hz, {}-bit stereo)",
        out.output.display(),
        song.meta.sample_rate,
        out.bit_depth
    );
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
        Command::Render { song, output } => render(load(&song)?, output),
        Command::Demo { output } => render(Song::parse(DEMO)?, output),
        Command::Visualize(args) => visualizer::single(args),
        Command::VisualizeBatch(args) => visualizer::batch(args),
        Command::Evolve(args) => evolve::run(args),
        Command::Check { song } => {
            let song = load(&song)?;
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
