mod genome;
mod panel;

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use rayon::prelude::*;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::{
    parse_bits,
    render_files::RenderFiles,
    song::{self, Song},
};

use genome::{apply_genome, Genome, Rng};
use panel::{
    build_pairs, score_generation, validate_verdicts, BlindKeyEntry, PanelVerdict, VariantScore,
};

#[derive(Args)]
pub(super) struct EvolveArgs {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render the initial population and prepare blind A/B files.
    Init {
        #[arg(long)]
        song: PathBuf,
        /// Starting genome JSON; omitted controls use the default genome.
        #[arg(long)]
        genome: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 4)]
        pop: usize,
        #[arg(long, default_value_t = 42)]
        seed: u64,
        #[arg(long, default_value_t = 0.25)]
        sigma: f64,
        #[arg(long)]
        preview_cycles: Option<usize>,
        #[arg(long)]
        max_pairs: Option<usize>,
        #[arg(long, default_value_t = 16, value_parser = parse_bits)]
        bit_depth: u16,
    },
    /// Import the full JSON array of listener verdicts and score a generation.
    Record {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        gen: usize,
        #[arg(long)]
        verdicts: PathBuf,
    },
    /// Keep the top rated variants and render a new generation.
    Breed {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        gen: usize,
        #[arg(long, default_value_t = 2)]
        keep: usize,
        #[arg(long, default_value_t = 0.20)]
        sigma: f64,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        max_pairs: Option<usize>,
    },
    /// Show best and mean scores for each rated generation.
    Status {
        #[arg(long)]
        dir: PathBuf,
    },
}

#[derive(Serialize, Deserialize)]
struct RunConfig {
    pop: usize,
    seed: u64,
    sigma: f64,
    preview_cycles: Option<usize>,
    max_pairs: Option<usize>,
    bit_depth: u16,
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, Box<dyn Error>> {
    let data = fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
    serde_json::from_slice(&data).map_err(|err| format!("{}: {err}", path.display()).into())
}

fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), Box<dyn Error>> {
    let mut data = serde_json::to_vec_pretty(value)?;
    data.push(b'\n');
    fs::write(path, data).map_err(|err| format!("{}: {err}", path.display()).into())
}

fn gen_dir(dir: &Path, generation: usize) -> PathBuf {
    dir.join(format!("gen_{generation:03}"))
}

fn genome_id(generation: usize, variant: usize) -> String {
    format!("g{generation:03}_v{variant:03}")
}

fn validate_options(sigma: f64, max_pairs: Option<usize>) -> Result<(), Box<dyn Error>> {
    if !sigma.is_finite() || sigma < 0.0 {
        return Err("sigma must be finite and nonnegative".into());
    }
    if max_pairs == Some(0) {
        return Err("max pairs must be positive".into());
    }
    Ok(())
}

fn load_base(dir: &Path) -> Result<String, Box<dyn Error>> {
    let text = fs::read_to_string(dir.join("base.toml"))?;
    let mut score: toml::Value = toml::from_str(&text)?;
    if let Some(reference) = score
        .get_mut("meta")
        .and_then(|meta| meta.get_mut("tuning_scl"))
    {
        *reference = toml::Value::String("tuning.scl".into());
        return Ok(song::inline_scala(toml::to_string(&score)?, dir)?);
    }
    Ok(text)
}

fn render_variant(
    dir: &Path,
    base: &str,
    genome: &Genome,
    config: &RunConfig,
) -> Result<(), Box<dyn Error>> {
    let score = apply_genome(base, genome, config.preview_cycles)?;
    let song = Song::parse(&score)?;
    fs::write(
        dir.join("scores").join(format!("{}.toml", genome.id)),
        &score,
    )?;
    let rendered = song.render()?;
    let output = dir.join("renders").join(format!("{}.wav", genome.id));
    RenderFiles::new(&output, config.bit_depth).write(
        &rendered.audio,
        song.meta.sample_rate,
        &score,
    )?;
    write_json(&output.with_extension("genome.json"), genome)?;
    Ok(())
}

