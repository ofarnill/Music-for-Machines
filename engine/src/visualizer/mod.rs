mod chop;
pub(crate) mod hud;
mod patches;
mod top;

use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use clap::Args;
use serde_json::Value;

use self::chop::{analyze, decode, find_best_window, SAMPLE_RATE};
use self::hud::Hud;
use self::patches::{Patch, Preset};
use self::top::{FrameBuf, Post};

const ALBUM: &str = "Oxide & Telemetry";
const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "flac", "ogg", "opus", "m4a", "aac", "aif", "aiff",
];
type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy)]
enum Start {
    Auto,
    Seconds(f64),
}

fn seconds(value: &str) -> std::result::Result<f64, String> {
    let n: f64 = value.parse().map_err(|_| "expected a time in seconds")?;
    if n.is_finite() && n >= 0. {
        Ok(n)
    } else {
        Err("seconds must be finite and non-negative".into())
    }
}

fn parse_start(value: &str) -> std::result::Result<Start, String> {
    if value == "auto" {
        Ok(Start::Auto)
    } else {
        seconds(value).map(Start::Seconds)
    }
}

fn parse_duration(value: &str) -> std::result::Result<f64, String> {
    let n = seconds(value)?;
    if n == 0. {
        Err("duration must be greater than zero".into())
    } else {
        Ok(n)
    }
}

fn parse_dimension(value: &str) -> std::result::Result<u32, String> {
    let n: u32 = value
        .parse()
        .map_err(|_| "expected an even pixel dimension")?;
    if (2..=8192).contains(&n) && n.is_multiple_of(2) {
        Ok(n)
    } else {
        Err("dimensions must be even and between 2 and 8192 for H.264".into())
    }
}

fn parse_scale(value: &str) -> std::result::Result<f32, String> {
    let scale = value
        .parse::<f32>()
        .map_err(|_| "expected a render scale")?;
    if (0.25..=1.).contains(&scale) {
        Ok(scale)
    } else {
        Err("render scale must be between 0.25 and 1.0".into())
    }
}

fn parse_bitrate(value: &str) -> std::result::Result<u32, String> {
    let (number, unit) = if let Some(s) = value.strip_suffix(['k', 'K']) {
        (s, 1_000.)
    } else if let Some(s) = value.strip_suffix(['m', 'M']) {
        (s, 1_000_000.)
    } else {
        (value, 1.)
    };
    let bps = number
        .parse::<f64>()
        .map_err(|_| "expected a bitrate such as 4800k")?
        * unit;
    if (1_000. ..=1_000_000_000.).contains(&bps) {
        Ok(bps.round() as u32)
    } else {
        Err("video bitrate must be between 1k and 1000M".into())
    }
}

#[derive(Args)]
struct Video {
    #[arg(long, value_enum, default_value = "auto")]
    preset: Preset,
    #[arg(long, default_value_t = 1080, value_parser = parse_dimension)]
    width: u32,
    #[arg(long, default_value_t = 1920, value_parser = parse_dimension)]
    height: u32,
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..=120))]
    fps: u32,
    /// Start time in seconds, or auto to find a hook when clipping.
    #[arg(long, default_value = "auto", value_parser = parse_start)]
    start: Start,
    /// Clip length in seconds (default: the remainder of the track).
    #[arg(long, value_parser = parse_duration)]
    duration: Option<f64>,
    #[arg(long, default_value_t = 18, value_parser = clap::value_parser!(u32).range(0..=51))]
    crf: u32,
    /// Maximum video bitrate in bits/s; k and M suffixes are accepted.
    #[arg(long, default_value = "4800k", value_parser = parse_bitrate)]
    max_bitrate: u32,
    /// Internal drawing scale. The MP4 keeps the requested width and height.
    #[arg(long, default_value_t = 1., value_parser = parse_scale)]
    render_scale: f32,
}

impl Video {
    fn render_dimensions(&self) -> (usize, usize) {
        let even = |size| ((((size as f32 * self.render_scale) * 0.5).round() as usize) * 2).max(2);
        (even(self.width), even(self.height))
    }
}

#[derive(Args)]
pub struct Single {
    #[arg(long)]
    input: PathBuf,
    #[arg(long)]
    output: PathBuf,
    #[arg(long)]
    title: Option<String>,
    #[arg(long)]
    artist: Option<String>,
    #[arg(long)]
    album: Option<String>,
    #[arg(long)]
    track_num: Option<u32>,
    #[command(flatten)]
    video: Video,
}

