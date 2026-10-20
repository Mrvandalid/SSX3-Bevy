# SSX 3 (PS2) → Bevy: project plan

## Contents
1. Goal and method
2. Is reading all of the code reasonable?
3. What we have
4. How a subsystem gets done
5. Reading the code: Ghidra and the rules
6. Phases
7. Risks
8. Running it autonomously
9. Repository layout

## 1. Goal and method

Goal: SSX 3 as a native Bevy (Rust) game that behaves as the original does.

**The rule: if the resulting behaviour differs from the original game, it doesn't belong in the port.** Where the port still has to differ for now, the difference is listed in [docs/deviations.md](docs/deviations.md), with what removes it.

**Method (changed 2026-10-06): the executable is the specification.** Every function in `SLES_516.97` is accounted for. The game's own code is decompiled, read and documented in `docs/code/`, then rewritten in Rust; libraries are identified and labelled. Measurement against the game running in PCSX2 checks what was read; it no longer stands in for reading. Formats still come from the data first, and from their loaders where the data runs out.

How we got here: the project began as a port without decompilation (formats from the data, feel tuned in PCSX2). Transcribing game logic was allowed from 2026-10-04, and the first cut of the riding game was built that way ([docs/progress.md](docs/progress.md)). That first cut showed the limits of working from the outside. The port's single body sphere scored better on course statistics than the game's sphere tree, and the tree's two colliding spheres only showed up in its callers' code. Stand-ins and safety nets also reset a player who rode through an out-of-bounds window the game lets you ride through.

Of the three ways to get a PS2 game running elsewhere, this is still the third:

| Path | What it is | Verdict |
|---|---|---|
| A. Emulator inside Bevy | A PS2 emulator core drawing into a Bevy window | Runs the real game, but it's emulation, not a port |
| B. Static recompilation | MIPS R5900 code translated mechanically | Still needs a GS, VU, DMA and IOP runtime: most of an emulator |
| **C. Reimplementation from the read code** | The original data reused; the logic rewritten from the executable; Bevy as the platform (drawing, input, audio output, files) | **The port** |

## 2. Is reading all of the code reasonable?

Yes, for the game's own code, with three qualifications.

**The size.** The EE's code runs from `0x100000` to `0x42E190` (3.2 MB; VU microcode and data follow). `ssx3-extract code-map` finds 13,138 functions in it: 8,174 called directly or named, the rest reached through tables (vtables, the Luno natives, callbacks). 2,009 of them are libraries (EA's platform code and Sony's, from `0x3C0000`). By 2026-10-06, 801 are read or skimmed and 204 more mentioned in `docs/code/`. Most of those are the rider (`0x100000`–`0x13FFFF`), the scripts, animation, the camera, audio and collision. The front end and the in-game screens (`0x180000`–`0x220000`, about 2,250 functions) are untouched. At the pace so far, the rest is months of work. **By 2026-10-12 every function is accounted for:** 11,079 read, 18 partly read (each with what's missing), 1,774 identified as library code, 158 ported, none skimmed or unread (`extracted/code-map.md`); the last 6,000 were read in parallel rounds into one doc per area (`docs/code/*-2.md`, linked from `docs/code/README.md`), each ending with what the port does differently.

**What gets read in full:** everything that decides what the player sees, hears or does. That covers the rider and its physics, the AI, tricks and scoring, the race and events, the world scripts and their natives, and the camera. It also covers what is drawn and how it's lit, effects, which sounds play when, the HUD, the front end, progression and the shop, and what a save holds.

**What gets identified, not read line by line:** Sony's libraries (kernel, DMA, VIF/GS setup, pad, memory card, the IOP's RPC, IPU/MPEG) and the C and C++ runtime. The same goes for EA's generic code where Rust or Bevy gives the same result (allocators, the file system, decompression already done from the data). Each gets a one-line label in the coverage map (§4). The exception is anything whose result the player can see. The random number generator (`rand`, `0x317538`) must be exact, and so must number formatting on the HUD and any sort whose order shows.

**Reading isn't proof.** Code read wrong looks just like code read right until it is compared with the game. Each subsystem therefore ends with a comparison against the running game (§4), and the first divergence points at what was missed.

So the strategy has four parts: classify every function, read all the game code top down from the main loop, measure coverage, and check the port against the game.

## 3. What we have (2026-10-06)