fn write_generation(
    dir: &Path,
    generation: usize,
    genomes: &[Genome],
    config: &RunConfig,
    rng: &mut Rng,
    max_pairs: Option<usize>,
) -> Result<(), Box<dyn Error>> {
    let base = load_base(dir)?;
    let folder = gen_dir(dir, generation);
    fs::create_dir(&folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    let result = (|| {
        for name in ["scores", "renders", "blind"] {
            fs::create_dir(folder.join(name))?;
        }
        genomes.par_iter().try_for_each(|genome| {
            render_variant(&folder, &base, genome, config)
                .map_err(|err| format!("{}: {err}", genome.id))
        })?;
        let ids: Vec<_> = genomes.iter().map(|g| g.id.clone()).collect();
        let (pairs, key) = build_pairs(&ids, rng, max_pairs);
        for (pair, entry) in pairs.iter().zip(&key) {
            for (id, name) in [
                (&entry.genome_a, &pair.file_a),
                (&entry.genome_b, &pair.file_b),
            ] {
                fs::copy(
                    folder.join("renders").join(format!("{id}.wav")),
                    folder.join("blind").join(name),
                )?;
            }
        }
        write_json(&folder.join("genomes.json"), genomes)?;
        write_json(&folder.join("blind_key.json"), &key)?;
        write_json(&folder.join("pairs.json"), &pairs)?;
        println!(
            "{}: rendered {} variants and prepared {} blind pairs",
            folder.display(),
            genomes.len(),
            pairs.len()
        );
        println!(
            "Share only pairs.json and blind/ with listeners (file names are relative to blind/)."
        );
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&folder);
    }
    result
}

fn init(
    song: &Path,
    genome: Option<&Path>,
    out: &Path,
    config: RunConfig,
) -> Result<(), Box<dyn Error>> {
    validate_options(config.sigma, config.max_pairs)?;
    if config.pop < 2 {
        return Err("population must contain at least two variants".into());
    }
    if config.preview_cycles == Some(0) {
        return Err("preview cycles must be positive".into());
    }
    let base = fs::read_to_string(song)?;
    let source = song.parent().unwrap_or_else(|| Path::new("."));
    Song::parse_in(&base, source)?;
    let score: toml::Value = toml::from_str(&base)?;
    let tuning = score
        .get("meta")
        .and_then(|meta| meta.get("tuning_scl"))
        .and_then(toml::Value::as_str)
        .map(|reference| fs::read(source.join(reference)))
        .transpose()?;
    let mut baseline = match genome {
        Some(path) => read_json::<Genome>(path)?,
        None => Genome::baseline(),
    };
    baseline.id = genome_id(0, 0);
    baseline.generation = 0;
    baseline.parents.clear();
    fs::create_dir_all(out)?;
    if fs::read_dir(out)?.next().is_some() {
        return Err(format!("output directory must be empty: {}", out.display()).into());
    }
    let result = (|| {
        let mut rng = Rng::new(config.seed);
        let mut genomes = vec![baseline.clone()];
        genomes.extend(
            (1..config.pop).map(|i| baseline.mutate(genome_id(0, i), 0, &mut rng, config.sigma)),
        );
        fs::write(out.join("base.toml"), base)?;
        if let Some(scale) = tuning {
            fs::write(out.join("tuning.scl"), scale)?;
        }
        write_json(&out.join("run.json"), &config)?;
        write_generation(out, 0, &genomes, &config, &mut rng, config.max_pairs)
    })();
    if result.is_err() {
        for file in ["run.json", "base.toml", "tuning.scl"] {
            let _ = fs::remove_file(out.join(file));
        }
    }
    result
}

fn record(dir: &Path, generation: usize, verdict_path: &Path) -> Result<(), Box<dyn Error>> {
    let folder = gen_dir(dir, generation);
    let genomes: Vec<Genome> = read_json(&folder.join("genomes.json"))?;
    let key: Vec<BlindKeyEntry> = read_json(&folder.join("blind_key.json"))?;
    let verdicts: Vec<PanelVerdict> = read_json(verdict_path)?;
    validate_verdicts(&key, &verdicts)?;
    let ids: Vec<_> = genomes.into_iter().map(|g| g.id).collect();
    let scores = score_generation(&ids, &key, &verdicts);
    write_json(&folder.join("verdicts.json"), &verdicts)?;
    write_json(&folder.join("leaderboard.json"), &scores)?;
    println!(
        "{:<14} {:>7} {:>5} {:>5} {:>5} {:>8} {:>7}",
        "Genome", "/10", "Wins", "Loss", "Ties", "Elo", "Ratings"
    );
    for s in scores {
        let mean = if s.rating_count == 0 {
            "-".into()
        } else {
            format!("{:.2}", s.mean_score)
        };
        println!(
            "{:<14} {:>7} {:>5} {:>5} {:>5} {:>8.1} {:>7}",
            s.genome_id, mean, s.wins, s.losses, s.ties, s.elo, s.rating_count
        );
    }
    Ok(())
}

fn breed(
    dir: &Path,
    generation: usize,
    keep: usize,
    sigma: f64,
    seed: Option<u64>,
    max_pairs: Option<usize>,
) -> Result<(), Box<dyn Error>> {
    let config: RunConfig = read_json(&dir.join("run.json"))?;
    let max_pairs = max_pairs.or(config.max_pairs);
    validate_options(sigma, max_pairs)?;
    if keep == 0 || keep > config.pop {
        return Err(format!("keep must be between 1 and {}", config.pop).into());
    }
    let next = generation
        .checked_add(1)
        .ok_or("generation number overflow")?;
    let folder = gen_dir(dir, generation);
    let scores: Vec<VariantScore> = read_json(&folder.join("leaderboard.json"))?;
    let by_id: BTreeMap<_, _> = read_json::<Vec<Genome>>(&folder.join("genomes.json"))?
        .into_iter()
        .map(|genome| (genome.id.clone(), genome))
        .collect();
    let mut elites = Vec::new();
    for s in scores.into_iter().filter(|s| s.rating_count > 0).take(keep) {
        elites.push(
            by_id
                .get(&s.genome_id)
                .ok_or("leaderboard references an unknown genome")?
                .clone(),
        );
    }
    if elites.len() != keep {
        return Err(format!(
            "only {} variants were rated; need {keep} to breed",
            elites.len()
        )
        .into());
    }
    let mut rng = Rng::new(seed.unwrap_or_else(|| config.seed.wrapping_add(next as u64)));
    let mut genomes = elites.clone();
    for i in keep..config.pop {
        let a = rng.index(keep);
        let id = genome_id(next, i);
        if keep == 1 {
            genomes.push(elites[a].mutate(id, next, &mut rng, sigma));
        } else {
            let b = rng.index(keep - 1);
            let b = if b >= a { b + 1 } else { b };
            genomes.push(Genome::crossover(
                &elites[a], &elites[b], id, next, &mut rng, sigma,
            ));
        }
    }
    write_generation(dir, next, &genomes, &config, &mut rng, max_pairs)
}

fn status(dir: &Path) -> Result<(), Box<dyn Error>> {
    let mut scored = BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(gen) = name
            .to_str()
            .and_then(|s| s.strip_prefix("gen_"))
            .and_then(|s| s.parse::<usize>().ok())
        else {
            continue;
        };
        let leaderboard = entry.path().join("leaderboard.json");
        if leaderboard.try_exists()? {
            let scores: Vec<VariantScore> = read_json(&leaderboard)?;
            let mut mean_scores = scores
                .iter()
                .filter(|s| s.rating_count > 0)
                .map(|s| s.mean_score);
            if let Some(first) = mean_scores.next() {
                let (best, sum, count) = mean_scores
                    .fold((first, first, 1), |(best, sum, count), score| {
                        (best.max(score), sum + score, count + 1)
                    });
                scored.insert(gen, (best, sum / f64::from(count), count));
            }
        }
    }
    if scored.is_empty() {
        println!("No scored generations.");
    }
    for (gen, (best, mean, count)) in scored {
        println!("gen_{gen:03}: best {best:.2}/10, mean {mean:.2}/10 ({count} rated variants)");
    }
    Ok(())
}