#[derive(Args)]
pub struct Batch {
    /// Audio directory (also used as a local lookup when a manifest is supplied).
    #[arg(long, required_unless_present = "manifest")]
    input_dir: Option<PathBuf>,
    #[arg(long)]
    manifest: Option<PathBuf>,
    #[arg(long)]
    out_dir: PathBuf,
    #[arg(long)]
    artist: Option<String>,
    #[arg(long)]
    album: Option<String>,
    #[command(flatten)]
    video: Video,
}

struct Track {
    input: PathBuf,
    title: String,
    artist: String,
    album: String,
    number: Option<u32>,
}

fn is_web(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|s| s.starts_with("https://") || s.starts_with("http://"))
}

fn numbered_title(path: &Path) -> (Option<u32>, String) {
    let stem = path
        .file_stem()
        .and_then(|x| x.to_str())
        .unwrap_or("Untitled");
    let offset = stem.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &stem[offset..];
    let (n, title) = if offset > 0 && rest.starts_with(['_', '-', '.', ' ']) {
        (
            stem[..offset].parse().ok(),
            rest.trim_start_matches(['_', '-', '.', ' ']),
        )
    } else {
        (None, stem)
    };
    let title = title.replace(['_', '-'], " ");
    (n, title)
}

pub fn single(args: Single) -> Result {
    let (number, title) = numbered_title(&args.input);
    render(
        &Track {
            input: args.input,
            title: args.title.unwrap_or(title),
            artist: args.artist.unwrap_or_default(),
            album: args.album.unwrap_or_else(|| ALBUM.into()),
            number: args.track_num.or(number),
        },
        &args.output,
        &args.video,
    )
}

pub fn batch(args: Batch) -> Result {
    let tracks = if let Some(manifest) = &args.manifest {
        manifest_tracks(manifest, args.input_dir.as_deref())?
    } else {
        directory_tracks(
            args.input_dir
                .as_deref()
                .ok_or("provide --input-dir or --manifest")?,
        )?
    };
    if tracks.is_empty() {
        return Err("no ready audio tracks found".into());
    }
    let count = tracks.len();
    fs::create_dir_all(&args.out_dir)?;
    for (index, mut track) in tracks.into_iter().enumerate() {
        if let Some(artist) = &args.artist {
            track.artist.clone_from(artist);
        }
        if let Some(album) = &args.album {
            track.album.clone_from(album);
        }
        let mut name = String::new();
        for c in track.title.chars() {
            if c.is_ascii_alphanumeric() {
                name.push(c.to_ascii_lowercase());
            } else if !name.is_empty() && !name.ends_with('_') {
                name.push('_');
            }
            if name.len() >= 96 {
                break;
            }
        }
        let slug = name.trim_end_matches('_');
        let slug = if slug.is_empty() { "track" } else { slug };
        let number = track.number.unwrap_or(index as u32 + 1);
        let output = args.out_dir.join(format!("{number:02}_{slug}.mp4"));
        println!("[{}/{count}] {}", index + 1, track.title);
        render(&track, &output, &args.video)?;
    }
    Ok(())
}

fn directory_tracks(dir: &Path) -> Result<Vec<Track>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| AUDIO_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
        {
            files.push(path);
        }
    }
    files.sort();
    Ok(files
        .into_iter()
        .enumerate()
        .map(|(index, input)| {
            let (number, title) = numbered_title(&input);
            Track {
                input,
                title,
                artist: String::new(),
                album: ALBUM.into(),
                number: number.or(Some(index as u32 + 1)),
            }
        })
        .collect())
}

fn string<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .filter_map(|key| v.get(key)?.as_str())
        .find(|s| !s.trim().is_empty())
}

fn media_path(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty()).or_else(|| {
        string(
            value,
            &[
                "path",
                "local_path",
                "url",
                "attachment_url",
                "download_url",
                "href",
            ],
        )
    })
}

fn manifest_audio(track: &Value) -> Option<&str> {
    const KEYS: &[&str] = &[
        "mp3",
        "mp3_url",
        "audio",
        "audio_url",
        "audio_path",
        "mp3_path",
        "render",
        "render_url",
        "wav",
        "wav_url",
        "path",
    ];
    for location in [
        Some(track),
        track.get("attachments"),
        track.get("files"),
        track.get("renders"),
        track.get("outputs"),
        track.get("assets"),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(audio) = KEYS
            .iter()
            .find_map(|key| location.get(key).and_then(media_path))
        {
            return Some(audio);
        }
        if let Some(audio) = location
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(media_path)
            .find(|s| {
                let name = s.split(['?', '#']).next().unwrap_or(s);
                Path::new(name)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| AUDIO_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
            })
        {
            return Some(audio);
        }
    }
    None
}

