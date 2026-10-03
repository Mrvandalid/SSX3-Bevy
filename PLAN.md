# SSX 3 (PS2) → Bevy: project plan

## Contents
1. Goal and what "no decompilation" means
2. What we have (verified 2026-10-04)
3. Strategy
4. Phases
5. Ghidra MCP: status and use
6. Repository layout
7. Risks
8. Running it autonomously

## 1. Goal and what "no decompilation" means

Goal: SSX 3 running as a native Bevy (Rust) game, without decompiling the executable.

There are only three ways to get a PS2 game "running" somewhere else. Without decompilation, one of them is a real port:

| Path | What it is | Effort | Verdict |
|---|---|---|---|
| A. Emulator inside Bevy | Host a PS2 emulator core (a libretro PCSX2 core) in a Bevy app and draw its framebuffer to a texture | Weeks | Runs the real game, but it's emulation in a Bevy window, not a port. Bevy adds nothing. |
| B. Static recompilation | Translate the MIPS R5900 code mechanically to C/Rust (e.g. PS2Recomp) | Very large | Not decompilation, but you must still write a runtime for the GS, VU0/VU1, DMA and IOP, which is most of an emulator. PS2 recomp tooling is immature. |
| **C. Asset-driven reimplementation** | Extract the original data (mountain, riders, textures, audio) and rewrite the gameplay in Bevy, tuned against the original running in PCSX2 | Months | **The actual port.** Needs format work, but not code reading. |

**Recommendation: Path C.** The data is reused as-is; the game logic is rebuilt by observation. The trade-off is physics "feel": without reading the code, board physics is matched by measurement (memory watching, video comparison), not transcribed. That's how most fan remakes work, and it's good enough to be recognisably SSX 3. If feel turns out to be wrong in a specific system later, targeted reading of that one function in Ghidra is still an option, but nothing depends on it.

Path A is worth one evening only if you want a literal "it runs in Bevy" demo; it doesn't feed the port.

## 2. What we have (verified 2026-10-04)

**Two builds:**
- `PS2_ISO_Alpha/`: *Review Only Alpha 2*, 8 Sep 2003. Plain ISO9660 `.bin` (2048-byte sectors), 2.9 GB. Pre-release; data may differ from retail.
- `PS2_ISO_Release/SSX3/`: retail, as a split RAR (`.rar` + `.r00`–`.r49`, ~2.5 GB). SFV verified and extracted 2026-10-04 to `PS2_ISO_Release/extracted/SSX 3.iso` (3.3 GB). **This is the European PAL release**: boot file `SLES_516.97` (3.9 MB, entry `0x00100008`), `VMODE=PAL`, not the US `SLUS_207.72`. Community addresses for NTSC-U won't line up with it, and PAL games may run at 50 Hz, which matters when timing physics. The ELF is copied to `ghidra/SLES_516.97` for import.

**Use retail PAL (`SLES_516.97`) as the target, since it's the disc we have.** Keep the alpha for comparison. Two consequences:
- File formats are almost certainly the same across regions, so community format notes still apply to Phases 1–3.
- RAM addresses, cheat codes and memory maps from the community refer to NTSC-U `SLUS_207.72` and will be shifted on PAL. For Phase 4 they're hints to re-find by RAM search, not addresses to trust. Timing is measured in seconds, never in frames, because PAL may run at 50 Hz.

Retail `DATA/` has not been inventoried yet. The asset table below comes from the alpha, so Phase 1 re-lists retail first.

**Assets under `DATA/`** (from the alpha; retail should be similar):

| Folder | Formats | Size | Contents |
|---|---|---|---|
| `WORLDS` | `.BIG`, `.DAT` | 113 MB | mountain geometry, splines, collision, instances |
| `CHAR` | `.BIG`, `.DAT` | 218 MB | riders, boards, outfits, skeletons, animation |
| `AUDIO` | `.BIG`, `.BNK` | 1.4 GB | music, voice, SFX banks |
| `MOVIES` | `.MPC`, `.ASF` | 600 MB | EA video and streamed audio |
| `SCRIPTS`, `MISSIONS`, `CONFIG` | `.BIG`, `.INF`, `.MAP`, `.ADB` | 20 MB | event rules, tuning |
| `UI`, `FONTS`, `TEXTURES` | `.LUI`, `.SSH`, `.SFN` | 10 MB | menus, EA "shape" textures, fonts |
| `LOCALE` | `.LOC` | 0.4 MB | strings |

