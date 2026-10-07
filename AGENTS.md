# SSX 3 → Bevy: agent instructions

The plan is [PLAN.md](PLAN.md); read the section you need, not the whole file. Scope and rules for unattended runs are in PLAN.md §8.

**The rule:** if the resulting behaviour differs from the original game, it doesn't belong in the port. The executable is the specification: read the game's code rather than guessing or tuning (PLAN.md §4). Any stand-in that remains goes in `docs/deviations.md` with what removes it, and comes out of it with the change that does.

## Working with the data

- Set `SSX3_ISO` to the retail image (`PS2_ISO_Release/extracted/SSX 3.iso`) to run the tests that read the disc; without it they skip.
- `extracted/` holds a full dump made by `cargo run --release -p ssx3-extract -- extract "$SSX3_ISO" extracted`. Rebuild it rather than editing it.
- `cargo run --release -p ssx3-extract -- audio extracted` converts the extracted audio to WAV and the movies to `.mpg`. It needs vgmstream (`--vgmstream`, `$VGMSTREAM_CLI` or PATH; here `D:/_Other/Vgmstream/vgmstream-cli.exe`) and ffmpeg (on PATH).
- The mountain viewer: `cargo run -p ssx3-game -- --follow 8 --rider arielle --clip 3`, or `-- --ride 8` to race a course against five AI riders (`--auto` lets the autopilot ride for you; `--trace <trace.csv>` replays a trace of the game instead, its riders beside the port's, with a timeline of where they part, `docs/traces.md`) (flags and keys in `crates/ssx3-game/src/main.rs`; a Switch Pro Controller on USB is read directly through HID, `procon.rs`, since Bevy's backend garbles it). `--screenshot <png>` renders one frame and exits, so an agent can look at the result. `-- --anim <rider> [--clip N]` opens the animation viewer (no mountain, starts in about 2 s): browse clips, or drive the riding states with keys (`crates/ssx3-game/src/anim_viewer.rs`). World survey tools: `ssx3-extract world-stats | world-blocks | world-patches | world-paths | world-textures | world-lightmap-fit | world-models | world-near-race | world-alpha | world-collision | world-splines | world-near | world-helpers | world-model | world-materials | world-material-flags`; for riders, `rider-stances <extracted> <rider>` and `rider-parts <extracted> <rider>` (part files, accessory bones, which parts the clips drive).
- `ssx3-probe` reads the original's memory from a running PCSX2 over PINE (enabled) and plays scripted key presses through the `SSX3-Keyboard` input profile; method, addresses and pitfalls in `docs/tuning/board.md` §2–3. It takes over PCSX2's window while a script runs, so say so before running one. `ssx3-probe trace <out.csv> <seconds>` records a row per tick of the player's pad, rider and random state (reading only), and `ride-trace` replays it through the port and names the first tick they part (`docs/traces.md`).
- PCSX2 (installed) runs the retail disc for comparison; `tools/pcsx2/` holds our cheat file for the PAL 1.0 executable (CRC `CE942B2A`), installed as a copy in `Documents/PCSX2/cheats/`.
- Inspect files with `ssx3-extract list | peek | big` before writing a hex dump script of your own.
- The VU1 microcode (what Ghidra can't follow): `ssx3-extract vu-programs extracted/SLES_516.97` lists the programs, `vu-dis extracted/SLES_516.97 <address>` disassembles one (`docs/formats/vu.md`); write the listing to a file and read the routine you need.
- **The code map** (run from the repo root): `ssx3-extract code-map extracted/SLES_516.97 extracted/code-map.csv` lists every function with its area, status and callers (summary in `extracted/code-map.md`; regenerate it after cataloguing). `code-calls <exe> <addr>` (callers and callees), `code-refs <exe> <addr>` (everything referring to an address, gp-relative accesses included, which Ghidra misses), `code-strings <exe> <from> <to>`, `elf-words <exe> <addr> [n]`. Use these before Ghidra list calls; they cost far fewer tokens.
- Format status and community sources: `docs/formats/_known.md`. One spec per format sits next to it.
- **The game's code:** `docs/code/` catalogues every function read in Ghidra (address, our name, what it does), by subsystem. Check it before decompiling anything, and add to it as you read; what counts as read is in PLAN.md §4, the rules for transcribing in §5.
- Riding (collision queries, board physics, autopilot) is in `crates/ssx3-ride`, plain Rust; the board's constants are in `board::Tuning`, documented in `docs/tuning/board.md`. `cargo run --release -p ssx3-ride --bin ride-sim -- extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb 8` autopilots a course in well under a second and reports where it got stuck (`--race` runs six riders); `ssx3-game --ride 8 --auto` shows it. `crates/ssx3-ride/tests/traces.rs` keeps the reference traces' score (partings by kind, `docs/traces.md`): any change fails it; accept one that follows the game's code with `TRACE_SCORES=accept` and say why in the commit, even when a count rises.
- A plain `cargo build`/`cargo test` skips the Bevy crate. If `cargo build -p ssx3-game` fails with "paging file is too small" (os error 1455), the machine ran out of memory: rebuild with `-j 2`.

## Be mindful of token usage

Every agent on this project, including subagents, keeps token use down. The data here is huge (a 3.3 GB ISO, a 3.9 MB executable), and one careless call can fill the context.

- **Ghidra:** always pass `limit`/`offset` on list calls and start small (`limit` 50 or less). Search by name or follow xrefs to the one function you need; never list or decompile in bulk. Decompile one function at a time (PLAN.md §5: transcribe in our own words, with the source address).
- **Binary data:** never dump whole files. Read headers and the byte ranges you are investigating (a few hundred bytes), and print summaries (counts, offsets, value ranges) instead of raw data.
- **Program output:** cap it. Pipe long listings through `head`/`Select-Object -First`, write big results to a file and read only the part you need, and keep test and cargo output to failures.
- **Files:** read by line range when you know where to look; search before reading.
- **Subagents:** only when a task is clearly separable. Each one starts cold and re-reads context, so give it a precise brief and ask for a short result.
- **Reports:** findings go into `docs/`, and chat replies stay short.