fn manifest_tracks(path: &Path, dir: Option<&Path>) -> Result<Vec<Track>> {
    let data: Value =
        serde_json::from_slice(&fs::read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
    tracks_from_manifest(&data, path.parent().unwrap_or_else(|| Path::new(".")), dir)
}

fn tracks_from_manifest(data: &Value, base: &Path, dir: Option<&Path>) -> Result<Vec<Track>> {
    let album_info = data.get("album");
    let album = string(data, &["album", "album_title", "title"])
        .or_else(|| album_info.and_then(|v| string(v, &["title", "name"])))
        .unwrap_or(ALBUM);
    let artist = string(data, &["artist", "album_artist"])
        .or_else(|| album_info.and_then(|v| string(v, &["artist", "album_artist"])))
        .unwrap_or("");
    let entries: Vec<_> = if let Some(list) = data
        .as_array()
        .or_else(|| data.get("tracks").and_then(Value::as_array))
        .or_else(|| album_info?.get("tracks")?.as_array())
    {
        list.iter().map(|track| (None, track)).collect()
    } else if let Some(renders) = data.get("renders").and_then(Value::as_object) {
        let mut entries = renders
            .iter()
            .map(|(key, track)| {
                key.parse::<u32>()
                    .map(|num| (Some(num), track))
                    .map_err(|_| format!("invalid track number in manifest renders: {key}"))
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        entries.sort_unstable_by_key(|(number, _)| *number);
        entries
    } else {
        return Err("manifest must contain a tracks array or a numbered renders object".into());
    };
    let mut tracks = Vec::new();
    for (index, (manifest_number, value)) in entries.into_iter().enumerate() {
        let Some(media) = manifest_audio(value) else {
            continue;
        };
        let clean = media.split(['?', '#']).next().unwrap_or(media);
        let source = Path::new(media);
        let basename = Path::new(clean).file_name();
        let local = dir.and_then(|d| {
            let preferred = d.join(source);
            if !is_web(source) && preferred.is_file() {
                return Some(preferred);
            }
            let name = basename?;
            let attachment = clean
                .strip_prefix("https://app.devin.ai/attachments/")
                .and_then(|tail| tail.split_once('/'))
                .map(|(id, _)| id)
                .filter(|id| {
                    id.len() == 36 && id.bytes().all(|x| x.is_ascii_hexdigit() || x == b'-')
                });
            attachment
                .map(|id| d.join(id).join(name))
                .filter(|p| p.is_file())
                .or_else(|| Some(d.join(name)).filter(|p| p.is_file()))
        });
        let input = local.unwrap_or_else(|| {
            if is_web(source) {
                source.into()
            } else {
                base.join(source)
            }
        });
        let (file_number, file_title) = numbered_title(Path::new(clean));
        let number = manifest_number
            .or_else(|| {
                [
                    "track_num",
                    "track_number",
                    "number",
                    "track",
                    "num",
                    "position",
                    "index",
                ]
                .iter()
                .find_map(|key| {
                    let n = value.get(key)?;
                    n.as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .or_else(|| n.as_str()?.parse().ok())
                })
            })
            .or(file_number)
            .or(Some(index as u32 + 1));
        tracks.push(Track {
            input,
            title: string(value, &["title", "name", "track_title"])
                .map(str::to_owned)
                .unwrap_or(file_title),
            artist: string(value, &["artist"]).unwrap_or(artist).into(),
            album: string(value, &["album"]).unwrap_or(album).into(),
            number,
        });
    }
    Ok(tracks)
}

struct Clip {
    first: usize,
    frames: usize,
    start: f64,
    duration: f64,
    fade: bool,
}

fn clip(audio: &[chop::Frame], samples: usize, video: &Video) -> Result<Clip> {
    let total = samples as f64 / SAMPLE_RATE as f64;
    if total == 0. {
        return Err("audio stream contains no samples".into());
    }
    let fps = f64::from(video.fps);
    let start = match video.start {
        Start::Seconds(start) => start,
        Start::Auto => video.duration.map_or(0., |length| {
            find_best_window(audio, length, video.fps) as f64 / fps
        }),
    };
    if start >= total {
        return Err(format!("start {start:.3}s is outside the audio ({total:.3}s)").into());
    }
    let duration = video.duration.unwrap_or(total - start).min(total - start);
    let first = ((start * fps).round() as usize).min(audio.len() - 1);
    let frames = ((duration * fps).ceil() as usize).max(1);
    Ok(Clip {
        first,
        frames,
        start,
        duration,
        fade: video.duration.is_some() && (start > 0. || duration < total),
    })
}

fn render(track: &Track, output: &Path, video: &Video) -> Result {
    let input = if is_web(&track.input) {
        track.input.clone()
    } else {
        fs::canonicalize(&track.input).map_err(|e| format!("{}: {e}", track.input.display()))?
    };
    if fs::canonicalize(output).is_ok_and(|output| output == input) {
        return Err("audio input and video output must use different files".into());
    }
    let output = std::path::absolute(output)?;
    if let Some(dir) = output.parent() {
        fs::create_dir_all(dir)?;
    }
    let preset = video.preset.resolve(track.number, &track.title);
    println!(
        "Analyzing {} at {} fps ({})",
        track.title,
        video.fps,
        preset.id()
    );
    let samples = decode(&input)?;
    let audio = analyze(&samples, video.fps);
    let clip = clip(&audio, samples.len(), video)?;
    drop(samples);
    let (w, h) = video.render_dimensions();
    let (out_w, out_h) = (video.width, video.height);
    let mut rgb = vec![0; w * h * 3];
    let mut previous = FrameBuf::new(w, h);
    let mut current = FrameBuf::new(w, h);
    let mut post = Post::new(w, h);
    let mut patch = Patch::new(preset, &track.title, track.number);
    let hud = Hud::new(
        &track.album,
        &track.title,
        &track.artist,
        track.number,
        preset.id(),
    );
    let dt = 1. / video.fps as f32;
    println!(
        "Rendering {:.2}s from {:.2}s ({w}x{h} internal, {out_w}x{out_h} MP4, {} frames)",
        clip.duration, clip.start, clip.frames
    );
    let mut command = Command::new("ffmpeg");
    command
        .args([
            "-y", "-v", "error", "-nostdin", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s",
        ])
        .arg(format!("{w}x{h}"))
        .arg("-r")
        .arg(video.fps.to_string())
        .args(["-i", "pipe:0", "-ss"])
        .arg(format!("{:.9}", clip.start))
        .arg("-t")
        .arg(format!("{:.9}", clip.duration))
        .arg("-i")
        .arg(input)
        .args([
            "-map", "0:v:0", "-map", "1:a:0", "-c:v", "libx264", "-preset", "fast", "-crf",
        ])
        .arg(video.crf.to_string())
        .arg("-maxrate")
        .arg(video.max_bitrate.to_string())
        .arg("-bufsize")
        .arg((video.max_bitrate * 2).to_string())
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k"]);
    if (w, h) != (out_w as usize, out_h as usize) {
        command
            .arg("-vf")
            .arg(format!("scale={out_w}:{out_h}:flags=lanczos"));
    }
    if clip.fade {
        let fade_in = 0.12_f64.min(clip.duration * 0.25);
        let fade_out = 0.30_f64.min(clip.duration * 0.25);
        command.arg("-af").arg(format!(
            "afade=t=in:st=0:d={fade_in:.6},afade=t=out:st={:.6}:d={fade_out:.6}",
            clip.duration - fade_out
        ));
    }
    let mut encoder = command
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(&output)
        .stdin(Stdio::piped())
        .spawn()?;
    let mut pipe = encoder.stdin.take().expect("piped stdin");
    let mut next_report = 10;
    let result = (|| -> std::io::Result<()> {
        for i in 0..clip.frames {
            let a = &audio[(clip.first + i).min(audio.len() - 1)];
            let time = i as f32 * dt;
            if i > 0 {
                patch
                    .feedback(a, time, dt)
                    .apply(&previous, &mut current, time);
            }
            patch.draw(&mut current, a, time, dt);
            post.render(&current, &mut rgb, a.flux, i as u32);
            hud.draw(&mut rgb, w, h, a, i, video.fps);
            pipe.write_all(&rgb)?;
            std::mem::swap(&mut previous, &mut current);
            let percent = (i + 1) * 100 / clip.frames;
            if percent >= next_report {
                println!("  {percent}%");
                next_report = (percent / 10 + 1) * 10;
            }
        }
        Ok(())
    })();
    drop(pipe);
    let status = encoder.wait()?;
    if !status.success() {
        return Err(format!(
            "FFmpeg video encode failed ({status}): {}",
            output.display()
        )
        .into());
    }
    result?;
    println!("MP4: {}", output.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(start: Start, duration: Option<f64>) -> Video {
        Video {
            preset: Preset::Auto,
            width: 1080,
            height: 1920,
            fps: 30,
            start,
            duration,
            crf: 18,
            max_bitrate: 4_800_000,
            render_scale: 1.,
        }
    }

    #[test]
    fn clip_validates_empty_and_out_of_range_and_clamps_duration() {
        assert!(clip(&[], 0, &video(Start::Auto, None)).is_err());
        let audio = vec![chop::Frame::default(); 60];
        assert!(clip(&audio, SAMPLE_RATE * 2, &video(Start::Seconds(2.), None)).is_err());
        let clip = clip(
            &audio,
            SAMPLE_RATE * 2,
            &video(Start::Seconds(1.5), Some(3.)),
        )
        .unwrap();
        assert_eq!((clip.first, clip.frames, clip.duration), (45, 15, 0.5));
        assert!(clip.fade);
    }

    #[test]
    fn validates_dimensions_and_times() {
        assert_eq!(parse_dimension("1080").unwrap(), 1080);
        assert!(parse_dimension("1079").is_err());
        assert!(parse_start("NaN").is_err());
        assert!(parse_duration("0").is_err());
        assert!(matches!(parse_start("auto"), Ok(Start::Auto)));
    }

    #[test]
    fn video_scale_and_bitrate_preserve_delivery_dimensions() {
        let mut v = video(Start::Auto, None);
        assert_eq!(v.render_dimensions(), (1080, 1920));
        v.render_scale = parse_scale("0.75").unwrap();
        assert_eq!(v.render_dimensions(), (810, 1440));
        assert!([0.24, 1.01, f32::NAN]
            .iter()
            .all(|s| parse_scale(&s.to_string()).is_err()));
        assert_eq!(parse_bitrate("4800k"), Ok(4_800_000));
        assert_eq!(parse_bitrate("4.8M"), Ok(4_800_000));
        assert!(parse_bitrate("0").is_err());
        assert!(parse_bitrate("nonsense").is_err());
    }

    #[test]
    fn album_renders_preserve_manifest_track_numbers_and_skip_missing_audio() {
        let manifest = serde_json::json!({
            "album": "Oxide & Telemetry",
            "renders": {
                "19": {"title": "Midnight 606 (Reprise: Dawn)", "mp3": "song.mp3"},
                "08": {"title": "In progress"},
                "05": {"title": "Glass Filament", "mp3": "renders/glass.mp3"}
            }
        });
        let tracks = tracks_from_manifest(&manifest, Path::new("album"), None).unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].number, Some(5));
        assert_eq!(tracks[0].input, Path::new("album/renders/glass.mp3"));
        assert_eq!(tracks[1].number, Some(19));
        assert_eq!(tracks[1].title, "Midnight 606 (Reprise: Dawn)");
        assert!(
            tracks_from_manifest(&serde_json::json!({"renders": {}}), Path::new("."), None)
                .unwrap()
                .is_empty()
        );
        assert!(tracks_from_manifest(
            &serde_json::json!({"renders": {"eight": {}}}),
            Path::new("."),
            None
        )
        .is_err());
    }

    #[test]
    fn manifest_audio_supports_local_and_attachment_layouts() {
        assert_eq!(
            manifest_audio(
                &serde_json::json!({"files":{"mp3":{"attachment_url":"https://example.com/a.mp3"}}})
            ),
            Some("https://example.com/a.mp3")
        );
        assert_eq!(
            manifest_audio(&serde_json::json!({"mp3":"renders/01_track.mp3"})),
            Some("renders/01_track.mp3")
        );
        assert_eq!(
            manifest_audio(
                &serde_json::json!({"attachments":[{"url":"https://example.com/a.toml"},{"url":"https://example.com/a.mp3?token=1"}]})
            ),
            Some("https://example.com/a.mp3?token=1")
        );
        assert_eq!(
            manifest_audio(
                &serde_json::json!({"title":"Not rendered","attachments":{"score":"track.toml"}})
            ),
            None
        );
        assert_eq!(
            numbered_title(Path::new("02_A_Song.mp3")),
            (Some(2), "A Song".into())
        );
    }
}
