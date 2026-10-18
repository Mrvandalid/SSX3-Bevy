# SSX 3 port

SSX 3 (EA, 2003) reimplemented in Rust and [Bevy](https://bevyengine.org), transcribed from the PS2 game's own code. It plays from your own disc image; this repository holds code and notes only, never the game's data.

## Play it

Download the zip for your platform, unzip, run, and point it at your SSX 3 PS2 PAL disc image. Everything a player needs (what to have, where things are kept, troubleshooting) is in **[INSTALL.md](INSTALL.md)**.

## Developers

- [AGENTS.md](AGENTS.md): working on the port (the rule, the data, the tools, the checks).
- [PLAN.md](PLAN.md): the plan, the method and the rules.
- [docs/](docs/): the game's code catalogued (`docs/code/`), the file formats (`docs/formats/`), the settings file, mods, online play, traces, deviations, and the [install plan](docs/install-plan.md).

Build and run from source (Rust 1.96 or later):

```text
cargo build --release -p ssx3-game
cargo run --release -p ssx3-game -- --iso "path/to/SSX 3.iso" --frontend
```

The players' build: `python tools/package.py` (the `dist` profile, the third-party notices, the zip in `dist/`; [docs/install-plan.md](docs/install-plan.md), step 5).
