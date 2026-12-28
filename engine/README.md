# IDM Factory

An offline Rust instrument and arranger for Strudel mini-notation. The engine synthesizes every sound and renders directly to stereo PCM; it does not use a browser, JavaScript runtime, samples, or plug-ins. **Midnight 606** is a complete three-minute demo with metallic drum programming, soft chords and chimes, legato sub bass, and tape-warped pads.

```sh
cargo run --release -- demo -o renders/midnight_606.wav --export-strudel renders/midnight_606.strudel.js
cargo run -- check songs/midnight_606.toml
cargo run --release -- render songs/midnight_606.toml -o renders/song.wav
cargo test
```

`render` and `demo` write a 24-bit PCM WAV master and a neighboring `<name>.song.toml` with the score used to render it. External Scala tunings are stored as inline ratios so the saved score still works without the scale file. Passing `--bit-depth 16` keeps the requested 16-bit listening WAV and also writes `<name>.master.wav` in 24-bit. To make an MP3 listening copy from the default master: `ffmpeg -i renders/midnight_606.wav -c:a libmp3lame -b:a 320k renders/midnight_606.mp3`. Paste the exported JS into [strudel.cc](https://strudel.cc) for a sketch of the score, not the Rust audio.

## Audio-reactive reels

Install FFmpeg with the `libx264` and AAC encoders. The visualizer renders entirely on the CPU; it defaults to 1080×1920, 30 fps, and CRF 18.

```sh
cargo run --release -- visualize --input renders/song.wav --output reels/song.mp4 \
  --title "Midnight 606" --track-num 1 --start auto --duration 15
cargo run --release -- visualize-batch --input-dir renders --out-dir reels --duration 15
cargo run --release -- visualize-batch --manifest album_oxide_telemetry.json --out-dir reels --duration 15
```

Omit `--duration` to render the full track, or pass a numeric `--start` for an exact trim point. With a clip length and `--start auto` (the default), the engine chooses an energetic window. Presets are `lissajous_oxide`, `topology_drift`, `instanced_monolith`, and `ferrofluid_field`; `auto` cycles them by track number or uses a stable title hash if no number is available.

The same preset takes on a different palette, geometry, and motion with each album track number and title. For sharing, the encoder caps video at `--max-bitrate 4800k` by default. Use `--render-scale 0.75` to draw at 810×1440 and upscale with Lanczos to the unchanged 1080×1920 MP4.

Batch manifests have a `tracks` array or a `renders` object keyed by track number, with track titles and MP3 paths or attachment URLs (such as `mp3` or `attachments.mp3`). Relative paths resolve from the manifest's directory; pair `--manifest` with `--input-dir` to prefer local audio over a matching attachment URL. Entries without audio are skipped, and output filenames keep their track number.

## Writing a song

Copy `songs/midnight_606.toml` or start with:

```toml
[meta]
title = "First score"
bpm = 120
seed = 42

[tracks.drums]
instrument = "tr606"
pattern = "bd [~ ch] sd [ch*2,oh?0.3]"

[tracks.keys]
instrument = "soft_sine"
pattern = "<[c3,eb3,g3] [ab2,c3,eb3]>"

[[arrangement.sections]]
name = "Groove"
cycles = 8
tracks = ["drums", "keys"]
patterns = { keys = "<[c3,eb3,g3] [f3,ab3,c4]>" }
fill = { cycles = 1, patterns = { drums = "bd ~ [sd*3] [lt ht]" } }
automation = { keys = { cutoff_hz = 1600, gain_db = -14, reverb_send = 0.3 } }
```

- **`[meta]`**: Set BPM, optional deterministic seed, sample rate (24000/44100/48000; default 48000) and render tail (default 4 seconds). Cycles default to four quarter-note beats.
- **`[tracks.*]`**: Choose `tr606`, `soft_sine`, `sub_bass`, or `ambient_pad`. Optional `tone` settings are `attack_ms`, `decay_ms`, `sustain`, `release_ms`, `cutoff_hz`, `drift`, `glide_ms`, and `spread`. Drum tokens are `bd sd lt ht ch oh cy cp rim` (`hh` aliases `ch`). Pitched tracks use scientific pitch notation (`c3`, `eb3`, `f#4`) or MIDI numbers (0–127).
- **Voice controls**: A soft sine can add `tone.pm_attack_index`, `pm_ratio`, and `pm_attack_ms` for a glassy transient. Drum tracks accept `drums = { snare_noise_ms = 60, closed_hat_pan = -0.15, open_hat_pan = 0.15 }`. Snare noise is softer on exposed hits; kick tails tighten if a sub note is playing or about to enter.
- **`[groove]` and `[tracks.*]`**: Each accepts a `transforms` array. Use `{ type = "slow", factor = 2 }`, `{ type = "fast", factor = 2 }`, `{ type = "swing", amount = 0.25 }`, `{ type = "humanize", timing_ms = 7, velocity = 0.15 }`, `{ type = "micro_shift", ms = -4 }`, `{ type = "degrade_by", amount = 0.2 }`, or `{ type = "every", cycles = 4, transform = { type = "fast", factor = 2 } }`. Global transforms precede track transforms; rate changes are composed before the timing and probability transforms. `every` counts from cycle zero; timing shifts don't move onsets outside their section.
- **`[[arrangement.sections]]`**: List active tracks, optional pattern overrides, and fills for the final cycles of a section. Alternations use the song-wide cycle index. Automation ramps to the specified cutoff, gain in dB, or reverb send across the section; each endpoint carries into the next section. Use an empty track list for an explicit break with existing synth and effect tails.
- **Track timing and collisions**: Set `straight = true` to bypass global transforms, then add `{ type = "swing_ms", ms = 14 }` to delay only eighth-note upbeats. `snare_collision = "halve"` or `"skip"` applies to percussion onsets within 24 ms of a snare without changing their underlying pattern phase. `{rs ~ ~ rs ~ ~ ~}%16` loops seven steps at 16 steps per bar, continuously across sections (`rs` aliases `rim`).
- **`[arrangement].cues`**: Add exact one-off hits alongside the base patterns, e.g. `{ bar = 40, beat = 4, offset_ms = 105, track = "drums", token = "sd", velocity = 0.65 }`. Bars and beats count from one. Use `gate_beats` to hold a note across the next downbeat. Cues bypass groove transforms and can use tracks not otherwise active in that section.
- **`[mix.tracks.*]`**: Controls include `gain_db`, `pan`, `hpf_hz`, `eq_hz`/`eq_db`, `low_shelf_db`, `high_shelf_db`, `delay_send`, `reverb_send`, and `duck` (amount of kick-triggered sidechain ducking).
- **`[mix.delay]` / `[mix.reverb]`**: Tempo-locked filtered ping-pong delay and modulated stereo feedback reverb. Optional `[mix.room]` receives per-track `room_send` amounts; `[mix.delay_reverb]` receives the second and subsequent delay taps.
- **Bass channel controls**: `sidechain = { depth_db = 3, attack_ms = 2, hold_ms = 40, recovery_ms = 100 }` sets the kick-driven gain envelope instead of `duck`. `bass_harmonics_db = -16` blends a mono 180–700 Hz saturated signal at a relative RMS target.
- **`[master]`**: The final bus narrows the low stereo band around 120 Hz, glues and saturates the mix, normalizes toward `target_lufs` (default −14), and protects `ceiling_dbtp` (default −1.5) with a lookahead limiter. Loudness may come in below the target when peak protection takes priority.

Mini-notation supports sequences, rests (`~`), nested subdivisions (`[bd [ch ch]]`), cycle alternation (`<c3 eb3 g3>`), stacks (`[c3,eb3,g3]`), repetition (`*n`), slowing (`/n`), weights (`@n`), Euclidean rhythms (`ch(5,8,1)`), and probabilistic drops (`?`, `?0.3`). This is a subset of Strudel, not a JavaScript interpreter. The sketch substitutes browser voices, so chance, timing, envelopes, humanization, automation, and effects won't match the Rust render exactly.

### Album engine features (F1–F9)

Save a new score as `songs/my_song.toml`. Validate with `cargo run -- check songs/my_song.toml`, then run `cargo run --release -- render songs/my_song.toml -o renders/my_song.wav --export-strudel renders/my_song.strudel.js`. To clone from a local bundle: `git clone idm-factory.bundle idm-factory`.

**F1 / F5 — Meter, polymeter and tempo.** In `[meta]`, use `beats_per_cycle = 5.0` for 5/4, `3.0` for 6/8, or `3.5` for 7/8 (range 1–16; BPM denotes quarter notes). Choose how to group eighth notes in the pattern, e.g. `"[bd ch ch] [sd ch ch]"` for 6/8. Independent lanes can use `"{bd ~ ~ ch ~}%16"`, `"{rs ~ ~ rs ~ ~ ~}%16"`, or a corresponding 11-step loop: each step occupies 1/16 cycle, and the loop phase carries across cycles and sections. In a section set `bpm_end = 60` to ramp from the inherited BPM to 60, linearly in score position. The next section starts from that value and holds it unless another endpoint is given. Onsets and gates integrate the changing tempo; cue beats are quarter notes counted from 1. Existing groove swing still uses the normalized grid, and dub delay retains the song's initial BPM.

**F2 — Global tuning.** In `[meta]`:

```toml
tuning = "just"                  # default "12tet"
tuning_root = "c4"               # optional; "c" is shorthand, default c4
master_detune_cents = -27.0      # default 0, range -1200..1200
# Choose at most one of these custom scales instead of the preset:
# tuning_ratios = ["9/8", "5/4", "4/3", "3/2", "5/3", "15/8", "2/1"]
# tuning_scl = "scales/my_scale.scl"
```

Scala paths are relative to the score; standard ratio and decimal cents entries are supported. Inline ratios may be numbers or fraction strings, ordered above unison and ending with the period (usually 2/1); an initial unison is optional. Each consecutive MIDI key steps through one scale degree; scales with other than 12 degrees change the pitch spacing between conventionally named notes. The root uses its 12-TET frequency plus detune. All pitched voices and tuned reverb use the same table.

**F3 — Tape and noise bed.** Inside a track or `[mix]`, use `tape_warble = { wow_hz = 0.35, wow_cents = 9.0, flutter_hz = 6.0, flutter_cents = 3.0, drift_cents = 4.0 }`. These are the defaults; rate ranges are 0.15–0.7 Hz and 3–12 Hz, and depth ranges are 0–60 cents for wow and 0–30 for flutter and drift. The variable delay adds latency. In `[mix]` use `noise_bed = { level_db = -42.0, highpass_hz = 850.0, lowpass_hz = 7500.0, crackle = 0.2, duck = 0.3 }` (defaults). Levels from −46 to −36 dB work well; `crackle = 0` disables pops, and `duck = 0` disables mix/kick ducking. Level is set before filtering, ducking and mastering.

**F4 — Tuned reverb.** Inside `[mix]`:

```toml
tuned_reverb = { combs = 6, allpasses = 3, crossfade_ms = 100, feedback = 0.85, damping_hz = 7200, return_gain = 0.45 }
tuned_chord_track = "keys" # optional pitched track; active note gates drive the chord
```

These effect settings are defaults; choose 4–8 combs, 2–4 allpasses and 50–200 ms of crossfade. Feedback is 0–0.97, damping 100–16000 Hz, and return gain 0–3. A section's `tuned_chord = ["c3", "g3", "eb4"]` overrides track following for that section (1–8 note names or quoted MIDI keys). When the source rests, the reverb keeps its last tuning. Set `tuned_send = 0.6` (0–1) in any track. Add `wet_only = true` to hear that track only through the tuned return; it needs a nonzero tuned send.

**F6 — Acid mono.** In a track use `instrument = "acid_mono"`, `pattern = "c2^a ~ g2^s bb2^a^s"`, and e.g. `tone = { cutoff_hz = 420, acid_square = 0.3, acid_resonance = 0.62, acid_env = 2.0, decay_ms = 150, glide_ms = 55 }`. The three acid fields control saw-to-square balance (0–1), resonance (0–1) and filter-envelope depth (0–6). `^a` adds accent; `^s` slides from the currently sounding voice in `glide_ms`. Write a single note per step for this monophonic synth; coincident notes leave only the last voice. Cues can use `accent = true` and `slide = true`.

**F7 — Ratchets and bouncing hits.** `pattern = "ch^3 ~ sd^b6 ~"` gives three evenly spaced hits and six shrinking-interval hits. Both fit inside the source step and support 2–8 hits. In a track, `retrigger = { bounce_ratio = 0.84, end_velocity = 0.45, end_pitch_cents = -350 }` sets the interval multiplier (0.75–0.92), final velocity multiplier (0–2), and end pitch shift (±2400 cents; default 0). Velocity and pitch interpolate by hit index. `linear_choke = true` fades the previous drum hit on the same lane over 7 ms.

**F8 — Lo-fi and clicks.** Inside a track or `[mix]` use `lofi = { bit_depth = 12, sample_rate_hz = 26000, lowpass_hz = 9000 }` (defaults). The sample-and-hold rate is capped at the output rate; use 44.1/48 kHz output for a 26 kHz reduction. The low-pass runs after quantization and rate reduction. `instrument = "micro_click"` with `pattern = "click [~ tick] zap pop"` creates sub-millisecond, seeded micro-panned percussion. The same four tokens also work on `tr606`.

**F9 — Reverse hits and swells.** Add `^r` to a hit, e.g. `pattern = "sd^r ~ sd ~"`. Or set `reverse = true` on a track, section (overrides tracks), or cue (overrides section/track). The step mark always forces reverse. The reversed voice starts at the programmed onset and swells toward its end; place the onset ahead of a beat to swell into it. Reverse synths buffer up to two seconds of gate and two seconds of release.

Standard mini-notation stays pasteable in Strudel. Rust-only `^` marks are stripped on export; click tokens and acid have browser sketch substitutes, and the sketch uses the initial tempo rather than Rust's tempo ramps, tuning, or FX.

### Math composition

A track may use `generate` instead of `pattern`. It expands to ordinary mini-notation at load time, so Strudel export stays pasteable.

```toml
# In a track, one of:
generate = { type = "infinity_series", scale = ["d4", "f4", "a4"], steps = 16, pulses = 11, cycles = 16, surprise = { action = "octave", count = 3 } }
generate = { type = "sequence", sequence = "thue_morse", tokens = ["ch", "~"], steps = 16, cycles = 16 }
generate = { type = "prime_polyrhythm", steps_per_cycle = 16, lanes = [{ token = "bd", period = 7 }, { token = "rs", period = 5 }] }
```

`infinity_series` walks Per Nørgård's series through `scale`; `pulses` spreads that many notes evenly over `steps`, and `start` skips ahead. `sequence` picks one of two tokens from `thue_morse`, `fibonacci`, `rudin_shapiro` or `primes`. `prime_polyrhythm` takes up to eight lanes with distinct prime periods of at most 61 steps. `surprise` changes `count` sounding steps, placed by golden-ratio spacing: `rest`, `octave` or `ratchet`.

`form = { sequence = "fibonacci", block = 2 }` mutes a track's cycles according to a sequence; `offset` and `invert` shift or swap it.

Soft-sine and pad tones accept `series = "harmonic"`, `"primes"`, `"fibonacci"` or `"golden"`, with `partials` (1–8) and `tilt` (0.5–4, the amplitude rolloff). Modulation shapes also include `fractal` (layered drift) and `infinity_series`.

`[mix]` can paint up to 16 pictures into the spectrogram. Give `text`, or `image` as rows where `#` is lit; `bar` counts from 1.

```toml
spectrogram = [{ text = "HELLO", bar = 5, bars = 8, low_hz = 6000, high_hz = 11000, level_db = -30 }]
```

The Strudel sketch does not reproduce the partial series or spectrogram art. `songs/math/` has five examples.

### Blind-panel evolution

`evolve init` renders generation zero and writes its anonymous A/B files and a
separate answer key. Pass `--genome genome.json` to start from custom controls
instead of the defaults; omitted fields use the defaults. Variant zero uses
those controls, and the rest of the population mutates from it. See
[`seeds/album/`](seeds/album/) for five starting points and a run command.

Each generation's `renders/` keeps the 24-bit WAV master, the exact applied
`<variant>.song.toml` (including any preview shortening), and
`<variant>.genome.json` next to the listening WAV. With the default 16-bit
listening files, the master is `<variant>.master.wav`; with `--bit-depth 24`,
the listening WAV is also the master. Share only the anonymous files from
`blind/` and `pairs.json` with listeners.

The math genes change sequence start (`math_start_offset`), infinity-series
density (`math_pulse_scale`), prime-lane speed without changing the prime
periods (`math_prime_grid_scale`), golden surprise count
(`math_surprise_scale`), form block length (`math_form_block_scale`), additive
partial count and rolloff (`math_partial_offset`, `math_tilt_scale`), and
spectrogram level (`math_glyph_gain_db`). The existing modulation depth and
rate controls apply to fractal and infinity-series track curves too. The genes
do not add features a score does not use. A short preview drops glyphs that
start after its end and shortens any glyph that runs past it.

### Continuous motion

Add multiple curves to a track. Their offsets add to its current automation value and are clamped to each control's range. Curves run on the song clock without resetting at sections or note onsets. Shapes are `sine`, `triangle`, seeded smooth `drift`, and a unipolar `swell` (zero at the start and peak halfway). `bars` gives the period (or knot spacing for drift); optional `phase` shifts it by a fraction of that period.

```toml
# In [tracks.keys]:
modulation = [
    { target = "cutoff_hz", curve = { shape = "sine", bars = 4, depth = 550 } },
    { target = "delay_send", curve = { shape = "swell", bars = 4, phase = 0.60, depth = 0.25 } },
]
```

Use the same names for absolute section automation endpoints; parameters not named carry forward. In addition to `cutoff_hz`, `gain_db`, and `reverb_send`, targets include `delay_send`, `room_send`, synth `warmth`, soft-sine `pm_index`, pad/soft-sine `detune` (fraction of frequency), and `drum_decay` / `drum_tone` (sampled per hit for hats and snares). `filter_hz` and `resonance` require a channel `filter = { mode = "lowpass", cutoff_hz = 6000, resonance = 0.9 }`; use `bandpass` for a moving band.

Set `comb = { delay_ms = 4, feedback = 0.43, feedforward = 0.7, damping_hz = 4700, stereo_spread = 0.12, wet = 0.15 }` in a mix track, then move `comb_delay_ms` and `comb_wet`. In `[mix]`, `delay_feedback_lfo` and `delay_wow_lfo` take curve tables and move the shared dub return. An exact arrangement cue can set `delay_throw = 0.8` for a short, decaying send accent on its track.

### Randomized hits and vocoder

`sample_and_hold` chooses one seeded value per step of `bars` duration; `drift` glides between seeded points. Both follow the song clock. `pitch_semitones` changes drum oscillator tuning at each hit and follows the curve continuously on synths. `drum_decay` scales each percussion hit's decay and `velocity` multiplies the scheduled hit velocity by `1 + value`, preserving the pattern's accents. For continuous level swells, use `gain_db`.

```toml
# In [mix.tracks.hats], after the optional filter and comb:
vocoder = { bands = 14, low_hz = 400, high_hz = 14000, carrier = "white", attack_ms = 0.7, release_ms = 90, wet = 0.35, depth = 1.0, enhance = 0.25 }
```

The vocoder shapes internal seeded `white` or `pink` noise using separate left and right envelopes. `depth` controls the synthesized carrier level, and `enhance` boosts the upper bands. Modulate `vocoder_release_ms` (5–400 ms) or `vocoder_wet` (0–1) in the track's curves or section automation; release changes also affect tails that are already ringing.

### Analog track and master color

Set `analog` under `[mix.tracks.<name>]` (before sends) or `[master]` (before glue, loudness matching, and limiting). Omit it for the existing signal path; on the master it replaces the legacy `tape` shaper.

```toml
analog = { drive_db = 12, bias = 0.24, saturation_mix = 0.7, head_hz = 92, head_db = 0.6, body_db = 1.6, cutoff_hz = 12700, soften = 0.25, hiss_db = -59, tolerance = 0.22 }
```

`drive_db`, `bias`, and `saturation_mix` set the antialiased saturator's drive, asymmetry, and blend. `head_hz`/`head_db` shape the tape head bump; `body_db` weights the 275 Hz region. `soften` rounds loud highs before the low-pass at `cutoff_hz`; `trim_db` compensates for level changes. Optional `hiss_db` adds seeded, band-shaped noise that recedes on quiet passages. `tolerance` adds slight left/right gain, cutoff, and timing differences, and `wow` adds slow tape-speed drift and faster flutter (both controls range from 0 to 1 and default to off). Leave tolerance and wow off for a steady mono sub.

Use `blend` (0–1) to retain an unprocessed path alongside the full insert. For band-limited parallel saturation, add `analog_parallel = { highpass_hz = 750, lowpass_hz = 3450, gain_db = 10, warmth = { drive_db = 26, bias = 0.4 } }` to a track. The original channel remains in the mix, and the band limits apply to the saturated branch. For a shared stereo return, give `[mix.analog_return]` a `delay` table (same controls as `[mix.delay]`) and a `color` table (same controls as `analog_parallel`), then set `analog_send` (0–1) on the tracks you want to feed it.

### Phrasing and bus dynamics

Note voices take `attack_ms`, `decay_ms`, and `release_ms` from track curves and section automation at onset, so each new note can have a different envelope without reshaping older tails. Set `velocity_color` (0–1) in a soft-sine tone to make harder strikes brighter and richer. For isolated echoes, place only the selected notes on a matching voice with a higher delay send, leaving the main voice dry.

Use `sidechain` on a track or `return_sidechain` under `[mix]` to duck it on kick onsets (`depth_db`, `attack_ms`, `hold_ms`, `recovery_ms`). The latter ducks the wet returns, not the dry mix or the feedback loops. Optional `drum_compressor` and `synth_compressor` settings under `[mix]` use `threshold_db`, `ratio`, `attack_ms`, and `release_ms` for stereo-linked compression on the dry 606 and melodic buses; the sub stays separate.