**Tools:** Rust/cargo present (Bevy 0.19 is already in the cargo cache); Python 3.14 (`py`); Ghidra 12.1.4 at `D:\_Other\Ghidra\ghidra_12.1.4_PUBLIC` with `SLES_516.97` imported and the MCP connected (§5). **Missing:** PCSX2 (and a PS2 BIOS dumped from your own console, which it needs), and git: the folder is not a repository yet, and there is no Cargo workspace or `.gitignore`.

## 3. Strategy

Three tracks, in order of dependency:

1. **Formats (Rust, no Bevy).** Crate `ssx3-formats`: parse every file type, with tests against real files. Hex editor + pattern files, community notes, and comparing similar files are the tools. No disassembly.
2. **Observation (PCSX2).** Debugger memory view, RAM search (as cheat-finders do) for the player's position, velocity, boost, trick state; frame-by-frame video. This gives the numbers that gameplay is tuned to.
3. **Game (Bevy).** Native ECS systems: idiomatic Rust, a fixed-timestep schedule, original data loaded through custom `AssetLoader`s.

**Legal hygiene:** the repo holds code and format notes only. No assets, no ISO, no extracted files. The player supplies their own disc; the extractor reads it.

## 4. Phases

Each phase has an exit criterion; don't start the next before it's met.

### Phase 0: Environment (1–3 days)
- ~~Verify the retail RAR against the `.sfv` and extract it to an `.iso` outside OneDrive.~~ Done 2026-10-04.
- ~~Import the ELF into Ghidra and connect the MCP.~~ Done 2026-10-04.
- **Human step:** install PCSX2 (nightly, which has the debugger), add a BIOS dumped from your own PS2, and boot retail. Record reference video of one race per peak. An agent can't do this step, and nothing in Phases 1–3 waits for it.
- **Human step:** install git, then `git init`. An agent can write the `.gitignore` before that, and it must exclude `PS2_ISO_*/`, `extracted/`, `reference/`, `ghidra/` and `target/` before the first commit.
- Search the SSX modding community for existing tools and docs before reversing anything. Several EA formats here (BIG, SSH shapes, RefPack, EA audio) are documented, and SSX-specific tools exist for world and model data. Every format already solved saves weeks. Record findings in `docs/formats/_known.md`, with a link and licence for each tool.
- Set up the Cargo workspace (§6), with versions pinned (Bevy 0.19).
- **Exit:** the workspace builds; `docs/formats/_known.md` lists known and unknown formats. Retail booting in PCSX2 is an exit for Phase 4, not this phase.

### Phase 1: Extraction (2–4 weeks)
Tests that need real data read the ISO path from `SSX3_ISO` and skip, not fail, when it's unset, so the repo stays asset-free and CI-safe. Small fixtures are synthetic (built in the test), never cut from the disc.

1. ISO9660 reader → file listing; commit the retail `DATA/` listing (names and sizes only) to `docs/formats/retail-listing.txt` and replace the alpha table in §2.
2. `.BIG` archives (EA BIGF/BIG4 family; RefPack decompression).
3. `.SSH` textures: 4/8-bit palettised, GS swizzle, CLUT layout → PNG.
4. `.LOC` strings → JSON; `.SFN` fonts; `.INF`/`.MAP`/`.ADB` config → readable text.
5. Audio/video: run vgmstream and ffmpeg first; write decoders only for what they can't open.
- **Exit:** `ssx3-extract <iso> <out>` dumps all textures, strings and audio.

### Phase 2: The mountain (4–8 weeks, the hardest format work)
- World meshes (likely VIF/strip packets), materials, vertex colours, UVs.
- Race-line splines, collision data, object instances (rails, trees, signs, gates).
- Output: glTF per section plus a JSON for splines/collision/instances.
- Approach without code reading: find float triplets that plot as terrain, compare files of neighbouring sections, use PCSX2's GS dump viewer to see what reaches the GPU.
- **Exit:** a Bevy fly-camera over one full peak, race lines drawn as gizmos.

### Phase 3: Riders (3–6 weeks)
- Skeletons, skinned meshes, outfits, boards, animation clips → Bevy `AnimationGraph`.
- **Exit:** a rider stands on the mountain and plays every clip.