pub(super) fn run(args: EvolveArgs) -> Result<(), Box<dyn Error>> {
    match args.command {
        Command::Init {
            song,
            genome,
            out,
            pop,
            seed,
            sigma,
            preview_cycles,
            max_pairs,
            bit_depth,
        } => init(
            &song,
            genome.as_deref(),
            &out,
            RunConfig {
                pop,
                seed,
                sigma,
                preview_cycles,
                max_pairs,
                bit_depth,
            },
        ),
        Command::Record { dir, gen, verdicts } => record(&dir, gen, &verdicts),
        Command::Breed {
            dir,
            gen,
            keep,
            sigma,
            seed,
            max_pairs,
        } => breed(&dir, gen, keep, sigma, seed, max_pairs),
        Command::Status { dir } => status(&dir),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_files::tests::assert_master;

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn assert_variant_artifacts(folder: &Path, genomes: &[Genome], base: &str) {
        for genome in genomes {
            let output = folder.join("renders").join(format!("{}.wav", genome.id));
            assert_master(&output.with_extension("master.wav"));
            let expected = apply_genome(base, genome, Some(1)).unwrap();
            let score = fs::read_to_string(output.with_extension("song.toml")).unwrap();
            assert_eq!(score, expected);
            assert_eq!(
                score,
                fs::read_to_string(folder.join("scores").join(format!("{}.toml", genome.id)))
                    .unwrap()
            );
            let saved: Genome = read_json(&output.with_extension("genome.json")).unwrap();
            assert_eq!(
                serde_json::to_value(saved).unwrap(),
                serde_json::to_value(genome).unwrap()
            );
        }
    }

    #[test]
    fn album_seed_keeps_a_master_and_the_applied_inputs() {
        let temp = crate::render_files::tests::TempDir::new();
        let album = Path::new(env!("CARGO_MANIFEST_DIR")).join("seeds/album/01_recursive_wake");
        let song = album.join("song.toml");
        let out = temp.0.join("album");
        init(
            &song,
            Some(&album.join("genome.json")),
            &out,
            RunConfig {
                pop: 2,
                seed: 3611,
                sigma: 0.25,
                preview_cycles: Some(1),
                max_pairs: Some(1),
                bit_depth: 16,
            },
        )
        .unwrap();
        let generation = gen_dir(&out, 0);
        let genomes: Vec<Genome> = read_json(&generation.join("genomes.json")).unwrap();
        assert_eq!(genomes.len(), 2);
        assert_variant_artifacts(&generation, &genomes, &fs::read_to_string(song).unwrap());
    }

    #[test]
    fn renders_blinds_records_and_breeds_a_generation() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp = TempDir(
            std::env::temp_dir().join(format!("idm-evolve-{}-{unique}", std::process::id())),
        );
        fs::create_dir(&temp.0).unwrap();
        let out = temp.0.join("run");
        let song = temp.0.join("song.toml");
        let text = include_str!("../../songs/midnight_606.toml")
            .replace("sample_rate = 48000", "sample_rate = 24000")
            .replace("tail_seconds = 5.45", "tail_seconds = 0.0");
        fs::write(&song, &text).unwrap();
        let seed = temp.0.join("genome.json");
        fs::write(&seed, r#"{"id":"seed","generation":77,"parents":["demo"],"bpm_scale":1.1,"math_partial_offset":2.0}"#).unwrap();
        init(
            &song,
            Some(&seed),
            &out,
            RunConfig {
                pop: 3,
                seed: 42,
                sigma: 0.25,
                preview_cycles: Some(1),
                max_pairs: None,
                bit_depth: 16,
            },
        )
        .unwrap();
        assert_eq!(fs::read_to_string(out.join("base.toml")).unwrap(), text);
        let initial = gen_dir(&out, 0);
        let founders: Vec<Genome> = read_json(&initial.join("genomes.json")).unwrap();
        assert_variant_artifacts(&initial, &founders, &text);
        assert_eq!(founders[0].id, "g000_v000");
        assert_eq!(founders[0].generation, 0);
        assert!(founders[0].parents.is_empty());
        assert_eq!(founders[0].bpm_scale, 1.1);
        assert_eq!(founders[0].math_partial_offset, 2.0);
        let pairs: Vec<panel::BlindPair> = read_json(&initial.join("pairs.json")).unwrap();
        let key: Vec<BlindKeyEntry> = read_json(&initial.join("blind_key.json")).unwrap();
        assert_eq!(pairs.len(), 3);
        for (pair, entry) in pairs.iter().zip(&key) {
            for (id, file) in [
                (&entry.genome_a, &pair.file_a),
                (&entry.genome_b, &pair.file_b),
            ] {
                let raw = fs::read(initial.join("renders").join(format!("{id}.wav"))).unwrap();
                assert!(raw.len() > 44);
                assert_eq!(&raw[..4], b"RIFF");
                assert_eq!(raw, fs::read(initial.join("blind").join(file)).unwrap());
            }
        }
        status(&out).unwrap();
        assert!(breed(&out, 0, 2, 0.20, None, None).is_err());
        let verdict_path = temp.0.join("test-verdicts.json");
        fs::write(&verdict_path, "[]").unwrap();
        assert!(record(&out, 0, &verdict_path).is_err());
        assert!(!initial.join("leaderboard.json").exists());
        let verdicts: Vec<_> = key
            .into_iter()
            .map(|pair| PanelVerdict {
                pair_id: pair.pair_id,
                listener: "synthetic test listener".into(),
                winner: "A".into(),
                score_a: 9.0,
                score_b: 4.0,
                notes: None,
            })
            .collect();
        write_json(&verdict_path, &verdicts).unwrap();
        record(&out, 0, &verdict_path).unwrap();
        status(&out).unwrap();
        breed(&out, 0, 2, 0.20, None, None).unwrap();
        let scores: Vec<VariantScore> = read_json(&initial.join("leaderboard.json")).unwrap();
        let next = gen_dir(&out, 1);
        let next_genomes: Vec<Genome> = read_json(&next.join("genomes.json")).unwrap();
        assert_variant_artifacts(&next, &next_genomes, &text);
        assert_eq!(next_genomes.len(), 3);
        assert_eq!(next_genomes[0].id, scores[0].genome_id);
        assert_eq!(next_genomes[1].id, scores[1].genome_id);
        assert_eq!(next_genomes[2].generation, 1);
        assert!(next_genomes[2].parents.contains(&scores[0].genome_id));
        assert!(next_genomes[2].parents.contains(&scores[1].genome_id));
        assert_eq!(fs::read_dir(next.join("blind")).unwrap().count(), 6);
        assert!(breed(&out, 0, 2, 0.20, None, None).is_err());
    }
}
