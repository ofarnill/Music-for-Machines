# Music for Machines

| # | Track | Strudel |
| --- | --- | --- |
| 01 | [Recursive Wake](01-recursive-wake/README.md) | [Original](01-recursive-wake/recursive_wake_full.strudel.js) |
| 02 | [Coprime Pressure](02-coprime-pressure/README.md) | [Sketch](02-coprime-pressure/Coprime-Pressure.strudel.js) |
| 03 | [Fibonacci Reservoir](03-fibonacci-reservoir/README.md) | [Evolved v2](03-fibonacci-reservoir/Fibonacci_Reservoir_Evolved_v2.strudel.js) |
| 04 | [Read the Air](04-read-the-air/README.md) | [Sketch](04-read-the-air/read_the_air_full.strudel.js) |
| 05 | [Golden Disagreement](05-golden-disagreement/README.md) | [Sketch](05-golden-disagreement/golden_disagreement_full.strudel.js) |

- Strudel: pattern sketches.
- Full synths, mix, and master: Rust engine in [engine/](engine/) (MIT).
- Render a track: `cd engine && cargo run --release -- render seeds/album/01_recursive_wake/song.toml -o renders/01_recursive_wake.wav` (other seeds in [engine/seeds/album](engine/seeds/album/)).

## Playback

1. Copy the full contents of a Strudel file.
2. Replace the editor contents at [strudel.cc](https://strudel.cc/) and select **Play**.
