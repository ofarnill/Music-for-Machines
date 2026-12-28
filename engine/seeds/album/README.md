# Music for Machines

Five starting points for a blind listening panel. Each track uses a different
kind of repetition: the listener can learn the rule, but can't count on the
next bar staying the same.

| Seed | Pulse and tuning | Listen for |
| --- | --- | --- |
| `01_recursive_wake` | 94 BPM, 7/8, D Dorian | A soft Nørgård melody repeats inside itself while a Thue–Morse mask opens and closes the pad. |
| `02_coprime_pressure` | 172 BPM, 4/4, B♭ minor, detuned 12-TET | Prime-length 606 rim/tom lanes slip against a fast broken backbeat and bright prime-ratio sine stabs. |
| `03_fibonacci_reservoir` | 76 BPM, 6/8, A minor, just intonation | Fibonacci entrances and partials rise over a loping sub; chord-tuned reverb pulls the notes into the next bar. |
| `04_read_the_air` | 108 BPM, 5/4, F♯ minor, tape-flat 12-TET | A sparse dub transmission hides `READ ME` in bars 3–7 and a bitmap in bars 16–21; use a spectrogram to see them. |
| `05_golden_disagreement` | 138 BPM, 9/8, E Phrygian, inline ratio tuning | Golden-ratio octave jumps and gaps break up a conversation between a sine lead and an acid counterline. |

Each directory contains both inputs and needs no samples or external tuning
files. From the engine root, replace the seed name to start a separate run:

```sh
seed=01_recursive_wake
cargo run --release -- evolve init \
  --song "seeds/album/$seed/song.toml" \
  --genome "seeds/album/$seed/genome.json" \
  --out "renders/evolve/$seed" --seed 3611
```

For a quick smoke test, append `--pop 2 --preview-cycles 8 --max-pairs 1` and
use a fresh output directory. Full-length comparisons are better for judging
the form. Send the audio files from `gen_000/pairs.json` to listeners without
the answer key; use `evolve record --help` and `evolve breed --help` to import
their verdicts and render the next generation. No listener API key is needed
by the engine; ratings are supplied by the panel.

Keep the selected variant's 24-bit WAV master, `.song.toml`, and
`.genome.json` together from the generation's `renders/` directory. With
the default settings, use `<variant>.master.wav` for release or MP3 encoding;
`<variant>.wav` and the anonymous A/B files are 16-bit listening copies.