### Phase 4: Riding (2–4 months, the heart of the port)
Build in this order, each tuned against PCSX2:
1. **Board physics:** ground snap, slope acceleration, carving, jumping, air, landing, wall/object collision. Use `avian` for collision queries only; the movement integration is custom so it can be tuned to match.
2. **Controls and camera.**
3. **Tricks:** grabs, spins, flips, rails, Ubers, scoring, boost meter.
4. **Race:** checkpoints, positions, finish, respawn onto the race line.
5. **AI:** riders following the splines, with rubber-banding.
- **Tuning method:** find the player struct in RAM with PCSX2's memory search; log speed, height and boost per frame for a reference run; log the same in Bevy; compare the curves. Match top speed, acceleration on standard slopes, jump height, air time, spin rate.
- **Exit:** one race on one peak against AI, and side-by-side video feels the same.

### Phase 5: The game (months)
Front end and menus from `.LUI`, events from `SCRIPTS`/`MISSIONS`, progression and shop, music streaming and SFX, the radio DJ, saves, the open mountain mode.

## 5. Ghidra MCP: status and use

**Working, verified 2026-10-04:** `SLES_516.97` is loaded in project `ghidra/SSX3.gpr`; segment listing, current function (`entry` at `0x00100008`) and decompilation all answer through the MCP.

**Setup to keep:** the bridge is `D:\_Other\Ghidra\mcp\bridge_mcp_ghidra.py`, run with its own venv (`.venv`, `mcp<2`), registered in Claude Code at user scope as `ghidra`. The global Python has `mcp` 2.x, which renamed the `FastMCP` API the bridge uses, so don't point the registration at global `py`. Ghidra must be open with the program in the CodeBrowser whenever the MCP is used; the bridge only forwards to the plugin on `127.0.0.1:8080`.

**Where Ghidra fits in a no-decompilation port:** reading a *loader* to learn a file layout is allowed, and it's the fallback when hex work on a format stalls. Its result is a format spec in `docs/formats/`, written in our own words. Transcribing game logic (physics, tricks, AI) into Rust is not allowed; those systems are rebuilt by measurement (Phase 4). Never paste decompiled code into the repo.

**Ghidra write tools record findings only.** Renaming a function or adding a comment is fine when it records something learned, and an agent lists what it renamed in its report. Nothing else writes to `ghidra/`.

## 6. Repository layout

```
SSX3/
  PLAN.md
  PS2_ISO_Alpha/  PS2_ISO_Release/   # gitignored, never committed (retail ISO: PS2_ISO_Release/extracted/SSX 3.iso)
  ghidra/                            # Ghidra project, gitignored
  extracted/                         # ssx3-extract output, gitignored
  Cargo.toml  .gitignore             # workspace root
  reference/                         # PCSX2 videos and RAM logs, gitignored
  docs/
    formats/*.md                     # one spec per file format
    tuning/*.md                      # measured values: speeds, jump heights, spin rates
  crates/
    ssx3-formats/                    # parsers, no Bevy dependency
    ssx3-extract/                    # CLI
    ssx3-game/                       # the Bevy app
```

## 7. Risks

- **Feel.** Without reading the physics code, matching feel is iterative tuning. Budget for it; it's where fan remakes succeed or fail.
- **World format.** Phase 2 is the biggest unknown. If no community tool covers it and hex work stalls, the loader in Ghidra is the fallback.
- **Scope.** A full SSX 3 (three peaks, the open mountain, events, progression, audio) is a multi-month to multi-year hobby project. A single playable peak is the realistic first milestone.
- **Licensing.** EA owns SSX. Distribute code and docs only, never assets or binaries.

## 8. Running it autonomously

A long unattended agent run fits work with a test-checkable exit, and that's Phases 0–1 plus the start of Phase 2. It doesn't fit Phase 4, where the exit is "feels the same" and needs PCSX2 and a human.

**Scope for a first run:** the Phase 0 items an agent can do (workspace, `.gitignore`, community survey into `_known.md`), then Phase 1 in order. Stop at the Phase 1 exit, or earlier at the first format that neither community docs nor hex work can crack, and write up what was tried.

**Rules for the run:**
- Write only under `D:\Projects\Decomps\SSX3\` (the `crates/`, `docs/` and `extracted/` folders), apart from `cargo` and its caches. Read the ISOs; never modify them.
- No asset bytes in the repo or in test fixtures (§3, Phase 1).
- Ghidra per §5: loaders yes, game logic no, and no decompiled code in the repo.
- Every format gets a spec in `docs/formats/` before or alongside its parser, citing the community source or the evidence (offsets, sample counts).
- `cargo test` and `cargo clippy` pass at every stopping point.
- Don't install system software (PCSX2, git): list it as a human step instead.