**The disc.** The target is the retail European PAL release, `PS2_ISO_PAL_V1.00/extracted/SSX 3.iso` (3.3 GB): boot file `SLES_516.97` (3.9 MB, entry `0x00100008`), copied to `ghidra/` for Ghidra. Community RAM addresses refer to the US `SLUS_207.72` and don't line up with it. Time is measured in seconds or in the game's logic ticks, never in display frames (PAL shows 50 a second). The logic ticks at exactly 60 Hz on PAL too: a hardware timer drives it, not the display (`docs/code/main.md`). The *Review Only Alpha 2* (`PS2_ISO_Alpha/`, 8 Sep 2003) is kept for comparison.

**Assets under `DATA/`** (full listing in `docs/formats/retail-listing.txt`, status per format in `docs/formats/_known.md`):

| Folder | Formats | Size | Contents |
|---|---|---|---|
| `WORLDS` | one `BAM.BIG` (`.ssb`, `.psm`, `.phm`, `.sdb`), `IRR.DAT` | 108 MB | the whole mountain as one world |
| `CHAR` | `.BIG` (`.ssh`, `.mpf`, `.afl`), `BOLTPS2.DAT` | 208 MB | rider textures, models, animation, outfits |
| `AUDIO` | `.BIG` (`SCHl` streams, `BNKl` banks, `.mpf`/`.mus` music), `.BNK` | 2.0 GB | music, speech in four languages, SFX |
| `MOVIES` | `.MPC` | 554 MB | EA-wrapped MPEG-2 video |
| `SCRIPTS`, `MISSIONS`, `CONFIG` | `.BIG`, `.INF`, `.MAP`, `.ADB` | 17 MB | scripts, plain-text config |
| `UI`, `FONTS`, `TEXTURES` | `.LUI`, `.SSH`, `.SFN`, `.BIG` | 10 MB | menus, shape textures, fonts |
| `LOCALE` | `.LOC` | 1.6 MB | strings, 5 groups × 4 languages |
| `MODULES`, `BE` | `.IRX`, `.IMG`, `.DBL` | 1.2 MB | IOP modules and system data; not needed |

**Tools.**
- Ghidra 12.1.4 with `SLES_516.97` and the MCP (§5).
- PCSX2 with PINE, read by `ssx3-probe`.
- vgmstream and ffmpeg (WAVs and `.mpg`s for listening and the decoders' checks; the game decodes the disc itself).
- Rust with Bevy 0.19, and Python 3.14.

**The port so far.** The first cut of the old Phases 0–4 is done ([docs/progress.md](docs/progress.md)):
- every format parsed;
- the whole mountain drawn, with its world scripts running;
- skinned, animated riders in their outfits;
- a race against five AI riders, with tricks, rails, stalls, crashes and rider contact.

Most of the riding logic is already transcribed from the code.

## 4. How a subsystem gets done

1. **Map.** Find the subsystem's entry points in the frame update (callers, vtables, natives) and list its functions in the coverage map.
2. **Read.** Read every function until it counts as read (below). Go top down from where the frame calls it, so each function is read knowing what its caller set up.
3. **Document.** `docs/code/<subsystem>.md` gives, per function: its address, our name, its status and what it does, in our own words. Structs and fields go in as they're found (`Rider+0x…`). Formats go in `docs/formats/`, and constants in `docs/tuning/`, marked as read from the code. Rename the function in Ghidra.
4. **Port.** The logic goes in plain-Rust crates (no Bevy), shaped like the game's code where that helps checking: one Rust function per game function where sensible, with its address in the doc comment. Bevy draws, reads input, plays audio and loads files.
5. **Audit.** Check the port against its doc entries clause by clause: every branch, condition, constant, timing and side effect the doc names is in the port, or in `docs/deviations.md`. Most of what the AI's first trace comparisons found (2026-10) was already written down correctly and simply not ported; an audit finds that without a recording.
6. **Verify.** Compare the port with the game (below). When they differ, fix the reading, not the numbers.
7. **Retire deviations.** Delete each stand-in the reading replaced, and its entry in `docs/deviations.md`.

**A function counts as read when:**
- it is decompiled, and every branch, loop and early return is understood, not just the common path;
- its constants are resolved: float literals, tables, gp-relative words (Ghidra misses those; scan the ELF), and data it reads from the disc;
- its indirect calls are followed (vtables, function tables, natives);
- its callers are read for the state they set around the call (the caller setting the sphere tree's mask to 3 is what turned ten collision spheres into two);
- where the decompile can mislead, the disassembly is checked (§5, *Decompiler pitfalls*);
- every value it reads that is set at run time (a heat, a rider's size, a difficulty, a mode byte) is traced to its writer, or read from PCSX2's memory, before the port assumes one;
- it is written up in `docs/code/` and named in Ghidra.

A function looked at but not finished is marked partly read, with what's missing.

**Random numbers.** The game's AI choices hang on the order of its draws, so every caller of `rand` (`0x317538`; `ssx3-extract code-calls` lists them, 36 in all) that runs in a race is read, not skimmed, and ported to draw at the same point of the tick and in the same order. A caller left skimmed (the glances, `0x115D48`) or replaced by a stand-in (the landing clip's pick) throws every later draw off.

**The coverage map** is a generated list of every function: address, size, callers and callees, subsystem, and status (unread, library, partly read, read, ported). It is built from the ELF (call targets, pointer tables into the code, gp-relative references) and from `docs/code/`. The full list goes to `extracted/code-map.csv` (out of git), with a summary per subsystem in `docs/code/README.md`. The headline number is how many of the functions reachable from the game's frame update are read.

**Verification: traces against the game.**
- `ssx3-probe` records the game's state each logic tick together with the inputs played: the rider's position, velocity, state, anim and meters, and more as subsystems need it. The port starts from the same state, plays the same inputs and compares tick by tick. The first tick that differs beyond tolerance names the code to look at.
- For that to work, the port must be as deterministic as the game: the same random number generator and seed, the same update order, the same logic tick.
- Pictures are checked with screenshots from the same camera in PCSX2 and in the port, side by side.
- Course-wide numbers (`ride-sim`'s resets and times) stay as smoke tests, not as evidence. A stand-in can beat the faithful code on them, as the single body sphere did.

**The deviation register** (`docs/deviations.md`) lists every place the port differs, why, and what removes it. Nothing the player can see may differ without an entry there. Tools (`ride-sim`, the autopilot) may keep aids of their own, as long as they stay out of a human player's game.

## 5. Reading the code: Ghidra and the rules

**Ghidra.** `SLES_516.97` is loaded in the project `ghidra/SSX3.gpr`. The MCP bridge is `D:\_Other\Ghidra\mcp\bridge_mcp_ghidra.py`, run with its own venv (`.venv`, `mcp<2`) and registered in Claude Code at user scope as `ghidra`. The global Python has `mcp` 2.x, which renamed the `FastMCP` API the bridge uses, so don't point the registration at the global `py`. Ghidra must be open with the program in the CodeBrowser whenever the MCP is used; the bridge only forwards to the plugin on `127.0.0.1:8080`.

**Beyond Ghidra:**
- `ssx3-extract vu-programs` and `vu-dis` cover the VU1 microcode (`docs/formats/vu.md`).
- gp is `0x4A2A70`. Ghidra misses gp-relative accesses, so find them by scanning the ELF's words (load or store with base `$gp` and the offset).
- Functions Ghidra never created (`0x32E468`, `0x229FB8`) are disassembled straight from the ELF.
- PCSX2's memory, read over PINE, confirms values at run time.

`ssx3-extract code-map`, `code-calls`, `code-refs`, `code-strings` and `elf-words` do these scans (`docs/code/README.md`, *Tools*).

**Decompiler pitfalls** (each cost a wrong reading here):
- Signedness: Ghidra writes `x % n` on an int for both `div` and `divu`, and likewise for `mult`/`multu`. Every AI percentage roll is `divu` (unsigned) though the C showed a signed one. Check the instruction.
- Branch-likely delay slots: a store in the delay slot of `beql`/`bnel` runs only when the branch is taken (`ai_make_input` clears the grab slack outside the air state that way), and the decompile can drop or misplace it.
- Arguments of indirect calls: identify each one. The path's event query takes a range from the last tick's distance along, not a point ahead.
- Float arguments: `$f12`/`$f13` loaded earlier (for a compare) and still live at a call don't show in the decompile; the junction query's second bound came that way.
- The data behind a claim: check it against the numbers (path steps are unit only in x and y, which only measuring them showed).
- Float constants: Ghidra shows six or seven digits, and the shortened decimal rounds to another float (833.333 is not the game's 833.33337; 555.556 not its 555.55554). Write the value the executable holds (`elf-words` on the gp slot), the shortest decimal that rounds to those bits. `crates/ssx3-rider/tests/literals.rs` fails on a literal a few ulps off one of the executable's.
- The order of a product or sum: the EE evaluates as written, `b × (p × 180)` is not `(b × p) × 180` in floats. Keep the game's grouping where the FPU code shows it.

**Rules for transcribing:**
- Rewrite in idiomatic Rust, in our own words, structure and names. Never paste decompiler output into the repo.
- Record the source: the function's address (`SLES_516.97`, PAL 1.0) in a doc comment or in `docs/code/`.
- Constants and tables read from the code go into `Tuning`-style structs or data, marked as read from the code.
- Decompile one function at a time, starting from a known address, a string or an xref (token rules in AGENTS.md).

**Ghidra write tools record findings only.** Renaming a function or adding a comment is fine when it records something learned, and an agent lists what it renamed in its report. Nothing else writes to `ghidra/`.

## 6. Phases

The first cut is done: environment, extraction, the mountain, riders and riding (the old Phases 0–4, logged in [docs/progress.md](docs/progress.md)). Four phases follow. Within a phase, work goes top down through the frame update, and by what the player meets first.

### Phase A: Map the executable (weeks)
- ~~Write the coverage map tool (`ssx3-extract code-map`) and the ELF scans it needs: call targets, pointer tables, gp references.~~ Done 2026-10-06: 13,138 functions, their callers and callees, joined to `docs/code/`; spot checks against Ghidra agree on starts and ends.
- ~~Label the libraries. Sony's code and the C runtime are linked in blocks, and their strings and shapes give them away. Label the engine's generic code the same way.~~ Done 2026-10-06, as areas (`docs/code/README.md`, *Areas*): 33 runs of addresses, from the riding code to Sony's libraries, by the strings they use and what's catalogued in them; bounds to 16 KB, to be sharpened as the code is read.
- Find and document the top of the program (2026-10-06, `docs/code/main.md`: start-up, the 60 Hz timer, the main loop, the modes and what moves them on, the GameModule's tick, the object manager's groups and the race's managers, the riders' tick by phase; left: group 5, the GameModule's draw, which the renderer's first pass starts from):
  - `entry` and the main loop;
  - the frame update and its order;
  - the game's mode machine (boot, front end, race, results);
  - the object system: classes, vtables, update lists, and the allocator tags already seen.
- Give every function a subsystem, or "unknown".
- **Exit:** every function labelled; coverage per subsystem in `docs/code/README.md`; the frame update documented down to each subsystem's entry point.
- **Exit met 2026-10-06**, and more than met: four rounds of agents reading in parallel (§8) gave every game function a row. Of the 13,138 functions, 3,814 are read, 7,396 skimmed (by families, mostly boilerplate, online code and debug menus) and 8 partly read; 1,890 are library code. The findings that differ from the port are in `docs/deviations.md` (33 rows), ready for Phases B and C.

### Phase B: The riding game, complete (months)
Read to the end everything the first cut ported:
- the rider's update in every state, its physics and collision, animation;
- tricks and scoring, crashes, rails and stalls, rider contact;
- the AI, the race and its events;
- the world scripts and their remaining natives;
- the camera in play, and which sounds play when.

Then port the random number generator exactly and build the trace harness (§4). The riding entries in `docs/deviations.md` go as their code is read. The AI riders' safety-net resets go once the AI no longer needs them.
- **Exit:** every function reached from the rider, AI, race, camera and script updates is read. Traces match the game on reference runs on each course: a straight run, jumps, rails, a trick line, a crash, a reset, a race against the AI. No riding entries remain in `docs/deviations.md`.

### Phase C: Presentation (weeks to months)
What is drawn and how:
- the draw lists and their rules (the draw flag, `0x229FB8`), and LOD;
- terrain and model lighting, lightmaps, fog and sky, shadows;
- particles (started) and the riders' drawing;
- the HUD and the replay cameras.

Sound: the mix, music streaming, the radio DJ.
- **Exit:** side-by-side screenshots match at fixed cameras; the HUD matches; no presentation entries remain in `docs/deviations.md`.

### Phase D: The game (months)
From boot through the front end to events and back:
- the menus (`.LUI`) and options;
- events, heats and medals, career progression;
- the shop, rider stats and unlockables;
- saves: their contents (the memory card itself is replaced);
- the open mountain and challenges;
- two players, if the code has it.

- **Exit:** a career played from the front end, as in the game.

## 7. Risks

- **Time.** This is months to years of hobby work. The coverage numbers keep it honest, and priority goes to what the player meets.
- **Reading errors.** A misread looks right until it's compared with the game; §4's traces catch it. Fix the reading, not the numbers.
- **Ghidra's blind spots.** Ghidra misses gp-relative accesses, functions it never created, indirect calls through tables and the VU1 microcode. Each has its own tool (§5), and the coverage map's scans don't depend on Ghidra.
- **The EE's floating point.** The PS2's FPU isn't IEEE 754: it has no infinities, NaNs or denormals, values clamp, and it rounds toward zero. Traces may drift on long runs, so compare them with tolerances and resync. Where a result depends on these differences, emulate them.
- **Licensing.** EA owns SSX. The repo holds code and notes only: never assets, the ISO, extracted files or binaries. The player supplies their own disc. A port transcribed from the whole executable is far more clearly derived from EA's code than measured behaviour is, so decide about this before publishing the repo.

## 8. Running it autonomously

Reading and cataloguing suit unattended runs, because the exit can be checked: coverage up, `docs/code/` consistent, Ghidra names recorded. Porting needs §4's verification, so an unattended run ports only what it can check against recorded traces, and lists the rest.

**Scope for a run:** a named subsystem or address range from the coverage map. Stop at its exit, or at a function that can't be read (an indirect call that can't be resolved, missing data), and write up what was tried.

**Reading in parallel** (used since 2026-10-06): several agents at once, one area each, from the areas table in `docs/code/README.md`.
- Each agent works in its own git worktree, which it first fast-forwards to master.
- Never link `extracted/` into a worktree: on Windows `git worktree remove --force` deletes through a junction, and twice emptied the main dump (2026-10-08). Agents read it by absolute paths from the main checkout.
- Each agent builds into a target directory of its own (`CARGO_TARGET_DIR`), with `-j 2` while others build: worktrees sharing one link each other's copies of the workspace crates (same names and versions), so a build can silently use another agent's sources.
- Each writes one doc: a new `docs/code/<area>.md`, or the existing doc for its subsystem. No one else edits that file while it runs.
- Each commits only that doc, and reports in under 200 words.
- The brief gives the area and its strings, what's already catalogued there, the tools (the built `ssx3-extract` binary with absolute paths; `extracted/` isn't in a worktree), Ghidra's rules (one function at a time; shared server; rename only `FUN_` names), the definition of read, and a size for a first pass (150–250 functions).
- The coordinating session reviews each doc (no decompiler output), cherry-picks the commit, and moves any file format into `docs/formats/`. It then links the doc from the README, regenerates the coverage, updates `docs/deviations.md`, and removes the worktree and branch.
- One round of four agents cost about 1.7 M tokens and 40 minutes.

**Rules for the run:**
- Write only under `D:\Projects\Decomps\SSX3\` (the `crates/`, `docs/` and `extracted/` folders), apart from `cargo` and its caches. Read the ISOs; never modify them.
- No asset bytes in the repo or in test fixtures.
- Ghidra per §5.
- Every format gets a spec in `docs/formats/` before or alongside its parser, citing the evidence (the code, offsets, sample counts).
- `cargo test` and `cargo clippy` pass at every stopping point.
- `ssx3-probe` takes over PCSX2's window. Unattended runs use recorded traces, not live probing, unless the user has agreed.
- Don't install system software; list it as a human step instead.

## 9. Repository layout

```
SSX3/
  PLAN.md  AGENTS.md  CLAUDE.md
  PS2_ISO_Alpha/  PS2_ISO_PAL_V1.00/   # gitignored, never committed
  ghidra/                            # Ghidra project, gitignored
  extracted/                         # ssx3-extract output and the coverage map, gitignored
  reference/                         # PCSX2 videos, RAM logs and traces, gitignored
  tools/pcsx2/                       # our cheat file for the PAL executable
  docs/
    code/*.md                        # the game's code by subsystem; README.md holds the coverage
    formats/*.md                     # one spec per file format
    tuning/*.md                      # values measured in PCSX2 or read from the code
    deviations.md                    # where the port still differs, and what removes it
    progress.md                      # the first cut's log
  crates/
    ssx3-formats/                    # parsers, no Bevy
    ssx3-extract/                    # CLI: extraction, surveys, code tools
    ssx3-rider/                      # the rider: collision, board physics, tricks, pose (plain Rust)
    ssx3-race/                       # the race on it: AI, events, camera, NIS, replays (plain Rust)
    ssx3-script/                     # the Luno VM and its natives (plain Rust)
    ssx3-probe/                      # reads the running game through PCSX2's PINE
    ssx3-hud/                        # the race HUD: state, fonts, quads (plain Rust)
    ssx3-fx/                         # screen and world effects: sky, fog, trails (plain Rust)
    ssx3-mods/                       # mods: the catalogue and --mod, off by default (docs/mods.md)
    ssx3-game/                       # the Bevy app
```
